//! Structured bounded diagnostic ring-buffer, rotating log writer, and voice capture telemetry.

use std::collections::VecDeque;
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use serde::{Deserialize, Serialize};

use crate::core::models::now_ms;

const MAX_DIAGNOSTIC_EVENTS: usize = 250;
const MAX_LOG_FILE_BYTES: u64 = 2 * 1024 * 1024; // 2 MB rotating ceiling

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum DiagnosticLevel {
    Info,
    Warn,
    Error,
}

impl DiagnosticLevel {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Info => "INFO",
            Self::Warn => "WARN",
            Self::Error => "ERROR",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DiagnosticEvent {
    pub seq: u64,
    pub timestamp_ms: i64,
    pub level: DiagnosticLevel,
    pub subsystem: String,
    pub message: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AudioInputDeviceInfo {
    pub id: String,
    pub name: String,
    pub is_default: bool,
    pub sample_rate_hz: u32,
    pub channels: u16,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VoiceCaptureDiagnostic {
    pub timestamp_ms: i64,
    pub device_name: String,
    pub native_sample_rate_hz: u32,
    pub channels: u16,
    pub capture_duration_ms: u64,
    pub speech_duration_ms: u64,
    pub rms_db: f32,
    pub peak_db: f32,
    pub noise_floor_db: f32,
    pub vad_passed: bool,
    pub stt_backend: String,
    pub stt_model: String,
    pub inference_latency_ms: u64,
    pub raw_transcript: String,
    #[serde(default)]
    pub normalized_transcript: String,
    #[serde(default)]
    pub matched_intent: Option<String>,
    #[serde(default)]
    pub intent_confidence: f32,
    #[serde(default)]
    pub match_method: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error_detail: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MicTestResult {
    pub succeeded: bool,
    pub device_name: String,
    pub capture_duration_ms: u64,
    pub speech_duration_ms: u64,
    pub rms_db: f32,
    pub peak_db: f32,
    pub noise_floor_db: f32,
    pub vad_passed: bool,
    pub stt_backend: String,
    pub stt_model: String,
    pub inference_latency_ms: u64,
    pub transcript: String,
    pub normalized_transcript: String,
    pub matched_intent: String,
    pub intent_confidence: f32,
    pub engineer_preview_reply: String,
    pub advice: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SystemDiagnosticsSnapshot {
    pub log_file_path: String,
    pub stt_backend: String,
    pub stt_model_resolved: String,
    pub whisper_server_warm: bool,
    pub tts_backend: String,
    pub selected_input_device: Option<String>,
    pub active_input_device: Option<String>,
    #[serde(default)]
    pub llm_enabled: bool,
    #[serde(default)]
    pub llm_server_warm: bool,
    #[serde(default)]
    pub llm_model_resolved: String,
    #[serde(default)]
    pub llm_last_latency_ms: Option<u64>,
    #[serde(default)]
    pub llm_last_error: Option<String>,
    #[serde(default)]
    pub dialogue_catalog_path: String,
    #[serde(default)]
    pub dialogue_catalog_variants: usize,
    pub last_voice_capture: Option<VoiceCaptureDiagnostic>,
    pub events: Vec<DiagnosticEvent>,
}

struct DiagnosticInner {
    next_seq: u64,
    events: VecDeque<DiagnosticEvent>,
    last_voice_capture: Option<VoiceCaptureDiagnostic>,
    log_path: Option<PathBuf>,
    rotated_path: Option<PathBuf>,
}

pub struct DiagnosticHub {
    inner: Mutex<DiagnosticInner>,
}

impl DiagnosticHub {
    pub fn new(logs_dir: impl AsRef<Path>) -> Self {
        let dir = logs_dir.as_ref();
        let (log_path, rotated_path) = if fs::create_dir_all(dir).is_ok() {
            (
                Some(dir.join("fda-engineer.log")),
                Some(dir.join("fda-engineer.1.log")),
            )
        } else {
            (None, None)
        };
        Self {
            inner: Mutex::new(DiagnosticInner {
                next_seq: 1,
                events: VecDeque::with_capacity(MAX_DIAGNOSTIC_EVENTS),
                last_voice_capture: None,
                log_path,
                rotated_path,
            }),
        }
    }

    pub fn in_memory() -> Self {
        Self {
            inner: Mutex::new(DiagnosticInner {
                next_seq: 1,
                events: VecDeque::with_capacity(MAX_DIAGNOSTIC_EVENTS),
                last_voice_capture: None,
                log_path: None,
                rotated_path: None,
            }),
        }
    }

    pub fn log_file_path(&self) -> String {
        self.inner
            .lock()
            .ok()
            .and_then(|g| g.log_path.as_ref().map(|p| p.to_string_lossy().into_owned()))
            .unwrap_or_default()
    }

    pub fn info(&self, subsystem: &str, message: impl Into<String>, detail: Option<String>) {
        self.record(DiagnosticLevel::Info, subsystem, message.into(), detail);
    }

    pub fn warn(&self, subsystem: &str, message: impl Into<String>, detail: Option<String>) {
        self.record(DiagnosticLevel::Warn, subsystem, message.into(), detail);
    }

    pub fn error(&self, subsystem: &str, message: impl Into<String>, detail: Option<String>) {
        self.record(DiagnosticLevel::Error, subsystem, message.into(), detail);
    }

    pub fn record(
        &self,
        level: DiagnosticLevel,
        subsystem: &str,
        message: String,
        detail: Option<String>,
    ) {
        let Ok(mut guard) = self.inner.lock() else {
            return;
        };
        let seq = guard.next_seq;
        guard.next_seq += 1;
        let sanitized_detail = detail
            .map(|d| d.trim().to_string())
            .filter(|d| !d.is_empty())
            .map(|d| truncate_chars(&d, 600));

        let event = DiagnosticEvent {
            seq,
            timestamp_ms: now_ms(),
            level,
            subsystem: subsystem.to_string(),
            message: truncate_chars(message.trim(), 320),
            detail: sanitized_detail,
        };

        if guard.events.len() >= MAX_DIAGNOSTIC_EVENTS {
            guard.events.pop_front();
        }
        guard.events.push_back(event.clone());

        if let Some(ref log_path) = guard.log_path.clone() {
            append_to_rotating_file(log_path, guard.rotated_path.as_deref(), &event);
        }
    }

    pub fn record_voice_capture(&self, capture: VoiceCaptureDiagnostic) {
        if let Ok(mut guard) = self.inner.lock() {
            guard.last_voice_capture = Some(capture);
        }
    }

    pub fn update_last_voice_intent(
        &self,
        normalized: &str,
        intent: &str,
        confidence: f32,
        match_method: &str,
    ) {
        if let Ok(mut guard) = self.inner.lock() {
            if let Some(ref mut last) = guard.last_voice_capture {
                last.normalized_transcript = normalized.to_string();
                last.matched_intent = Some(intent.to_string());
                last.intent_confidence = confidence;
                last.match_method = match_method.to_string();
            }
        }
    }

    pub fn last_voice_capture(&self) -> Option<VoiceCaptureDiagnostic> {
        self.inner
            .lock()
            .ok()
            .and_then(|g| g.last_voice_capture.clone())
    }

    pub fn events(&self) -> Vec<DiagnosticEvent> {
        self.inner
            .lock()
            .map(|g| g.events.iter().cloned().collect())
            .unwrap_or_default()
    }

    pub fn clear_events(&self) {
        if let Ok(mut guard) = self.inner.lock() {
            guard.events.clear();
        }
    }
}

fn truncate_chars(input: &str, max_chars: usize) -> String {
    if input.chars().count() <= max_chars {
        return input.to_string();
    }
    let mut out: String = input.chars().take(max_chars).collect();
    out.push('…');
    out
}

fn append_to_rotating_file(log_path: &Path, rotated_path: Option<&Path>, event: &DiagnosticEvent) {
    if let Ok(meta) = fs::metadata(log_path) {
        if meta.len() >= MAX_LOG_FILE_BYTES {
            if let Some(rot) = rotated_path {
                let _ = fs::remove_file(rot);
                let _ = fs::rename(log_path, rot);
            } else {
                let _ = fs::remove_file(log_path);
            }
        }
    }

    let Ok(mut file) = OpenOptions::new().create(true).append(true).open(log_path) else {
        return;
    };

    let detail_suffix = event
        .detail
        .as_deref()
        .map(|d| format!(" | detail={}", d.replace(['\r', '\n'], " ")))
        .unwrap_or_default();

    let _ = writeln!(
        file,
        "[{}] #{} [{}] [{}] {}{}",
        event.timestamp_ms,
        event.seq,
        event.level.as_str(),
        event.subsystem,
        event.message.replace(['\r', '\n'], " "),
        detail_suffix
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn temp_logs_dir() -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        std::env::temp_dir().join(format!("fda_diag_test_{nanos}"))
    }

    #[test]
    fn ring_buffer_evicts_oldest_events_and_writes_log_file() {
        let dir = temp_logs_dir();
        let hub = DiagnosticHub::new(&dir);

        for idx in 0..(MAX_DIAGNOSTIC_EVENTS + 15) {
            hub.info("VOICE_STT", format!("Evento {idx}"), Some("ok".into()));
        }

        let events = hub.events();
        assert_eq!(events.len(), MAX_DIAGNOSTIC_EVENTS);
        assert_eq!(events.first().unwrap().message, "Evento 15");
        assert_eq!(
            events.last().unwrap().message,
            format!("Evento {}", MAX_DIAGNOSTIC_EVENTS + 14)
        );

        let log_content = fs::read_to_string(dir.join("fda-engineer.log")).unwrap();
        assert!(log_content.contains("[VOICE_STT] Evento 0"));
        assert!(log_content.contains("detail=ok"));

        hub.clear_events();
        assert!(hub.events().is_empty());
        let _ = fs::remove_dir_all(dir);
    }
}
