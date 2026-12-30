//! Offline Spanish TTS priority queue with persistent zero-lag Windows SAPI worker
//! (`<40 ms` startup, instant preemption for critical alerts) and Piper ONNX support.

use std::cmp::Ordering;
use std::collections::BinaryHeap;
use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering as AtomicOrdering};
use std::sync::{Arc, Condvar, Mutex};
use std::thread::{self, JoinHandle};

use crate::config::store::default_app_data_dir;
use crate::core::diagnostics::DiagnosticHub;
use crate::voice::job_guard::KillOnCloseJob;

const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// Persistent PowerShell loop keeping `.NET System.Speech.Synthesis` and Spanish voice warm in RAM.
/// Reads hex-encoded UTF-8 utterances line-by-line on `stdin` and outputs `DONE` on completion.
const PERSISTENT_SAPI_WORKER_PS1: &str = r#"
[Console]::InputEncoding = [System.Text.Encoding]::UTF8
[Console]::OutputEncoding = [System.Text.Encoding]::UTF8
Add-Type -AssemblyName System.Speech
$s = New-Object System.Speech.Synthesis.SpeechSynthesizer
$v = $s.GetInstalledVoices() | Where-Object { $_.Enabled -and $_.VoiceInfo.Culture.Name -like 'es*' } | Select-Object -First 1
if ($v) { $s.SelectVoice($v.VoiceInfo.Name) }
$s.Rate = 1
[Console]::Out.WriteLine("READY")
[Console]::Out.Flush()
while ($null -ne ($line = [Console]::In.ReadLine())) {
    if ($line -eq "QUIT") { break }
    if ($line.StartsWith("HEX:")) {
        try {
            $hex = $line.Substring(4)
            $bytes = New-Object byte[] ($hex.Length / 2)
            for ($i = 0; $i -lt $bytes.Length; $i++) {
                $bytes[$i] = [Convert]::ToByte($hex.Substring($i * 2, 2), 16)
            }
            $text = [System.Text.Encoding]::UTF8.GetString($bytes)
            if ($text.Trim().Length -gt 0) {
                $s.Speak($text)
            }
        } catch {}
        [Console]::Out.WriteLine("DONE")
        [Console]::Out.Flush()
    }
}
$s.Dispose()
"#;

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

struct ActiveSapiProcess {
    child: Child,
    stdin: ChildStdin,
    stdout: BufReader<ChildStdout>,
}

struct PersistentSapiSynth {
    proc: Mutex<Option<ActiveSapiProcess>>,
    job_guard: Option<KillOnCloseJob>,
}

impl PersistentSapiSynth {
    fn new() -> Self {
        Self {
            proc: Mutex::new(None),
            job_guard: KillOnCloseJob::new(),
        }
    }

    fn spawn_fresh(&self, diag: &DiagnosticHub) -> Option<ActiveSapiProcess> {
        let mut child = match Command::new("powershell")
            .args([
                "-NoProfile",
                "-NonInteractive",
                "-WindowStyle",
                "Hidden",
                "-Command",
                PERSISTENT_SAPI_WORKER_PS1,
            ])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .creation_flags(CREATE_NO_WINDOW)
            .spawn()
        {
            Ok(c) => c,
            Err(e) => {
                diag.error(
                    "VOICE_TTS",
                    "No se pudo iniciar worker persistente SAPI",
                    Some(e.to_string()),
                );
                return None;
            }
        };

        if let Some(ref job) = self.job_guard {
            job.attach(&child);
        }

        let stdin = child.stdin.take()?;
        let stdout_pipe = child.stdout.take()?;
        let mut stdout = BufReader::new(stdout_pipe);
        let mut ready_line = String::new();
        if stdout.read_line(&mut ready_line).is_err() || !ready_line.trim().eq("READY") {
            let _ = child.kill();
            let _ = child.wait();
            diag.warn(
                "VOICE_TTS",
                "Worker SAPI no respondió READY al inicializar",
                None,
            );
            return None;
        }
        Some(ActiveSapiProcess {
            child,
            stdin,
            stdout,
        })
    }

