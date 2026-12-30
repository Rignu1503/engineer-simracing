//! Push-to-Talk voice capture orchestrator combining selected-mic capture, 180 ms post-release tail,
//! anti-aliasing DSP/VAD, warm `whisper-server` inference, structured diagnostics, and live Mic Test.
//!
//! `cpal::Stream` is strictly created, polled, and dropped on its dedicated capture thread
//! (preserving WASAPI/COM thread affinity and keeping `PushToTalkRecorder` `Send + Sync` without unsafe wrappers).

use std::fs;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use crate::core::diagnostics::{DiagnosticHub, VoiceCaptureDiagnostic};
use crate::core::errors::DomainError;
use crate::core::models::now_ms;
use crate::voice::audio_capture::{
    encode_wav_16k_bytes, open_mic_capture_stream, write_wav_16k_file,
};
use crate::voice::dsp::{process_raw_capture_to_16k, SpeechConditionReport};
use crate::voice::stt_backends::{
    run_sapi_recognizer, run_whisper_cli_fallback, select_stt_backend, SttBackendSelection,
};
use crate::voice::whisper_daemon::WhisperServerDaemon;

const MAX_RECORD_SECONDS: usize = 12;
const POST_RELEASE_TAIL_MS: u64 = 180;
const LEVEL_EMIT_INTERVAL_MS: u64 = 90;

#[derive(Debug, Clone)]
pub struct VoiceCaptureStateEvent {
    pub is_listening: bool,
    pub input_level_pct: u8,
    pub active_device: Option<String>,
    pub last_error: Option<String>,
}

#[derive(Debug, Clone)]
pub struct RawMicTestOutcome {
    pub device_name: String,
    pub capture_duration_ms: u64,
    pub report: SpeechConditionReport,
    pub stt_backend: String,
    pub stt_model: String,
    pub inference_latency_ms: u64,
    pub transcript: String,
}

#[derive(Clone)]
struct StopSignal {
    pair: Arc<(Mutex<bool>, Condvar)>,
}

impl StopSignal {
    fn new() -> Self {
        Self {
            pair: Arc::new((Mutex::new(false), Condvar::new())),
        }
    }

    fn trigger(&self) {
        let (lock, cvar) = &*self.pair;
        if let Ok(mut stopped) = lock.lock() {
            *stopped = true;
            cvar.notify_all();
        }
    }

    #[cfg(test)]
    fn is_triggered(&self) -> bool {
        self.pair.0.lock().map(|g| *g).unwrap_or(true)
    }

    fn wait_timeout(&self, timeout: Duration) -> bool {
        let (lock, cvar) = &*self.pair;
        let Ok(guard) = lock.lock() else {
            return true;
        };
        if *guard {
            return true;
        }
        let (guard, _) = cvar
            .wait_timeout_while(guard, timeout, |stopped| !*stopped)
            .unwrap_or_else(|e| e.into_inner());
        *guard
    }
}

struct ActiveCaptureHandle {
    capture_id: u64,
    stop_signal: StopSignal,
}

struct RecorderInner {
    capture: Mutex<Option<ActiveCaptureHandle>>,
    next_capture_id: AtomicU64,
    model_size: Mutex<String>,
    preferred_device: Mutex<Option<String>>,
    mic_gain_boost_db: Mutex<f32>,
    whisper_daemon: Arc<WhisperServerDaemon>,
    diag: Arc<DiagnosticHub>,
    on_transcript: Arc<dyn Fn(String) + Send + Sync>,
    on_state: Arc<dyn Fn(VoiceCaptureStateEvent) + Send + Sync>,
}

impl RecorderInner {
    fn current_backend(&self) -> SttBackendSelection {
        let size = self
            .model_size
            .lock()
            .map(|g| g.clone())
            .unwrap_or_else(|_| "auto".to_string());
        select_stt_backend(&size)
    }

    fn audio_prefs(&self) -> (Option<String>, f32) {
        let dev = self.preferred_device.lock().ok().and_then(|g| g.clone());
        let gain = self.mic_gain_boost_db.lock().map(|g| *g).unwrap_or(0.0);
        (dev, gain)
    }
}

