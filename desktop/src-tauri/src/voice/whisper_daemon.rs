//! Supervised warm `whisper-server.exe` local daemon (`127.0.0.1`) keeping the Spanish GGML model
//! resident in RAM for `<350 ms` Push-to-Talk inference without reloading 190 MB from disk.

use std::io::{BufRead, BufReader, Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::os::windows::process::CommandExt;
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use serde::Deserialize;

use crate::core::diagnostics::DiagnosticHub;
use crate::core::errors::DomainError;
use crate::voice::job_guard::KillOnCloseJob;
use crate::voice::stt_backends::{
    optimal_whisper_threads, sanitize_whisper_transcript, WhisperAssets, CREATE_NO_WINDOW,
    WHISPER_GLOSSARY_PROMPT,
};

const STARTUP_TIMEOUT: Duration = Duration::from_millis(5_500);
const HTTP_IO_TIMEOUT: Duration = Duration::from_secs(9);

struct RunningDaemon {
    child: Child,
    port: u16,
    model_path: PathBuf,
    recent_stderr: Arc<Mutex<Vec<String>>>,
}

#[derive(Deserialize)]
struct WhisperServerJsonResponse {
    #[serde(default)]
    text: String,
    #[serde(default)]
    error: Option<String>,
}

pub struct WhisperServerDaemon {
    state: Mutex<Option<RunningDaemon>>,
    job_guard: Option<KillOnCloseJob>,
}

impl Default for WhisperServerDaemon {
    fn default() -> Self {
        Self::new()
    }
}

impl WhisperServerDaemon {
    pub fn new() -> Self {
        Self {
            state: Mutex::new(None),
            job_guard: KillOnCloseJob::new(),
        }
    }

    pub fn is_warm(&self) -> bool {
        let Ok(mut guard) = self.state.lock() else {
            return false;
        };
        if let Some(ref mut daemon) = *guard {
            if matches!(daemon.child.try_wait(), Ok(None)) {
                return true;
            }
        }
        *guard = None;
        false
    }

    /// Pre-warms `whisper-server.exe` in a background thread so the first PTT press is instant.
    pub fn prewarm_async(self: &Arc<Self>, assets: WhisperAssets, diag: Arc<DiagnosticHub>) {
        let daemon = Arc::clone(self);
        thread::Builder::new()
            .name("fda-whisper-prewarm".into())
            .spawn(move || {
                let _ = daemon.ensure_started(&assets, &diag);
            })
            .ok();
    }

    pub fn shutdown(&self) {
        if let Ok(mut guard) = self.state.lock() {
            if let Some(mut running) = guard.take() {
                let _ = running.child.kill();
                let _ = running.child.wait();
            }
        }
    }

    fn ensure_started(&self, assets: &WhisperAssets, diag: &DiagnosticHub) -> Result<u16, DomainError> {
        let Some(ref server_exe) = assets.server_exe else {
            return Err(DomainError::VoiceProcessing(
                "whisper-server.exe no está instalado.".to_string(),
            ));
        };

        let mut guard = self.state.lock().map_err(|_| {
            DomainError::VoiceProcessing("Estado de whisper-server bloqueado.".to_string())
        })?;

        if let Some(ref mut existing) = *guard {
            let alive = matches!(existing.child.try_wait(), Ok(None));
            if alive && existing.model_path == assets.model_path {
                return Ok(existing.port);
            }
            let _ = existing.child.kill();
            let _ = existing.child.wait();
            *guard = None;
        }

        let port = pick_ephemeral_port()?;
        let threads = optimal_whisper_threads();
        let mut cmd = Command::new(server_exe);
        if let Some(bin_dir) = server_exe.parent() {
            cmd.current_dir(bin_dir);
        }

        let mut child = cmd
            .args([
                "-m",
                assets.model_path.to_str().unwrap_or(""),
                "-l",
                "es",
                "-t",
                &threads,
                "--host",
                "127.0.0.1",
                "--port",
                &port.to_string(),
                "-nt",
                "-sns",
                "-nth",
                "0.55",
                "--prompt",
                WHISPER_GLOSSARY_PROMPT,
            ])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .creation_flags(CREATE_NO_WINDOW)
            .spawn()
            .map_err(|e| {
                diag.error(
                    "VOICE_STT",
                    "No se pudo iniciar whisper-server.exe",
                    Some(e.to_string()),
                );
                DomainError::VoiceProcessing(format!("Error iniciando whisper-server: {e}"))
            })?;

        if let Some(ref job) = self.job_guard {
            job.attach(&child);
        }

        let recent_stderr = Arc::new(Mutex::new(Vec::<String>::with_capacity(12)));
        if let Some(stderr_pipe) = child.stderr.take() {
            let stderr_store = Arc::clone(&recent_stderr);
            thread::Builder::new()
                .name("fda-whisper-stderr".into())
                .spawn(move || {
                    let reader = BufReader::new(stderr_pipe);
                    for line in reader.lines().map_while(Result::ok) {
                        let trimmed = line.trim().to_string();
                        if trimmed.is_empty() {
                            continue;
                        }
                        if let Ok(mut lines) = stderr_store.lock() {
                            if lines.len() >= 12 {
                                lines.remove(0);
                            }
                            lines.push(trimmed);
                        }
                    }
                })
                .ok();
        }

        let addr = SocketAddr::from(([127, 0, 0, 1], port));
        let start = Instant::now();
        let mut ready = false;
        while start.elapsed() < STARTUP_TIMEOUT {
            if let Ok(Some(status)) = child.try_wait() {
                let err_tail = recent_stderr
                    .lock()
                    .map(|v| v.join(" | "))
                    .unwrap_or_default();
                diag.error(
                    "VOICE_STT",
                    format!("whisper-server terminó prematuramente ({status})"),
                    Some(err_tail.clone()),
                );
                return Err(DomainError::VoiceProcessing(format!(
                    "whisper-server cerró al cargar modelo ({status})."
                )));
            }
            if TcpStream::connect_timeout(&addr, Duration::from_millis(80)).is_ok() {
                ready = true;
                break;
            }
            thread::sleep(Duration::from_millis(65));
        }

        if !ready {
            let _ = child.kill();
            let _ = child.wait();
            let err_tail = recent_stderr
                .lock()
                .map(|v| v.join(" | "))
                .unwrap_or_default();
            diag.warn(
                "VOICE_STT",
                "Tiempo agotado esperando arranque de whisper-server; se usará fallback CLI.",
                Some(err_tail),
            );
            return Err(DomainError::VoiceProcessing(
                "Tiempo agotado esperando a whisper-server local.".to_string(),
            ));
        }

        diag.info(
            "VOICE_STT",
            format!(
                "whisper-server activo en 127.0.0.1:{port} con modelo {}",
                assets.model_label
            ),
            None,
        );

        *guard = Some(RunningDaemon {
            child,
            port,
            model_path: assets.model_path.clone(),
            recent_stderr,
        });
        Ok(port)
    }

    pub fn transcribe_wav_bytes(
        &self,
        assets: &WhisperAssets,
        wav_bytes: &[u8],
        diag: &DiagnosticHub,
    ) -> Result<String, DomainError> {
        let port = self.ensure_started(assets, diag)?;
        match post_inference_multipart(port, wav_bytes) {
            Ok(raw_text) => Ok(sanitize_whisper_transcript(&raw_text).unwrap_or_default()),
            Err(err) => {
                let stderr_context = self
                    .state
                    .lock()
                    .ok()
                    .and_then(|g| {
                        g.as_ref()
                            .and_then(|d| d.recent_stderr.lock().ok().map(|v| v.join(" | ")))
                    });
                diag.warn(
                    "VOICE_STT",
                    format!("Fallo petición HTTP a whisper-server ({err}); reiniciando demonio."),
                    stderr_context,
                );
                self.shutdown();
                Err(err)
            }
        }
    }
}

impl Drop for WhisperServerDaemon {
    fn drop(&mut self) {
        self.shutdown();
    }
}

fn pick_ephemeral_port() -> Result<u16, DomainError> {
    let listener = TcpListener::bind("127.0.0.1:0")
        .map_err(|e| DomainError::VoiceProcessing(format!("Sin puerto local disponible: {e}")))?;
    let port = listener
        .local_addr()
        .map_err(|e| DomainError::VoiceProcessing(format!("Error leyendo puerto local: {e}")))?
        .port();
    Ok(port)
}

fn append_text_field(body: &mut Vec<u8>, boundary: &str, name: &str, value: &str) {
    let _ = write!(
        body,
        "--{boundary}\r\nContent-Disposition: form-data; name=\"{name}\"\r\n\r\n{value}\r\n"
    );
}

fn post_inference_multipart(port: u16, wav_bytes: &[u8]) -> Result<String, DomainError> {
    let boundary = "----FdaRaceEngineerWhisperBoundary7MA4YWxk";
    let mut body = Vec::with_capacity(wav_bytes.len() + 1024);

    let _ = write!(
        body,
        "--{boundary}\r\nContent-Disposition: form-data; name=\"file\"; filename=\"ptt.wav\"\r\nContent-Type: audio/wav\r\n\r\n"
    );
    body.extend_from_slice(wav_bytes);
    body.extend_from_slice(b"\r\n");

    append_text_field(&mut body, boundary, "language", "es");
    append_text_field(&mut body, boundary, "temperature", "0.0");
    append_text_field(&mut body, boundary, "temperature_inc", "0.2");
    append_text_field(&mut body, boundary, "response_format", "json");
    append_text_field(&mut body, boundary, "prompt", WHISPER_GLOSSARY_PROMPT);
    let _ = write!(body, "--{boundary}--\r\n");

    let addr = SocketAddr::from(([127, 0, 0, 1], port));
    let mut stream = TcpStream::connect_timeout(&addr, Duration::from_secs(1))
        .map_err(|e| DomainError::VoiceProcessing(format!("Conexión a whisper-server falló: {e}")))?;
    let _ = stream.set_write_timeout(Some(HTTP_IO_TIMEOUT));
    let _ = stream.set_read_timeout(Some(HTTP_IO_TIMEOUT));

    let header = format!(
        "POST /inference HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nContent-Type: multipart/form-data; boundary={boundary}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        body.len()
    );
    stream
        .write_all(header.as_bytes())
        .and_then(|()| stream.write_all(&body))
        .and_then(|()| stream.flush())
        .map_err(|e| DomainError::VoiceProcessing(format!("Error enviando audio a whisper-server: {e}")))?;

    let mut raw_resp = Vec::with_capacity(1024);
    stream
        .read_to_end(&mut raw_resp)
        .map_err(|e| DomainError::VoiceProcessing(format!("Error leyendo respuesta de whisper-server: {e}")))?;

    let resp_str = String::from_utf8_lossy(&raw_resp);
    let (headers_part, json_body) = resp_str
        .split_once("\r\n\r\n")
        .or_else(|| resp_str.split_once("\n\n"))
        .ok_or_else(|| DomainError::VoiceProcessing("Respuesta HTTP inválida de whisper-server.".into()))?;

    let status_ok = headers_part
        .lines()
        .next()
        .is_some_and(|line| line.contains(" 200 "));
    if !status_ok {
        return Err(DomainError::VoiceProcessing(format!(
            "whisper-server devolvió estado no exitoso: {}",
            headers_part.lines().next().unwrap_or("HTTP error")
        )));
    }

    // Handle optional chunked transfer framing by extracting the JSON object slice `{ ... }`
    let json_slice = match (json_body.find('{'), json_body.rfind('}')) {
        (Some(start), Some(end)) if end >= start => &json_body[start..=end],
        _ => json_body.trim(),
    };

    let parsed: WhisperServerJsonResponse = serde_json::from_str(json_slice).map_err(|e| {
        DomainError::VoiceProcessing(format!("JSON inválido de whisper-server: {e}"))
    })?;
    if let Some(err_msg) = parsed.error {
        return Err(DomainError::VoiceProcessing(err_msg));
    }
    Ok(parsed.text)
}