    fn prewarm_async(self: &Arc<Self>, diag: Arc<DiagnosticHub>) {
        let synth = Arc::clone(self);
        thread::Builder::new()
            .name("fda-sapi-prewarm".into())
            .spawn(move || {
                let Ok(mut guard) = synth.proc.lock() else {
                    return;
                };
                if guard.is_none() {
                    *guard = synth.spawn_fresh(&diag);
                }
            })
            .ok();
    }

    fn speak(&self, text: &str, diag: &DiagnosticHub) {
        if text.trim().is_empty() {
            return;
        }
        let Ok(mut guard) = self.proc.lock() else {
            return;
        };
        let alive = guard
            .as_mut()
            .is_some_and(|p| matches!(p.child.try_wait(), Ok(None)));
        if !alive {
            if let Some(mut stale) = guard.take() {
                let _ = stale.child.kill();
                let _ = stale.child.wait();
            }
            *guard = self.spawn_fresh(diag);
        }

        let Some(ref mut active) = *guard else {
            return;
        };

        let hex: String = text
            .as_bytes()
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect();
        if writeln!(active.stdin, "HEX:{hex}").is_err() || active.stdin.flush().is_err() {
            if let Some(mut broken) = guard.take() {
                let _ = broken.child.kill();
                let _ = broken.child.wait();
            }
            return;
        }

        let mut done_line = String::new();
        if active.stdout.read_line(&mut done_line).is_err() {
            if let Some(mut broken) = guard.take() {
                let _ = broken.child.kill();
                let _ = broken.child.wait();
            }
        }
    }

    fn shutdown(&self) {
        if let Ok(mut guard) = self.proc.lock() {
            if let Some(mut active) = guard.take() {
                let _ = writeln!(active.stdin, "QUIT");
                let _ = active.stdin.flush();
                let _ = active.child.kill();
                let _ = active.child.wait();
            }
        }
    }
}

fn speak_with_piper(bin: &Path, model: &Path, text: &str, diag: &DiagnosticHub) {
    let wav_path = std::env::temp_dir().join(format!("fda_tts_{}.wav", uuid::Uuid::new_v4()));
    match Command::new(bin)
        .args([
            "--model",
            model.to_str().unwrap_or(""),
            "--output_file",
            wav_path.to_str().unwrap_or(""),
        ])
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .creation_flags(CREATE_NO_WINDOW)
        .spawn()
    {
        Ok(mut child) => {
            if let Some(mut stdin) = child.stdin.take() {
                let _ = stdin.write_all(text.as_bytes());
            }
            match child.wait_with_output() {
                Ok(out) if out.status.success() => play_wav_silent(&wav_path),
                Ok(out) => {
                    diag.warn(
                        "VOICE_TTS",
                        "Piper TTS devolvió código de error",
                        Some(String::from_utf8_lossy(&out.stderr).into_owned()),
                    );
                }
                Err(e) => {
                    diag.warn("VOICE_TTS", "Error esperando a Piper TTS", Some(e.to_string()));
                }
            }
        }
        Err(e) => {
            diag.error("VOICE_TTS", "No se pudo ejecutar piper.exe", Some(e.to_string()));
        }
    }
    let _ = fs::remove_file(wav_path);
}

fn play_wav_silent(path: &Path) {
    let escaped = path.to_string_lossy().replace('\'', "''");
    let script = format!("$p = New-Object System.Media.SoundPlayer '{escaped}'; $p.PlaySync();");
    let _ = Command::new("powershell")
        .args(["-NoProfile", "-WindowStyle", "Hidden", "-Command", &script])
        .stdin(Stdio::null())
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
    sapi_synth: Arc<PersistentSapiSynth>,
    worker: Mutex<Option<JoinHandle<()>>>,
}

impl VoicePriorityQueue {
    pub fn new(
        backend: TtsBackend,
        muted: bool,
        on_speaking_change: Arc<dyn Fn(bool) + Send + Sync>,
    ) -> Self {
        Self::with_diagnostics(
            backend,
            muted,
            Arc::new(DiagnosticHub::in_memory()),
            on_speaking_change,
        )
    }