fn transcribe_with_selection(
    selection: &SttBackendSelection,
    daemon: &WhisperServerDaemon,
    samples_16k: &[f32],
    diag: &DiagnosticHub,
) -> Result<(String, String), DomainError> {
    match selection {
        SttBackendSelection::WhisperServer(assets) => {
            let wav_bytes = encode_wav_16k_bytes(samples_16k)?;
            match daemon.transcribe_wav_bytes(assets, &wav_bytes, diag) {
                Ok(text) => Ok((text, "whisper-server".to_string())),
                Err(server_err) => {
                    if let Some(ref cli_exe) = assets.cli_exe {
                        let wav_path = std::env::temp_dir()
                            .join(format!("fda_ptt_fb_{}.wav", uuid::Uuid::new_v4()));
                        let res = fs::write(&wav_path, &wav_bytes)
                            .map_err(|e| DomainError::VoiceProcessing(e.to_string()))
                            .and_then(|()| {
                                run_whisper_cli_fallback(
                                    cli_exe,
                                    &assets.model_path,
                                    &wav_path,
                                    diag,
                                )
                            });
                        let _ = fs::remove_file(&wav_path);
                        res.map(|t| (t, "whisper.cpp".to_string()))
                    } else {
                        Err(server_err)
                    }
                }
            }
        }
        SttBackendSelection::WhisperCli(assets) => {
            let Some(ref cli_exe) = assets.cli_exe else {
                return Err(DomainError::VoiceProcessing(
                    "whisper-cli.exe no encontrado.".to_string(),
                ));
            };
            let wav_path =
                std::env::temp_dir().join(format!("fda_ptt_{}.wav", uuid::Uuid::new_v4()));
            let res = write_wav_16k_file(&wav_path, samples_16k).and_then(|()| {
                run_whisper_cli_fallback(cli_exe, &assets.model_path, &wav_path, diag)
            });
            let _ = fs::remove_file(&wav_path);
            res.map(|t| (t, "whisper.cpp".to_string()))
        }
        SttBackendSelection::WindowsSapi => {
            let wav_path =
                std::env::temp_dir().join(format!("fda_ptt_{}.wav", uuid::Uuid::new_v4()));
            let res = write_wav_16k_file(&wav_path, samples_16k)
                .and_then(|()| run_sapi_recognizer(&wav_path, diag));
            let _ = fs::remove_file(&wav_path);
            res.map(|t| (t, "windows-sapi".to_string()))
        }
        SttBackendSelection::Unavailable => Ok((String::new(), "unavailable".to_string())),
    }
}

fn spawn_watchdog(
    inner: Arc<RecorderInner>,
    capture_id: u64,
    stop_signal: StopSignal,
    timeout: Duration,
) {
    thread::Builder::new()
        .name("fda-ptt-watchdog".into())
        .spawn(move || {
            if stop_signal.wait_timeout(timeout) {
                return;
            }
            stop_recording_internal(&inner, Some(capture_id));
        })
        .ok();
}

fn stop_recording_internal(inner: &Arc<RecorderInner>, expected_capture_id: Option<u64>) -> bool {
    let active = {
        let Ok(mut slot) = inner.capture.lock() else {
            return false;
        };
        if let Some(expected_id) = expected_capture_id {
            match slot.as_ref() {
                Some(current) if current.capture_id == expected_id => {}
                _ => return false,
            }
        }
        let Some(taken) = slot.take() else {
            return false;
        };
        taken
    };

    active.stop_signal.trigger();
    true
}

