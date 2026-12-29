//! Native WASAPI Push-to-Talk capture (cpal) + local offline transcription.
//!
//! Engine priority: whisper.cpp CLI (if the user installed it) → built-in Windows SAPI
//! Spanish recognizer (System.Speech, ships with Windows language packs) → unavailable.

use std::fs;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex, OnceLock};
use std::thread;
use std::time::Duration;

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::Stream;

use crate::config::store::default_app_data_dir;
use crate::core::errors::DomainError;

const CREATE_NO_WINDOW: u32 = 0x0800_0000;
const TARGET_SAMPLE_RATE: u32 = 16_000;
const MAX_RECORD_SECONDS: usize = 12;
const MIN_RMS_ENERGY: f32 = 0.0010;
const SAPI_SCRIPT: &str = include_str!("sapi_recognize.ps1");
const SAPI_SCRIPT_FILE: &str = "fda_sapi_recognize_v2.ps1";
const WHISPER_DOMAIN_PROMPT: &str =
    "Radio de ingeniería de carrera en español: combustible, gasolina, litros, vueltas, autonomía, \
     boxes, pit stop, prepara una parada, neumáticos blandos, medios, duros, secos, lluvia, \
     Soft, Medium, Hard, Dry, Wet, ritmo, velocidad, posición, mejor vuelta, en qué curva pierdo más tiempo, \
     frenada, confirmo, confirmado, cancela la parada.";

/// Speech-to-text engine resolved at the moment of use.
#[derive(Debug, Clone)]
pub enum SttEngine {
    Whisper(WhisperCliLocation),
    WindowsSapi,
    Unavailable,
}

impl SttEngine {
    pub fn name(&self) -> &'static str {
        match self {
            Self::Whisper(_) => "whisper.cpp",
            Self::WindowsSapi => "windows-sapi",
            Self::Unavailable => "unavailable",
        }
    }
}

pub fn resolve_stt_engine(model_size: &str) -> SttEngine {
    if let Some(loc) = locate_whisper_cli(model_size) {
        SttEngine::Whisper(loc)
    } else if has_sapi_spanish_recognizer() {
        SttEngine::WindowsSapi
    } else {
        SttEngine::Unavailable
    }
}

/// True when any `Language` LCID value has Spanish as primary language (0x0A).
fn registry_output_has_spanish(output: &str) -> bool {
    output
        .lines()
        .filter(|line| line.trim_start().starts_with("Language"))
        .filter_map(|line| line.split_whitespace().last())
        .flat_map(|value| value.split(';'))
        .filter_map(|lcid| u32::from_str_radix(lcid.trim(), 16).ok())
        .any(|lcid| lcid & 0x3FF == 0x0A)
}

fn has_sapi_spanish_recognizer() -> bool {
    static CACHED: OnceLock<bool> = OnceLock::new();
    *CACHED.get_or_init(|| {
        Command::new("reg")
            .args([
                "query",
                r"HKLM\SOFTWARE\Microsoft\Speech\Recognizers\Tokens",
                "/s",
                "/v",
                "Language",
            ])
            .stdin(Stdio::null())
            .stderr(Stdio::null())
            .creation_flags(CREATE_NO_WINDOW)
            .output()
            .map(|out| registry_output_has_spanish(&String::from_utf8_lossy(&out.stdout)))
            .unwrap_or(false)
    })
}

fn sapi_script_path() -> Result<PathBuf, DomainError> {
    let path = std::env::temp_dir().join(SAPI_SCRIPT_FILE);
    let mut bytes = vec![0xEF, 0xBB, 0xBF];
    bytes.extend_from_slice(SAPI_SCRIPT.as_bytes());
    let up_to_date = fs::read(&path).map(|existing| existing == bytes).unwrap_or(false);
    if !up_to_date {
        fs::write(&path, &bytes).map_err(|e| {
            DomainError::VoiceProcessing(format!("No se pudo preparar el reconocedor de Windows: {e}"))
        })?;
    }
    Ok(path)
}

