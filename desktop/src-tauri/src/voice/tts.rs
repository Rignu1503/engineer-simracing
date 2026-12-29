//! Offline Spanish TTS priority queue (Piper ONNX + zero-dep Windows SAPI fallback).

use std::cmp::Ordering;
use std::collections::BinaryHeap;
use std::fs;
use std::io::Write;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering as AtomicOrdering};
use std::sync::{Arc, Condvar, Mutex};
use std::thread::{self, JoinHandle};

use crate::config::store::default_app_data_dir;

const CREATE_NO_WINDOW: u32 = 0x0800_0000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SpeechPriority {
    Critical = 0,
    Reply = 1,
    Info = 2,
}

#[derive(Debug, Eq, PartialEq)]
struct QueuedUtterance {
    priority: u8,
    seq: u64,
    text: String,
}

impl Ord for QueuedUtterance {
    fn cmp(&self, other: &Self) -> Ordering {
        other
            .priority
            .cmp(&self.priority)
            .then_with(|| other.seq.cmp(&self.seq))
    }
}

impl PartialOrd for QueuedUtterance {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

#[derive(Debug, Clone)]
pub enum TtsBackend {
    Piper { bin: PathBuf, model: PathBuf },
    WindowsSapi,
    Disabled,
}

impl TtsBackend {
    pub fn name(&self) -> &'static str {
        match self {
            Self::Piper { .. } => "piper-onnx",
            Self::WindowsSapi => "windows-sapi",
            Self::Disabled => "disabled",
        }
    }

    pub fn is_available(&self) -> bool {
        !matches!(self, Self::Disabled)
    }
}

fn find_piper_files(explicit_model: &str) -> Option<(PathBuf, PathBuf)> {
    let mut search_dirs = vec![default_app_data_dir().join("models").join("piper")];
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            search_dirs.push(dir.join("models").join("piper"));
        }
    }
    search_dirs.push(PathBuf::from("data").join("models").join("piper"));

    let bin = search_dirs
        .iter()
        .map(|d| d.join("piper.exe"))
        .find(|p| p.is_file())?;

    let model = if !explicit_model.trim().is_empty() {
        let p = PathBuf::from(explicit_model);
        p.is_file().then_some(p)
    } else {
        search_dirs.iter().find_map(|d| {
            let entries = fs::read_dir(d).ok()?;
            entries
                .flatten()
                .map(|e| e.path())
                .find(|p| p.extension().and_then(|s| s.to_str()) == Some("onnx"))
        })
    }?;

    Some((bin, model))
}

pub fn resolve_tts_backend(preference: &str, piper_model_path: &str) -> TtsBackend {
    match preference {
        "disabled" => TtsBackend::Disabled,
        "piper" => find_piper_files(piper_model_path)
            .map(|(bin, model)| TtsBackend::Piper { bin, model })
            .unwrap_or(TtsBackend::Disabled),
        "sapi" => TtsBackend::WindowsSapi,
        _ => {
            if let Some((bin, model)) = find_piper_files(piper_model_path) {
                TtsBackend::Piper { bin, model }
            } else {
                TtsBackend::WindowsSapi
            }
        }
    }
}

fn speak_with_backend(backend: &TtsBackend, text: &str) {
    if text.trim().is_empty() {
        return;
    }
    match backend {
        TtsBackend::Disabled => {}
        TtsBackend::WindowsSapi => {
            let safe = text.replace('\'', "''");
            let script = format!(
                "Add-Type -AssemblyName System.Speech; \
                 $s = New-Object System.Speech.Synthesis.SpeechSynthesizer; \
                 $v = $s.GetInstalledVoices() | Where-Object {{ $_.VoiceInfo.Culture.Name -like 'es*' }} | Select-Object -First 1; \
                 if ($v) {{ $s.SelectVoice($v.VoiceInfo.Name) }}; \
                 $s.Rate = 1; \
                 $s.Speak('{safe}');"
            );
            let _ = Command::new("powershell")
                .args(["-NoProfile", "-WindowStyle", "Hidden", "-Command", &script])
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .creation_flags(CREATE_NO_WINDOW)
                .status();
        }
        TtsBackend::Piper { bin, model } => {
            let wav_path = std::env::temp_dir().join(format!("fda_tts_{}.wav", uuid::Uuid::new_v4()));
            if let Ok(mut child) = Command::new(bin)
                .args([
                    "--model",
                    model.to_str().unwrap_or(""),
                    "--output_file",
                    wav_path.to_str().unwrap_or(""),
                ])
                .stdin(Stdio::piped())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .creation_flags(CREATE_NO_WINDOW)
                .spawn()
            {
                if let Some(mut stdin) = child.stdin.take() {
                    let _ = stdin.write_all(text.as_bytes());
                }
                if child.wait().is_ok_and(|s| s.success()) {
                    play_wav_silent(&wav_path);
                }
            }
            let _ = fs::remove_file(wav_path);
        }
    }
}