fn process_finished_capture(
    inner: &RecorderInner,
    device_name: String,
    sample_rate: u32,
    channels: u16,
    capture_duration_ms: u64,
    raw_samples: Vec<f32>,
) {
    (inner.on_state)(VoiceCaptureStateEvent {
        is_listening: false,
        input_level_pct: 0,
        active_device: Some(device_name.clone()),
        last_error: None,
    });

    let (_, gain_db) = inner.audio_prefs();
    let selection = inner.current_backend();
    let stt_model = selection.resolved_model_label();
    let report = process_raw_capture_to_16k(&raw_samples, sample_rate, gain_db);

    if !report.vad_passed {
        let err_msg = format!(
            "No se detectó voz en «{device_name}» (nivel {:.0} dBFS). Revisa el micrófono en Configuración.",
            report.peak_db
        );
        inner.diag.warn("VOICE_MIC", err_msg.clone(), None);
        inner.diag.record_voice_capture(VoiceCaptureDiagnostic {
            timestamp_ms: now_ms(),
            device_name: device_name.clone(),
            native_sample_rate_hz: sample_rate,
            channels,
            capture_duration_ms,
            speech_duration_ms: report.speech_duration_ms,
            rms_db: report.raw_rms_db,
            peak_db: report.peak_db,
            noise_floor_db: report.noise_floor_db,
            vad_passed: false,
            stt_backend: selection.backend_id().to_string(),
            stt_model,
            inference_latency_ms: 0,
            raw_transcript: String::new(),
            normalized_transcript: String::new(),
            matched_intent: None,
            intent_confidence: 0.0,
            match_method: "vad_rejected".to_string(),
            error_detail: Some(err_msg.clone()),
        });
        (inner.on_state)(VoiceCaptureStateEvent {
            is_listening: false,
            input_level_pct: 0,
            active_device: Some(device_name),
            last_error: Some(err_msg),
        });
        return;
    }

    if matches!(selection, SttBackendSelection::Unavailable) {
        return;
    }

    let infer_start = Instant::now();
    let outcome = transcribe_with_selection(
        &selection,
        &inner.whisper_daemon,
        &report.samples_16k,
        &inner.diag,
    );
    let inference_latency_ms = infer_start.elapsed().as_millis() as u64;

    match outcome {
        Ok((text, used_backend)) if !text.is_empty() => {
            inner.diag.info(
                "VOICE_STT",
                format!(
                    "Transcripción completada en {inference_latency_ms} ms ({used_backend}/{stt_model}): «{text}»"
                ),
                None,
            );
            inner.diag.record_voice_capture(VoiceCaptureDiagnostic {
                timestamp_ms: now_ms(),
                device_name,
                native_sample_rate_hz: sample_rate,
                channels,
                capture_duration_ms,
                speech_duration_ms: report.speech_duration_ms,
                rms_db: report.raw_rms_db,
                peak_db: report.peak_db,
                noise_floor_db: report.noise_floor_db,
                vad_passed: true,
                stt_backend: used_backend,
                stt_model,
                inference_latency_ms,
                raw_transcript: text.clone(),
                normalized_transcript: String::new(),
                matched_intent: None,
                intent_confidence: 0.0,
                match_method: String::new(),
                error_detail: None,
            });
            (inner.on_transcript)(text);
        }
        Ok((_, used_backend)) => {
            let msg = "No entendí el mensaje de radio. Habla claro cerca del micrófono.".to_string();
            inner.diag.record_voice_capture(VoiceCaptureDiagnostic {
                timestamp_ms: now_ms(),
                device_name: device_name.clone(),
                native_sample_rate_hz: sample_rate,
                channels,
                capture_duration_ms,
                speech_duration_ms: report.speech_duration_ms,
                rms_db: report.raw_rms_db,
                peak_db: report.peak_db,
                noise_floor_db: report.noise_floor_db,
                vad_passed: true,
                stt_backend: used_backend,
                stt_model,
                inference_latency_ms,
                raw_transcript: String::new(),
                normalized_transcript: String::new(),
                matched_intent: None,
                intent_confidence: 0.0,
                match_method: "empty_transcript".to_string(),
                error_detail: Some(msg.clone()),
            });
            (inner.on_state)(VoiceCaptureStateEvent {
                is_listening: false,
                input_level_pct: 0,
                active_device: Some(device_name),
                last_error: Some(msg),
            });
        }
        Err(err) => {
            let err_str = err.to_string();
            inner.diag.record_voice_capture(VoiceCaptureDiagnostic {
                timestamp_ms: now_ms(),
                device_name: device_name.clone(),
                native_sample_rate_hz: sample_rate,
                channels,
                capture_duration_ms,
                speech_duration_ms: report.speech_duration_ms,
                rms_db: report.raw_rms_db,
                peak_db: report.peak_db,
                noise_floor_db: report.noise_floor_db,
                vad_passed: true,
                stt_backend: selection.backend_id().to_string(),
                stt_model,
                inference_latency_ms,
                raw_transcript: String::new(),
                normalized_transcript: String::new(),
                matched_intent: None,
                intent_confidence: 0.0,
                match_method: "stt_error".to_string(),
                error_detail: Some(err_str.clone()),
            });
            (inner.on_state)(VoiceCaptureStateEvent {
                is_listening: false,
                input_level_pct: 0,
                active_device: Some(device_name),
                last_error: Some(err_str),
            });
        }
    }
}