fn run_sapi_recognizer(wav_path: &Path) -> Result<String, DomainError> {
    let script = sapi_script_path()?;
    let output = Command::new("powershell")
        .args([
            "-NoProfile",
            "-NonInteractive",
            "-ExecutionPolicy",
            "Bypass",
            "-File",
            script.to_str().unwrap_or(""),
            "-WavPath",
            wav_path.to_str().unwrap_or(""),
        ])
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .map_err(|e| DomainError::VoiceProcessing(format!("Error ejecutando reconocedor de Windows: {e}")))?;
    if !output.status.success() {
        return Err(DomainError::VoiceProcessing(
            "El reconocedor de voz de Windows (español) no pudo procesar el audio.".to_string(),
        ));
    }
    Ok(String::from_utf8_lossy(&output.stdout).trim().to_string())
}

#[derive(Debug, Clone)]
pub struct WhisperCliLocation {
    pub exe: PathBuf,
    pub model: PathBuf,
}

pub fn locate_whisper_cli(model_size: &str) -> Option<WhisperCliLocation> {
    let mut search_dirs = vec![default_app_data_dir().join("models").join("whisper")];
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            search_dirs.push(dir.join("models").join("whisper"));
        }
    }
    search_dirs.push(PathBuf::from("data").join("models").join("whisper"));

    let exe = search_dirs.iter().find_map(|dir| {
        for name in ["whisper-cli.exe", "main.exe"] {
            let candidate = dir.join(name);
            if candidate.is_file() {
                return Some(candidate);
            }
        }
        None
    })?;

    let candidates: Vec<String> = vec![
        format!("ggml-{model_size}.bin"),
        format!("ggml-{model_size}-q5_1.bin"),
        format!("ggml-{model_size}-q8_0.bin"),
        "ggml-base.bin".to_string(),
        "ggml-small-q5_1.bin".to_string(),
        "ggml-small.bin".to_string(),
        "ggml-tiny.bin".to_string(),
    ];
    let model = search_dirs
        .iter()
        .find_map(|dir| {
            for name in &candidates {
                let exact = dir.join(name);
                if exact.is_file() {
                    return Some(exact);
                }
            }
            let entries = fs::read_dir(dir).ok()?;
            entries
                .flatten()
                .map(|e| e.path())
                .find(|p| p.extension().and_then(|s| s.to_str()) == Some("bin"))
        })?;

    Some(WhisperCliLocation { exe, model })
}

fn resample_linear(samples: &[f32], src_rate: u32, dst_rate: u32) -> Vec<f32> {
    if src_rate == dst_rate || samples.is_empty() {
        return samples.to_vec();
    }
    let ratio = src_rate as f64 / dst_rate as f64;
    let out_len = ((samples.len() as f64) / ratio).round().max(1.0) as usize;
    let mut out = Vec::with_capacity(out_len);
    for i in 0..out_len {
        let src_pos = i as f64 * ratio;
        let idx = src_pos.floor() as usize;
        let frac = (src_pos - idx as f64) as f32;
        let s0 = samples.get(idx).copied().unwrap_or(0.0);
        let s1 = samples.get(idx + 1).copied().unwrap_or(s0);
        out.push(s0 + (s1 - s0) * frac);
    }
    out
}

fn write_wav_16k(path: &Path, samples: &[f32]) -> Result<(), DomainError> {
    let spec = hound::WavSpec {
        channels: 1,
        sample_rate: TARGET_SAMPLE_RATE,
        bits_per_sample: 16,
        sample_format: hound::SampleFormat::Int,
    };
    let mut writer = hound::WavWriter::create(path, spec)
        .map_err(|e| DomainError::VoiceProcessing(format!("Error creando WAV temporal: {e}")))?;
    for &sample in samples {
        let clamped = sample.clamp(-1.0, 1.0);
        writer
            .write_sample((clamped * i16::MAX as f32) as i16)
            .map_err(|e| DomainError::VoiceProcessing(format!("Error escribiendo audio: {e}")))?;
    }
    writer
        .finalize()
        .map_err(|e| DomainError::VoiceProcessing(format!("Error finalizando WAV: {e}")))?;
    Ok(())
}