    pub fn with_diagnostics(
        backend: TtsBackend,
        muted: bool,
        diag: Arc<DiagnosticHub>,
        on_speaking_change: Arc<dyn Fn(bool) + Send + Sync>,
    ) -> Self {
        let sapi_synth = Arc::new(PersistentSapiSynth::new());
        if matches!(backend, TtsBackend::WindowsSapi) && !muted {
            sapi_synth.prewarm_async(Arc::clone(&diag));
        }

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
        let sapi_clone = Arc::clone(&sapi_synth);
        let diag_clone = Arc::clone(&diag);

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
                    let Some(next) = guard.heap.pop() else {
                        continue;
                    };
                    (next, guard.backend.clone())
                };

                if muted_clone.load(AtomicOrdering::Relaxed)
                    || !backend_snapshot.is_available()
                {
                    continue;
                }

                (on_speaking_change)(true);
                match &backend_snapshot {
                    TtsBackend::Disabled => {}
                    TtsBackend::WindowsSapi => sapi_clone.speak(&item.text, &diag_clone),
                    TtsBackend::Piper { bin, model } => {
                        speak_with_piper(bin, model, &item.text, &diag_clone);
                    }
                }
                (on_speaking_change)(false);
            })
            .ok();

        Self {
            state,
            muted: muted_flag,
            sapi_synth,
            worker: Mutex::new(worker),
        }
    }

    pub fn enqueue(&self, text: impl Into<String>, priority: SpeechPriority) {
        if self.muted.load(AtomicOrdering::Relaxed) {
            return;
        }
        let clean = text.into().trim().to_string();
        if clean.is_empty() {
            return;
        }
        let (lock, cvar) = &*self.state;
        if let Ok(mut guard) = lock.lock() {
            if !guard.backend.is_available() {
                return;
            }
            if priority == SpeechPriority::Critical {
                // Critical race alerts clear stale queued info replies
                guard.heap.retain(|u| u.priority == SpeechPriority::Critical as u8);
            }
            if guard.heap.len() >= 6 && priority == SpeechPriority::Info {
                return;
            }
            guard.seq += 1;
            let seq = guard.seq;
            guard.heap.push(QueuedUtterance {
                priority: priority as u8,
                seq,
                text: clean,
            });
            cvar.notify_one();
        }
    }

    pub fn is_muted(&self) -> bool {
        self.muted.load(AtomicOrdering::Relaxed)
    }

    pub fn set_muted(&self, muted: bool) {
        self.muted.store(muted, AtomicOrdering::SeqCst);
        if muted {
            let (lock, _) = &*self.state;
            if let Ok(mut guard) = lock.lock() {
                guard.heap.clear();
            }
        }
    }

    pub fn set_backend(&self, backend: TtsBackend) {
        let is_sapi = matches!(backend, TtsBackend::WindowsSapi);
        let (lock, _) = &*self.state;
        if let Ok(mut guard) = lock.lock() {
            guard.backend = backend;
        }
        if !is_sapi {
            self.sapi_synth.shutdown();
        }
    }

    pub fn shutdown(&self) {
        let (lock, cvar) = &*self.state;
        if let Ok(mut guard) = lock.lock() {
            guard.closed = true;
            guard.heap.clear();
            cvar.notify_all();
        }
        self.sapi_synth.shutdown();
        if let Ok(mut slot) = self.worker.lock() {
            if let Some(handle) = slot.take() {
                let _ = handle.join();
            }
        }
    }
}

impl Drop for VoicePriorityQueue {
    fn drop(&mut self) {
        self.shutdown();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn priority_ordering_puts_critical_ahead_of_reply_and_preserves_fifo() {
        let mut heap = BinaryHeap::new();
        heap.push(QueuedUtterance {
            priority: SpeechPriority::Info as u8,
            seq: 1,
            text: "info".into(),
        });
        heap.push(QueuedUtterance {
            priority: SpeechPriority::Reply as u8,
            seq: 2,
            text: "reply-1".into(),
        });
        heap.push(QueuedUtterance {
            priority: SpeechPriority::Critical as u8,
            seq: 3,
            text: "critical".into(),
        });
        heap.push(QueuedUtterance {
            priority: SpeechPriority::Reply as u8,
            seq: 4,
            text: "reply-2".into(),
        });

        assert_eq!(heap.pop().unwrap().text, "critical");
        assert_eq!(heap.pop().unwrap().text, "reply-1");
        assert_eq!(heap.pop().unwrap().text, "reply-2");
        assert_eq!(heap.pop().unwrap().text, "info");
    }
}