fn play_wav_silent(path: &Path) {
    let escaped = path.to_string_lossy().replace('\'', "''");
    let script = format!(
        "$p = New-Object System.Media.SoundPlayer '{escaped}'; $p.PlaySync();"
    );
    let _ = Command::new("powershell")
        .args(["-NoProfile", "-WindowStyle", "Hidden", "-Command", &script])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .creation_flags(CREATE_NO_WINDOW)
        .status();
}

struct QueueState {
    heap: BinaryHeap<QueuedUtterance>,
    seq: u64,
    backend: TtsBackend,
    closed: bool,
}

pub struct VoicePriorityQueue {
    state: Arc<(Mutex<QueueState>, Condvar)>,
    muted: Arc<AtomicBool>,
    worker: Option<JoinHandle<()>>,
}

impl VoicePriorityQueue {
    pub fn new(
        backend: TtsBackend,
        muted: bool,
        on_speaking_change: Arc<dyn Fn(bool) + Send + Sync>,
    ) -> Self {
        let state = Arc::new((
            Mutex::new(QueueState {
                heap: BinaryHeap::new(),
                seq: 0,
                backend,
                closed: false,
            }),
            Condvar::new(),
        ));
        let muted_flag = Arc::new(AtomicBool::new(muted));

        let state_clone = Arc::clone(&state);
        let muted_clone = Arc::clone(&muted_flag);
        let worker = thread::Builder::new()
            .name("fda-tts-worker".into())
            .spawn(move || loop {
                let (item, backend_snapshot) = {
                    let (lock, cvar) = &*state_clone;
                    let mut guard = match lock.lock() {
                        Ok(g) => g,
                        Err(_) => return,
                    };
                    while guard.heap.is_empty() && !guard.closed {
                        guard = match cvar.wait(guard) {
                            Ok(g) => g,
                            Err(_) => return,
                        };
                    }
                    if guard.closed {
                        return;
                    }
                    (guard.heap.pop(), guard.backend.clone())
                };
                if let Some(utterance) = item {
                    if muted_clone.load(AtomicOrdering::Relaxed) || !backend_snapshot.is_available() {
                        continue;
                    }
                    on_speaking_change(true);
                    speak_with_backend(&backend_snapshot, &utterance.text);
                    on_speaking_change(false);
                }
            })
            .ok();

        Self {
            state,
            muted: muted_flag,
            worker,
        }
    }

    pub fn backend(&self) -> TtsBackend {
        self.state
            .0
            .lock()
            .map(|g| g.backend.clone())
            .unwrap_or(TtsBackend::Disabled)
    }

    pub fn set_backend(&self, backend: TtsBackend) {
        if let Ok(mut guard) = self.state.0.lock() {
            guard.backend = backend;
        }
    }

    pub fn set_muted(&self, muted: bool) {
        self.muted.store(muted, AtomicOrdering::Relaxed);
    }

    pub fn is_muted(&self) -> bool {
        self.muted.load(AtomicOrdering::Relaxed)
    }

    pub fn enqueue(&self, text: impl Into<String>, priority: SpeechPriority) {
        if self.is_muted() {
            return;
        }
        let text = text.into();
        if text.trim().is_empty() {
            return;
        }
        let (lock, cvar) = &*self.state;
        if let Ok(mut guard) = lock.lock() {
            if !guard.backend.is_available() {
                return;
            }
            if guard.heap.len() >= 32 {
                guard.heap.clear();
            }
            guard.seq += 1;
            let seq = guard.seq;
            guard.heap.push(QueuedUtterance {
                priority: priority as u8,
                seq,
                text,
            });
            cvar.notify_one();
        }
    }
}

impl Drop for VoicePriorityQueue {
    fn drop(&mut self) {
        let (lock, cvar) = &*self.state;
        if let Ok(mut guard) = lock.lock() {
            guard.closed = true;
            cvar.notify_all();
        }
        if let Some(handle) = self.worker.take() {
            let _ = handle.join();
        }
    }
}