/// Prepares recorded 16 kHz mono speech for reliable STT recognition:
/// 1. Removes DC offset so quiet microphones don't bias RMS or clip asymmetrically.
/// 2. Applies bounded Automatic Gain Control (AGC) up to +24 dB (`16x`) targeting `-3 dBFS` (`0.72` peak).
/// 3. Prepends 180 ms and appends 240 ms of digital silence so neither Whisper nor SAPI clips
///    the initial consonant or the final word when the pilot releases the wheel PTT button.
fn condition_speech_16k(samples: &[f32]) -> Vec<f32> {
    if samples.is_empty() {
        return Vec::new();
    }
    let mean = samples.iter().copied().sum::<f32>() / samples.len() as f32;
    let mut peak = 0.0_f32;
    for &s in samples {
        let centered = (s - mean).abs();
        if centered > peak {
            peak = centered;
        }
    }
    let gain = if peak > 1e-4 && peak < 0.72 {
        (0.72 / peak).min(16.0)
    } else {
        1.0
    };

    let lead_pad = (TARGET_SAMPLE_RATE as usize * 180) / 1000;
    let tail_pad = (TARGET_SAMPLE_RATE as usize * 240) / 1000;
    let mut out = Vec::with_capacity(lead_pad + samples.len() + tail_pad);
    out.resize(lead_pad, 0.0);
    for &s in samples {
        out.push(((s - mean) * gain).clamp(-0.98, 0.98));
    }
    out.resize(out.len() + tail_pad, 0.0);
    out
}

fn is_whisper_noise_hallucination(text: &str) -> bool {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return true;
    }
    if (trimmed.starts_with('[') && trimmed.ends_with(']'))
        || (trimmed.starts_with('(') && trimmed.ends_with(')'))
    {
        return true;
    }
    let lower = trimmed.to_lowercase();
    const NOISE_PHRASES: &[&str] = &[
        "subtítulos realizados por",
        "subtitulos realizados por",
        "amara.org",
        "gracias por ver",
        "suscríbete",
        "suscribete",
    ];
    NOISE_PHRASES.iter().any(|p| lower.contains(p))
}

fn run_whisper_cli(loc: &WhisperCliLocation, wav_path: &Path) -> Result<String, DomainError> {
    let threads = thread::available_parallelism()
        .map(|n| (n.get() / 2).clamp(2, 8))
        .unwrap_or(4)
        .to_string();
    let output = Command::new(&loc.exe)
        .args([
            "-m",
            loc.model.to_str().unwrap_or(""),
            "-f",
            wav_path.to_str().unwrap_or(""),
            "-l",
            "es",
            "-t",
            &threads,
            "-bo",
            "1",
            "-bs",
            "1",
            "--no-timestamps",
            "-nt",
            "--prompt",
            WHISPER_DOMAIN_PROMPT,
        ])
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .map_err(|e| DomainError::VoiceProcessing(format!("Error ejecutando whisper-cli: {e}")))?;

    if !output.status.success() {
        return Err(DomainError::VoiceProcessing(
            "whisper-cli falló al transcribir el audio.".to_string(),
        ));
    }
    let text = String::from_utf8_lossy(&output.stdout).trim().to_string();
    if is_whisper_noise_hallucination(&text) {
        return Ok(String::new());
    }
    Ok(text)
}