pub struct PushToTalkRecorder {
    inner: Arc<RecorderInner>,
}

impl PushToTalkRecorder {
    pub fn new(
        model_size: String,
        preferred_device: Option<String>,
        mic_gain_boost_db: f32,
        diag: Arc<DiagnosticHub>,
        on_transcript: Arc<dyn Fn(String) + Send + Sync>,
        on_state: Arc<dyn Fn(VoiceCaptureStateEvent) + Send + Sync>,
    ) -> Self {
        let whisper_daemon = Arc::new(WhisperServerDaemon::new());
        if let SttBackendSelection::WhisperServer(assets) = select_stt_backend(&model_size) {
            whisper_daemon.prewarm_async(assets, Arc::clone(&diag));
        }

        Self {
            inner: Arc::new(RecorderInner {
                capture: Mutex::new(None),
                next_capture_id: AtomicU64::new(0),
                model_size: Mutex::new(model_size),
                preferred_device: Mutex::new(preferred_device),
                mic_gain_boost_db: Mutex::new(mic_gain_boost_db.clamp(0.0, 18.0)),
                whisper_daemon,
                diag,
                on_transcript,
                on_state,
            }),
        }
    }

    pub fn set_model_size(&self, model_size: String) {
        let changed = if let Ok(mut guard) = self.inner.model_size.lock() {
            let diff = !guard.eq_ignore_ascii_case(&model_size);
            *guard = model_size.clone();
            diff
        } else {
            false
        };
        if changed {
            if let SttBackendSelection::WhisperServer(assets) = select_stt_backend(&model_size) {
                self.inner
                    .whisper_daemon
                    .prewarm_async(assets, Arc::clone(&self.inner.diag));
            } else {
                self.inner.whisper_daemon.shutdown();
            }
        }
    }

    pub fn set_audio_preferences(&self, preferred_device: Option<String>, mic_gain_boost_db: f32) {
        if let Ok(mut guard) = self.inner.preferred_device.lock() {
            *guard = preferred_device;
        }
        if let Ok(mut guard) = self.inner.mic_gain_boost_db.lock() {
            *guard = mic_gain_boost_db.clamp(0.0, 18.0);
        }
    }

    pub fn is_stt_available(&self) -> bool {
        !matches!(self.inner.current_backend(), SttBackendSelection::Unavailable)
    }