/// Selects the channel with the highest energy in the chunk so single-channel speech
/// on multi-channel USB audio interfaces is never attenuated across unused channels.
fn dominant_channel_f32(data: &[f32], channels: usize) -> usize {
    let mut energies = vec![0.0_f64; channels];
    for frame in data.chunks_exact(channels) {
        for (ch, &sample) in frame.iter().enumerate() {
            let s = f64::from(sample);
            energies[ch] += s * s;
        }
    }
    energies
        .iter()
        .enumerate()
        .max_by(|(_, a), (_, b)| a.total_cmp(b))
        .map_or(0, |(idx, _)| idx)
}

fn downmix_interleaved_f32(data: &[f32], channels: usize, out: &mut Vec<f32>, max_samples: usize) {
    if channels == 0 || out.len() >= max_samples {
        return;
    }
    if channels == 1 {
        let remaining = max_samples - out.len();
        out.extend_from_slice(&data[..data.len().min(remaining)]);
        return;
    }
    let dominant_ch = dominant_channel_f32(data, channels);
    for frame in data.chunks_exact(channels) {
        if out.len() >= max_samples {
            break;
        }
        out.push(frame[dominant_ch]);
    }
}

fn downmix_interleaved_i16(data: &[i16], channels: usize, out: &mut Vec<f32>, max_samples: usize) {
    if channels == 0 || out.len() >= max_samples {
        return;
    }
    if channels == 1 {
        for &s in data {
            if out.len() >= max_samples {
                break;
            }
            out.push(f32::from(s) / f32::from(i16::MAX));
        }
        return;
    }
    let mut energies = vec![0.0_f64; channels];
    for frame in data.chunks_exact(channels) {
        for (ch, &sample) in frame.iter().enumerate() {
            let s = f64::from(sample);
            energies[ch] += s * s;
        }
    }
    let dominant_ch = energies
        .iter()
        .enumerate()
        .max_by(|(_, a), (_, b)| a.total_cmp(b))
        .map_or(0, |(idx, _)| idx);

    for frame in data.chunks_exact(channels) {
        if out.len() >= max_samples {
            break;
        }
        out.push(f32::from(frame[dominant_ch]) / f32::from(i16::MAX));
    }
}

fn compute_rms_energy(samples: &[f32]) -> f32 {
    if samples.is_empty() {
        return 0.0;
    }
    (samples.iter().map(|s| s * s).sum::<f32>() / samples.len() as f32).sqrt()
}

// Keep cpal::Stream strictly wrapped behind Mutex inside one control slot.
struct ActiveCapture {
    capture_id: u64,
    stream: Option<Stream>,
    samples: Arc<Mutex<Vec<f32>>>,
    sample_rate: u32,
    cancel_watchdog: Arc<(Mutex<bool>, Condvar)>,
}

impl Drop for ActiveCapture {
    fn drop(&mut self) {
        let (lock, cvar) = &*self.cancel_watchdog;
        if let Ok(mut cancelled) = lock.lock() {
            *cancelled = true;
            cvar.notify_all();
        }
    }
}

unsafe impl Send for ActiveCapture {}

struct RecorderInner {
    capture: Mutex<Option<ActiveCapture>>,
    next_capture_id: AtomicU64,
    model_size: Mutex<String>,
    on_transcript: Arc<dyn Fn(String) + Send + Sync>,
    on_state: Arc<dyn Fn(bool, Option<String>) + Send + Sync>,
}

impl RecorderInner {
    fn current_engine(&self) -> SttEngine {
        let model = self
            .model_size
            .lock()
            .map(|g| g.clone())
            .unwrap_or_else(|_| "base".to_string());
        resolve_stt_engine(&model)
    }
}

fn spawn_watchdog(
    inner: Arc<RecorderInner>,
    capture_id: u64,
    cancel_watchdog: Arc<(Mutex<bool>, Condvar)>,
    timeout: Duration,
) {
    thread::Builder::new()
        .name("fda-stt-watchdog".into())
        .spawn(move || {
            let (lock, cvar) = &*cancel_watchdog;
            if let Ok(guard) = lock.lock() {
                let (guard, _) = cvar
                    .wait_timeout_while(guard, timeout, |cancelled| !*cancelled)
                    .unwrap_or_else(|e| e.into_inner());
                if *guard {
                    return;
                }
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
            if slot.as_ref().is_none_or(|c| c.capture_id != expected_id) {
                return false;
            }
        }
        slot.take()
    };

    let Some(mut active) = active else {
        return false;
    };

    {
        let (lock, cvar) = &*active.cancel_watchdog;
        if let Ok(mut cancelled) = lock.lock() {
            *cancelled = true;
            cvar.notify_all();
        }
    }
    drop(active.stream.take());
    (inner.on_state)(false, None);

    let raw_samples = active
        .samples
        .lock()
        .map(|b| b.clone())
        .unwrap_or_default();
    if raw_samples.is_empty() {
        return true;
    }

    let energy = compute_rms_energy(&raw_samples);
    if energy < MIN_RMS_ENERGY {
        (inner.on_state)(
            false,
            Some("No se detectó voz: revisa el micrófono predeterminado de Windows.".to_string()),
        );
        return true;
    }

    let engine = inner.current_engine();
    if matches!(engine, SttEngine::Unavailable) {
        return true;
    }

    let resampled = resample_linear(&raw_samples, active.sample_rate, TARGET_SAMPLE_RATE);
    let samples_16k = condition_speech_16k(&resampled);
    let on_transcript = Arc::clone(&inner.on_transcript);
    let on_state = Arc::clone(&inner.on_state);
    thread::Builder::new()
        .name("fda-stt-worker".into())
        .spawn(move || {
            let wav_path =
                std::env::temp_dir().join(format!("fda_ptt_{}.wav", uuid::Uuid::new_v4()));
            let outcome = write_wav_16k(&wav_path, &samples_16k).and_then(|()| match &engine {
                SttEngine::Whisper(loc) => run_whisper_cli(loc, &wav_path),
                SttEngine::WindowsSapi => run_sapi_recognizer(&wav_path),
                SttEngine::Unavailable => Ok(String::new()),
            });
            let _ = fs::remove_file(&wav_path);

            match outcome {
                Ok(text) if !text.is_empty() => (on_transcript)(text),
                Ok(_) => (on_state)(
                    false,
                    Some("No entendí el mensaje de radio. Repite más cerca del micrófono.".to_string()),
                ),
                Err(err) => (on_state)(false, Some(err.to_string())),
            }
        })
        .ok();
    true
}

pub struct PushToTalkRecorder {
    inner: Arc<RecorderInner>,
}

impl PushToTalkRecorder {
    pub fn new(
        model_size: String,
        on_transcript: Arc<dyn Fn(String) + Send + Sync>,
        on_state: Arc<dyn Fn(bool, Option<String>) + Send + Sync>,
    ) -> Self {
        Self {
            inner: Arc::new(RecorderInner {
                capture: Mutex::new(None),
                next_capture_id: AtomicU64::new(0),
                model_size: Mutex::new(model_size),
                on_transcript,
                on_state,
            }),
        }
    }

    pub fn set_model_size(&self, model_size: String) {
        if let Ok(mut guard) = self.inner.model_size.lock() {
            *guard = model_size;
        }
    }

    fn current_engine(&self) -> SttEngine {
        self.inner.current_engine()
    }

    pub fn is_stt_available(&self) -> bool {
        !matches!(self.current_engine(), SttEngine::Unavailable)
    }

    pub fn backend_name(&self) -> &'static str {
        self.current_engine().name()
    }

    pub fn start_recording(&self) {
        if matches!(self.current_engine(), SttEngine::Unavailable) {
            (self.inner.on_state)(
                false,
                Some("No hay reconocedor de voz en español. Instala el paquete de voz Español en Windows (Configuración › Hora e idioma › Voz) o coloca whisper-cli.exe y ggml-base.bin en %APPDATA%\\FDA Race Engineer\\models\\whisper\\.".to_string()),
            );
            return;
        }

        let Ok(mut slot) = self.inner.capture.lock() else {
            return;
        };
        if slot.is_some() {
            return;
        }

        let host = cpal::default_host();
        let Some(device) = host.default_input_device() else {
            (self.inner.on_state)(false, Some("No se detectó ningún micrófono.".to_string()));
            return;
        };
        let Ok(config) = device.default_input_config() else {
            (self.inner.on_state)(
                false,
                Some("No se pudo leer la configuración del micrófono.".to_string()),
            );
            return;
        };

        let sample_rate = config.sample_rate().0;
        let channels = usize::from(config.channels());
        let max_samples = sample_rate as usize * MAX_RECORD_SECONDS;
        let buffer = Arc::new(Mutex::new(Vec::<f32>::with_capacity(sample_rate as usize * 4)));
        let buffer_cb = Arc::clone(&buffer);

        let stream_res = match config.sample_format() {
            cpal::SampleFormat::F32 => device.build_input_stream(
                &config.into(),
                move |data: &[f32], _| {
                    if let Ok(mut buf) = buffer_cb.lock() {
                        downmix_interleaved_f32(data, channels, &mut buf, max_samples);
                    }
                },
                |_| {},
                None,
            ),
            cpal::SampleFormat::I16 => device.build_input_stream(
                &config.into(),
                move |data: &[i16], _| {
                    if let Ok(mut buf) = buffer_cb.lock() {
                        downmix_interleaved_i16(data, channels, &mut buf, max_samples);
                    }
                },
                |_| {},
                None,
            ),
            _ => {
                (self.inner.on_state)(false, Some("Formato de micrófono no soportado.".to_string()));
                return;
            }
        };

        let Ok(stream) = stream_res else {
            (self.inner.on_state)(false, Some("No se pudo iniciar la captura de micrófono.".to_string()));
            return;
        };
        if stream.play().is_err() {
            (self.inner.on_state)(false, Some("Error al abrir flujo de audio.".to_string()));
            return;
        }

        let capture_id = self.inner.next_capture_id.fetch_add(1, Ordering::SeqCst) + 1;
        let cancel_watchdog = Arc::new((Mutex::new(false), Condvar::new()));
        *slot = Some(ActiveCapture {
            capture_id,
            stream: Some(stream),
            samples: buffer,
            sample_rate,
            cancel_watchdog: Arc::clone(&cancel_watchdog),
        });
        drop(slot);
        (self.inner.on_state)(true, None);
        spawn_watchdog(
            Arc::clone(&self.inner),
            capture_id,
            cancel_watchdog,
            Duration::from_secs(MAX_RECORD_SECONDS as u64),
        );
    }

    pub fn stop_recording(&self) {
        stop_recording_internal(&self.inner, None);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicUsize;

    #[test]
    fn detects_spanish_recognizer_from_registry_output() {
        let es = "HKEY_LOCAL_MACHINE\\...\\MS-3082-80-DESK\\Attributes\n    Language    REG_SZ    C0A;40A\n";
        let en = "HKEY_LOCAL_MACHINE\\...\\MS-1033-80-DESK\\Attributes\n    Language    REG_SZ    409;9\n";
        assert!(registry_output_has_spanish(es));
        assert!(!registry_output_has_spanish(en));
        assert!(registry_output_has_spanish(&format!("{en}{es}")));
    }

    #[test]
    fn multi_channel_downmix_preserves_single_channel_speech_energy() {
        // 8-channel audio interface with speech on channel 3 only (amplitude 0.002).
        // Naive averaging across 8 channels would yield 0.00025 < MIN_RMS_ENERGY (0.0015).
        let mut interleaved = Vec::new();
        for _ in 0..100 {
            for ch in 0..8 {
                interleaved.push(if ch == 2 { 0.002_f32 } else { 0.0_f32 });
            }
        }
        let mut mono = Vec::new();
        downmix_interleaved_f32(&interleaved, 8, &mut mono, 1000);
        assert_eq!(mono.len(), 100);
        let rms = compute_rms_energy(&mono);
        assert!(
            rms >= MIN_RMS_ENERGY,
            "expected rms {rms} >= {MIN_RMS_ENERGY}"
        );

        // Silent frame remains below threshold.
        let silent = vec![0.0_f32; 80];
        let mut silent_mono = Vec::new();
        downmix_interleaved_f32(&silent, 8, &mut silent_mono, 1000);
        assert!(compute_rms_energy(&silent_mono) < MIN_RMS_ENERGY);
    }

    #[test]
    fn watchdog_stale_capture_id_does_not_cancel_newer_recording() {
        let state_changes = Arc::new(AtomicUsize::new(0));
        let state_cb = Arc::clone(&state_changes);
        let recorder = PushToTalkRecorder::new(
            "base".to_string(),
            Arc::new(|_| {}),
            Arc::new(move |_, _| {
                state_cb.fetch_add(1, Ordering::SeqCst);
            }),
        );

        // Start capture 1 with a short watchdog timer, then immediately replace with capture 2.
        let cancel_1 = Arc::new((Mutex::new(false), Condvar::new()));
        let cancel_2 = Arc::new((Mutex::new(false), Condvar::new()));
        {
            let mut slot = recorder.inner.capture.lock().unwrap();
            *slot = Some(ActiveCapture {
                capture_id: 1,
                stream: None,
                samples: Arc::new(Mutex::new(Vec::new())),
                sample_rate: 16_000,
                cancel_watchdog: Arc::clone(&cancel_1),
            });
        }
        spawn_watchdog(
            Arc::clone(&recorder.inner),
            1,
            cancel_1,
            Duration::from_millis(20),
        );

        // Supersede with capture 2 (simulating fast stop + restart before stale timer fires).
        {
            let mut slot = recorder.inner.capture.lock().unwrap();
            *slot = Some(ActiveCapture {
                capture_id: 2,
                stream: None,
                samples: Arc::new(Mutex::new(Vec::new())),
                sample_rate: 16_000,
                cancel_watchdog: Arc::clone(&cancel_2),
            });
        }

        // Wait past capture 1's watchdog timeout.
        thread::sleep(Duration::from_millis(50));

        // Capture 2 must still be active and untouched.
        assert_eq!(state_changes.load(Ordering::SeqCst), 0);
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

        // Matching capture_id = 2 stops capture 2 cleanly.
        assert!(stop_recording_internal(&recorder.inner, Some(2)));
        assert_eq!(state_changes.load(Ordering::SeqCst), 1);
        assert!(recorder.inner.capture.lock().unwrap().is_none());
    }

    #[test]
    fn conditions_quiet_speech_with_dc_removal_agc_and_silence_padding() {
        // Quiet signal (peak 0.03 + DC offset 0.01) -> should remove DC, boost near 0.72, and pad 420ms
        let mut raw = Vec::with_capacity(8000);
        for i in 0..8000 {
            let wave = if i % 40 < 20 { 0.03_f32 } else { -0.03_f32 };
            raw.push(wave + 0.01);
        }
        let conditioned = condition_speech_16k(&raw);
        let expected_pad = (TARGET_SAMPLE_RATE as usize * (180 + 240)) / 1000;
        assert_eq!(conditioned.len(), raw.len() + expected_pad);
        let peak = conditioned.iter().map(|s| s.abs()).fold(0.0_f32, f32::max);
        assert!(
            (0.45..=0.80).contains(&peak),
            "expected boosted peak near 0.48..0.72, got {peak}"
        );
        // Leading and trailing samples are pure silence
        assert_eq!(conditioned[0], 0.0);
        assert_eq!(*conditioned.last().unwrap(), 0.0);
    }
}