    pub fn backend_name(&self) -> &'static str {
        self.inner.current_backend().backend_id()
    }

    pub fn resolved_model_label(&self) -> String {
        self.inner.current_backend().resolved_model_label()
    }

    pub fn is_whisper_warm(&self) -> bool {
        self.inner.whisper_daemon.is_warm()
    }

    pub fn shutdown(&self) {
        stop_recording_internal(&self.inner, None);
        self.inner.whisper_daemon.shutdown();
    }

    pub fn start_recording(&self) {
        if matches!(self.inner.current_backend(), SttBackendSelection::Unavailable) {
            (self.inner.on_state)(VoiceCaptureStateEvent {
                is_listening: false,
                input_level_pct: 0,
                active_device: None,
                last_error: Some(
                    "No hay reconocedor de voz en español. Instala el paquete Español en Windows o coloca whisper-server.exe / whisper-cli.exe y un modelo ggml en %APPDATA%\\FDA Race Engineer\\models\\whisper\\."
                        .to_string(),
                ),
            });
            return;
        }

        let stop_signal = StopSignal::new();
        let capture_id = {
            let Ok(mut slot) = self.inner.capture.lock() else {
                return;
            };
            if slot.is_some() {
                return;
            }
            let id = self.inner.next_capture_id.fetch_add(1, Ordering::SeqCst) + 1;
            *slot = Some(ActiveCaptureHandle {
                capture_id: id,
                stop_signal: stop_signal.clone(),
            });
            id
        };

        spawn_watchdog(
            Arc::clone(&self.inner),
            capture_id,
            stop_signal.clone(),
            Duration::from_secs(MAX_RECORD_SECONDS as u64),
        );

        let inner_bg = Arc::clone(&self.inner);
        thread::Builder::new()
            .name("fda-ptt-capture".into())
            .spawn(move || {
                let (preferred_dev, _) = inner_bg.audio_prefs();
                let opened = match open_mic_capture_stream(
                    preferred_dev.as_deref(),
                    MAX_RECORD_SECONDS,
                    Arc::clone(&inner_bg.diag),
                ) {
                    Ok(s) => s,
                    Err(err) => {
                        stop_recording_internal(&inner_bg, Some(capture_id));
                        (inner_bg.on_state)(VoiceCaptureStateEvent {
                            is_listening: false,
                            input_level_pct: 0,
                            active_device: None,
                            last_error: Some(err.to_string()),
                        });
                        return;
                    }
                };

                let started_at = Instant::now();
                let device_name = opened.device_name.clone();
                (inner_bg.on_state)(VoiceCaptureStateEvent {
                    is_listening: true,
                    input_level_pct: 0,
                    active_device: Some(device_name.clone()),
                    last_error: None,
                });

                let mut prev_lvl = 0_u8;
                while !stop_signal.wait_timeout(Duration::from_millis(LEVEL_EMIT_INTERVAL_MS)) {
                    let lvl = opened.live_level_pct.load(Ordering::Relaxed);
                    if lvl.abs_diff(prev_lvl) >= 4 {
                        prev_lvl = lvl;
                        (inner_bg.on_state)(VoiceCaptureStateEvent {
                            is_listening: true,
                            input_level_pct: lvl,
                            active_device: Some(device_name.clone()),
                            last_error: None,
                        });
                    }
                }

                // 180 ms post-release tail so trailing syllables aren't clipped when button releases
                thread::sleep(Duration::from_millis(POST_RELEASE_TAIL_MS));
                drop(opened.stream);
                let capture_duration_ms = started_at.elapsed().as_millis() as u64;
                let raw_samples = opened
                    .samples
                    .lock()
                    .map(|b| b.clone())
                    .unwrap_or_default();

                process_finished_capture(
                    &inner_bg,
                    device_name,
                    opened.sample_rate,
                    opened.channels,
                    capture_duration_ms,
                    raw_samples,
                );
            })
            .ok();
    }

    pub fn stop_recording(&self) {
        stop_recording_internal(&self.inner, None);
    }

    /// Interactive diagnostic capture (e.g. 3 seconds) from SettingsDrawer to test mic + DSP + STT.
    pub fn run_microphone_diagnostic_test(
        &self,
        duration_ms: u64,
    ) -> Result<RawMicTestOutcome, DomainError> {
        let clamped_ms = duration_ms.clamp(1_200, 6_000);
        let (preferred_dev, gain_db) = self.inner.audio_prefs();
        let opened =
            open_mic_capture_stream(preferred_dev.as_deref(), 8, Arc::clone(&self.inner.diag))?;

        let dev_name = opened.device_name.clone();
        let start = Instant::now();
        while start.elapsed() < Duration::from_millis(clamped_ms) {
            let lvl = opened.live_level_pct.load(Ordering::Relaxed);
            (self.inner.on_state)(VoiceCaptureStateEvent {
                is_listening: true,
                input_level_pct: lvl,
                active_device: Some(dev_name.clone()),
                last_error: None,
            });
            thread::sleep(Duration::from_millis(85));
        }

        drop(opened.stream);
        let capture_duration_ms = start.elapsed().as_millis() as u64;
        (self.inner.on_state)(VoiceCaptureStateEvent {
            is_listening: false,
            input_level_pct: 0,
            active_device: Some(dev_name.clone()),
            last_error: None,
        });

        let raw_samples = opened
            .samples
            .lock()
            .map(|b| b.clone())
            .unwrap_or_default();
        let report = process_raw_capture_to_16k(&raw_samples, opened.sample_rate, gain_db);
        let selection = self.inner.current_backend();
        let stt_model = selection.resolved_model_label();

        let mut inference_latency_ms = 0_u64;
        let mut used_backend = selection.backend_id().to_string();
        let mut transcript = String::new();

        if report.vad_passed && !matches!(selection, SttBackendSelection::Unavailable) {
            let infer_start = Instant::now();
            match transcribe_with_selection(
                &selection,
                &self.inner.whisper_daemon,
                &report.samples_16k,
                &self.inner.diag,
            ) {
                Ok((txt, backend)) => {
                    transcript = txt;
                    used_backend = backend;
                }
                Err(err) => {
                    self.inner.diag.error(
                        "VOICE_STT",
                        "Error durante prueba de micrófono",
                        Some(err.to_string()),
                    );
                }
            }
            inference_latency_ms = infer_start.elapsed().as_millis() as u64;
        }

        self.inner
            .diag
            .record_voice_capture(VoiceCaptureDiagnostic {
                timestamp_ms: now_ms(),
                device_name: dev_name.clone(),
                native_sample_rate_hz: opened.sample_rate,
                channels: opened.channels,
                capture_duration_ms,
                speech_duration_ms: report.speech_duration_ms,
                rms_db: report.raw_rms_db,
                peak_db: report.peak_db,
                noise_floor_db: report.noise_floor_db,
                vad_passed: report.vad_passed,
                stt_backend: used_backend.clone(),
                stt_model: stt_model.clone(),
                inference_latency_ms,
                raw_transcript: transcript.clone(),
                normalized_transcript: String::new(),
                matched_intent: None,
                intent_confidence: 0.0,
                match_method: "mic_test".to_string(),
                error_detail: None,
            });

        Ok(RawMicTestOutcome {
            device_name: dev_name,
            capture_duration_ms,
            report,
            stt_backend: used_backend,
            stt_model,
            inference_latency_ms,
            transcript,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn watchdog_stale_capture_id_does_not_cancel_newer_recording() {
        let recorder = PushToTalkRecorder::new(
            "base".to_string(),
            None,
            0.0,
            Arc::new(DiagnosticHub::in_memory()),
            Arc::new(|_| {}),
            Arc::new(|_| {}),
        );

        let sig_1 = StopSignal::new();
        let sig_2 = StopSignal::new();
        {
            let mut slot = recorder.inner.capture.lock().unwrap();
            *slot = Some(ActiveCaptureHandle {
                capture_id: 1,
                stop_signal: sig_1.clone(),
            });
        }
        spawn_watchdog(
            Arc::clone(&recorder.inner),
            1,
            sig_1,
            Duration::from_millis(20),
        );

        {
            let mut slot = recorder.inner.capture.lock().unwrap();
            *slot = Some(ActiveCaptureHandle {
                capture_id: 2,
                stop_signal: sig_2.clone(),
            });
        }

        thread::sleep(Duration::from_millis(50));
        assert!(!sig_2.is_triggered());
        assert_eq!(
            recorder
                .inner
                .capture
                .lock()
                .unwrap()
                .as_ref()
                .map(|c| c.capture_id),
            Some(2)
        );

        assert!(stop_recording_internal(&recorder.inner, Some(2)));
        assert!(sig_2.is_triggered());
        assert!(recorder.inner.capture.lock().unwrap().is_none());
    }
}
