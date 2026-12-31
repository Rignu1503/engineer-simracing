//! Optional supervised local `llama-server.exe` daemon (`127.0.0.1`) for Qwen2.5-1.5B-Instruct Q4_K_M.
//! Follows the exact same warm-RAM + Windows `KillOnCloseJob` pattern as `WhisperServerDaemon`:
//! - Consumes `0 MB RAM` when disabled (`llm_enabled == false`).
//! - Immediate `shutdown()` frees ~1.1 GB RAM the instant the user turns the toggle OFF.

use std::fs;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::os::windows::process::CommandExt;
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

use crate::ai::conversation_memory::ConversationTurn;
use crate::config::store::default_app_data_dir;
use crate::core::diagnostics::DiagnosticHub;
use crate::core::errors::DomainError;
use crate::voice::job_guard::KillOnCloseJob;
use crate::voice::stt_backends::CREATE_NO_WINDOW;

const STARTUP_TIMEOUT: Duration = Duration::from_secs(12);

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LocalLlmStatus {
    pub enabled: bool,
    pub server_warm: bool,
    pub assets_ready: bool,
    pub server_exe_path: Option<String>,
    pub model_path: Option<String>,
    pub model_label: String,
    pub expected_models_dir: String,
    pub last_latency_ms: Option<u64>,
    pub last_error: Option<String>,
}

#[derive(Debug, Clone)]
pub struct GroundedLlmQuery<'a> {
    pub system_prompt: &'a str,
    pub facts_json: &'a str,
    pub recent_turns: &'a [ConversationTurn],
    pub driver_question: &'a str,
    pub max_tokens: u16,
    pub timeout: Duration,
}

#[derive(Debug, Clone)]
pub struct LlmAssets {
    pub server_exe: Option<PathBuf>,
    pub model_path: Option<PathBuf>,
    pub model_label: String,
    pub expected_dir: PathBuf,
}

impl LlmAssets {
    pub fn is_complete(&self) -> bool {
        self.server_exe.is_some() && self.model_path.is_some()
    }
}

struct RunningLlmProcess {
    child: Child,
    port: u16,
    model_path: PathBuf,
    recent_stderr: Arc<Mutex<Vec<String>>>,
}

#[derive(Default)]
struct LlmTelemetryMeta {
    last_latency_ms: Option<u64>,
    last_error: Option<String>,
}

#[derive(Serialize)]
struct OpenAiChatMessage<'a> {
    role: &'a str,
    content: String,
}

#[derive(Serialize)]
struct OpenAiChatRequest<'a> {
    messages: Vec<OpenAiChatMessage<'a>>,
    temperature: f32,
    max_tokens: u16,
    stream: bool,
}

#[derive(Deserialize)]
struct OpenAiChoiceMessage {
    #[serde(default)]
    content: String,
}

#[derive(Deserialize)]
struct OpenAiChoice {
    message: OpenAiChoiceMessage,
}

#[derive(Deserialize)]
struct OpenAiChatResponse {
    #[serde(default)]
    choices: Vec<OpenAiChoice>,
}

pub struct LocalLlmDaemon {
    process: Mutex<Option<RunningLlmProcess>>,
    meta: Mutex<LlmTelemetryMeta>,
    job_guard: Option<KillOnCloseJob>,
}

impl Default for LocalLlmDaemon {
    fn default() -> Self {
        Self::new()
    }
}

pub fn discover_llm_assets(server_override: &str, model_override: &str) -> LlmAssets {
    let app_llm_dir = default_app_data_dir().join("models").join("llm");
    let _ = fs::create_dir_all(&app_llm_dir);

    let mut search_dirs = vec![
        app_llm_dir.clone(),
        default_app_data_dir().join("models"),
    ];
    if let Ok(exe) = std::env::current_exe() {
        if let Some(exe_dir) = exe.parent() {
            search_dirs.push(exe_dir.join("resources").join("llm"));
            search_dirs.push(exe_dir.join("llm"));
            search_dirs.push(exe_dir.to_path_buf());
        }
    }

    let server_exe = if !server_override.trim().is_empty() {
        let p = PathBuf::from(server_override.trim());
        p.is_file().then_some(p)
    } else {
        search_dirs.iter().find_map(|d| {
            let cand = d.join("llama-server.exe");
            cand.is_file().then_some(cand)
        })
    };

    let model_path = if !model_override.trim().is_empty() {
        let p = PathBuf::from(model_override.trim());
        p.is_file().then_some(p)
    } else {
        find_preferred_gguf(&search_dirs)
    };

    let model_label = model_path
        .as_ref()
        .and_then(|p| p.file_name())
        .map(|f| f.to_string_lossy().into_owned())
        .unwrap_or_else(|| "Qwen2.5-1.5B-Instruct Q4_K_M (no instalado)".to_string());

    LlmAssets {
        server_exe,
        model_path,
        model_label,
        expected_dir: app_llm_dir,
    }
}

fn find_preferred_gguf(dirs: &[PathBuf]) -> Option<PathBuf> {
    let preferred_names = [
        "qwen2.5-1.5b-instruct-q4_k_m.gguf",
        "qwen2.5-1.5b-instruct-q4_0.gguf",
        "qwen2.5-1.5b-instruct-q5_k_m.gguf",
    ];
    for dir in dirs {
        for pref in preferred_names {
            let cand = dir.join(pref);
            if cand.is_file() {
                return Some(cand);
            }
        }
    }
    for dir in dirs {
        let Ok(entries) = fs::read_dir(dir) else {
            continue;
        };
        let mut ggufs: Vec<PathBuf> = entries
            .flatten()
            .map(|e| e.path())
            .filter(|p| {
                p.is_file()
                    && p.extension()
                        .is_some_and(|ext| ext.eq_ignore_ascii_case("gguf"))
                    && !p
                        .file_name()
                        .unwrap_or_default()
                        .to_string_lossy()
                        .to_lowercase()
                        .contains("whisper")
            })
            .collect();
        ggufs.sort();
        if let Some(first_qwen) = ggufs
            .iter()
            .find(|p| p.to_string_lossy().to_lowercase().contains("qwen"))
        {
            return Some(first_qwen.clone());
        }
        if let Some(any_gguf) = ggufs.into_iter().next() {
            return Some(any_gguf);
        }
    }
    None
}

fn optimal_llm_threads() -> usize {
    std::thread::available_parallelism()
        .map(|n| (n.get() / 2).clamp(2, 6))
        .unwrap_or(4)
}

fn pick_ephemeral_port() -> Result<u16, DomainError> {
    let listener = TcpListener::bind("127.0.0.1:0")
        .map_err(|e| DomainError::VoiceProcessing(format!("Puerto local ocupado: {e}")))?;
    let port = listener
        .local_addr()
        .map_err(|e| DomainError::VoiceProcessing(format!("Error puerto local: {e}")))?
        .port();
    drop(listener);
    Ok(port)
}

pub fn sanitize_spoken_llm_reply(raw: &str) -> String {
    let cleaned: String = raw
        .chars()
        .filter(|&c| c != '*' && c != '#' && c != '`' && c != '_')
        .collect();
    cleaned
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .trim()
        .to_string()
}

impl LocalLlmDaemon {
    pub fn new() -> Self {
        Self {
            process: Mutex::new(None),
            meta: Mutex::new(LlmTelemetryMeta::default()),
            job_guard: KillOnCloseJob::new(),
        }
    }

    pub fn is_warm(&self) -> bool {
        let Ok(mut guard) = self.process.lock() else {
            return false;
        };
        if let Some(ref mut proc) = *guard {
            if matches!(proc.child.try_wait(), Ok(None)) {
                return true;
            }
        }
        *guard = None;
        false
    }

    pub fn shutdown(&self) {
        if let Ok(mut guard) = self.process.lock() {
            if let Some(mut running) = guard.take() {
                let _ = running.child.kill();
                let _ = running.child.wait();
            }
        }
    }

    pub fn status(
        &self,
        enabled: bool,
        server_override: &str,
        model_override: &str,
    ) -> LocalLlmStatus {
        let assets = discover_llm_assets(server_override, model_override);
        let (last_latency_ms, last_error) = self
            .meta
            .lock()
            .map(|m| (m.last_latency_ms, m.last_error.clone()))
            .unwrap_or((None, None));

        LocalLlmStatus {
            enabled,
            server_warm: self.is_warm(),
            assets_ready: assets.is_complete(),
            server_exe_path: assets
                .server_exe
                .as_ref()
                .map(|p| p.to_string_lossy().into_owned()),
            model_path: assets
                .model_path
                .as_ref()
                .map(|p| p.to_string_lossy().into_owned()),
            model_label: assets.model_label,
            expected_models_dir: assets.expected_dir.to_string_lossy().into_owned(),
            last_latency_ms,
            last_error,
        }
    }

    pub fn sync_enabled_state(
        self: &Arc<Self>,
        enabled: bool,
        server_override: &str,
        model_override: &str,
        diag: &Arc<DiagnosticHub>,
    ) {
        if !enabled {
            let was_warm = self.is_warm();
            self.shutdown();
            if let Ok(mut m) = self.meta.lock() {
                m.last_error = None;
            }
            if was_warm {
                diag.info(
                    "AI_LLM",
                    "Modo IA Local desactivado: llama-server detenido y RAM liberada",
                    None,
                );
            }
            return;
        }

        let assets = discover_llm_assets(server_override, model_override);
        if !assets.is_complete() {
            let msg = format!(
                "Faltan archivos de IA Local en {}. Pulsa «Instalar IA (~1.1 GB)» en Configuración para descargarlos en 1 clic.",
                assets.expected_dir.display()
            );
            if let Ok(mut m) = self.meta.lock() {
                m.last_error = Some(msg.clone());
            }
            diag.warn("AI_LLM", msg, None);
            return;
        }

        if let Ok(mut m) = self.meta.lock() {
            m.last_error = None;
        }

        let daemon = Arc::clone(self);
        let diag_clone = Arc::clone(diag);
        thread::Builder::new()
            .name("fda-llm-prewarm".into())
            .spawn(move || {
                if let Err(err) = daemon.ensure_started(&assets, &diag_clone) {
                    if let Ok(mut m) = daemon.meta.lock() {
                        m.last_error = Some(err.to_string());
                    }
                }
            })
            .ok();
    }

    fn ensure_started(
        &self,
        assets: &LlmAssets,
        diag: &DiagnosticHub,
    ) -> Result<u16, DomainError> {
        let Some(ref server_exe) = assets.server_exe else {
            return Err(DomainError::Configuration(
                "llama-server.exe no encontrado.".to_string(),
            ));
        };
        let Some(ref model_path) = assets.model_path else {
            return Err(DomainError::Configuration(
                "Modelo GGUF (Qwen2.5-1.5B-Instruct) no encontrado.".to_string(),
            ));
        };

        let mut guard = self
            .process
            .lock()
            .map_err(|_| DomainError::VoiceProcessing("Estado LLM ocupado.".to_string()))?;

        if let Some(ref mut existing) = *guard {
            if matches!(existing.child.try_wait(), Ok(None)) && existing.model_path == *model_path {
                return Ok(existing.port);
            }
            let _ = existing.child.kill();
            let _ = existing.child.wait();
            *guard = None;
        }

        let port = pick_ephemeral_port()?;
        let threads = optimal_llm_threads();

        let mut cmd = Command::new(server_exe);
        if let Some(bin_dir) = server_exe.parent() {
            cmd.current_dir(bin_dir);
        }
        cmd.arg("-m")
            .arg(model_path)
            .arg("--host")
            .arg("127.0.0.1")
            .arg("--port")
            .arg(port.to_string())
            .arg("-c")
            .arg("2048")
            .arg("-t")
            .arg(threads.to_string())
            .arg("-np")
            .arg("1")
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .creation_flags(CREATE_NO_WINDOW);

        let mut child = cmd.spawn().map_err(|e| {
            diag.error(
                "AI_LLM",
                "Fallo ejecutando llama-server.exe",
                Some(e.to_string()),
            );
            DomainError::VoiceProcessing(format!("No se pudo iniciar llama-server.exe: {e}"))
        })?;

        if let Some(ref job) = self.job_guard {
            let _ = job.attach(&child);
        }

        let stderr_lines = Arc::new(Mutex::new(Vec::with_capacity(16)));
        if let Some(stderr) = child.stderr.take() {
            let buf_ref = Arc::clone(&stderr_lines);
            thread::Builder::new()
                .name("fda-llm-stderr".into())
                .spawn(move || {
                    let reader = BufReader::new(stderr);
                    for line in reader.lines().map_while(Result::ok) {
                        if let Ok(mut logs) = buf_ref.lock() {
                            if logs.len() >= 20 {
                                logs.remove(0);
                            }
                            logs.push(line);
                        }
                    }
                })
                .ok();
        }

        let addr: SocketAddr = format!("127.0.0.1:{port}").parse().unwrap();
        let start = Instant::now();
        let mut ready = false;
        while start.elapsed() < STARTUP_TIMEOUT {
            if let Ok(Some(status)) = child.try_wait() {
                let tail = stderr_lines
                    .lock()
                    .map(|v| v.join(" | "))
                    .unwrap_or_default();
                diag.error(
                    "AI_LLM",
                    format!("llama-server terminó al arrancar ({status})"),
                    Some(tail.clone()),
                );
                return Err(DomainError::VoiceProcessing(format!(
                    "llama-server falló al cargar el modelo: {tail}"
                )));
            }
            if probe_health_ready(addr) {
                ready = true;
                break;
            }
            thread::sleep(Duration::from_millis(80));
        }

        if !ready {
            let _ = child.kill();
            let _ = child.wait();
            return Err(DomainError::VoiceProcessing(
                "Tiempo agotado esperando a que llama-server cargue el modelo GGUF.".to_string(),
            ));
        }

        if let Ok(mut m) = self.meta.lock() {
            m.last_error = None;
        }
        diag.info(
            "AI_LLM",
            format!(
                "llama-server warm en RAM (127.0.0.1:{port}, modelo={}, startup={} ms)",
                assets.model_label,
                start.elapsed().as_millis()
            ),
            None,
        );

        *guard = Some(RunningLlmProcess {
            child,
            port,
            model_path: model_path.clone(),
            recent_stderr: stderr_lines,
        });
        Ok(port)
    }

    pub fn ask_grounded(
        &self,
        assets: &LlmAssets,
        query: &GroundedLlmQuery<'_>,
        diag: &DiagnosticHub,
    ) -> Result<(String, u64), DomainError> {
        let port = self.ensure_started(assets, diag)?;
        let started = Instant::now();

        match post_chat_completion_to_port(port, query) {
            Ok(reply) => {
                let latency_ms = started.elapsed().as_millis() as u64;
                if let Ok(mut m) = self.meta.lock() {
                    m.last_latency_ms = Some(latency_ms);
                    m.last_error = None;
                }
                Ok((reply, latency_ms))
            }
            Err(err) => {
                let tail = self
                    .process
                    .lock()
                    .ok()
                    .and_then(|g| {
                        g.as_ref()
                            .and_then(|p| p.recent_stderr.lock().ok().map(|v| v.join(" | ")))
                    })
                    .unwrap_or_default();
                if let Ok(mut m) = self.meta.lock() {
                    m.last_error = Some(err.to_string());
                }
                diag.warn(
                    "AI_LLM",
                    format!("Consulta LLM local falló o excedió timeout: {err}"),
                    (!tail.is_empty()).then_some(tail),
                );
                Err(err)
            }
        }
    }
}

impl Drop for LocalLlmDaemon {
    fn drop(&mut self) {
        self.shutdown();
    }
}

fn probe_health_ready(addr: SocketAddr) -> bool {
    let Ok(mut stream) = TcpStream::connect_timeout(&addr, Duration::from_millis(120)) else {
        return false;
    };
    let _ = stream.set_read_timeout(Some(Duration::from_millis(180)));
    let _ = stream.set_write_timeout(Some(Duration::from_millis(180)));
    if stream
        .write_all(b"GET /health HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: close\r\n\r\n")
        .is_err()
    {
        return false;
    }
    let mut buf = [0u8; 256];
    let Ok(n) = stream.read(&mut buf) else {
        return false;
    };
    let head = String::from_utf8_lossy(&buf[..n]);
    // llama-server returns 200 OK once model weights finish loading (503 while loading)
    head.starts_with("HTTP/1.1 200") || head.starts_with("HTTP/1.0 200")
}

pub(crate) fn post_chat_completion_to_port(
    port: u16,
    query: &GroundedLlmQuery<'_>,
) -> Result<String, DomainError> {
    let mut messages = Vec::with_capacity(query.recent_turns.len() + 2);
    messages.push(OpenAiChatMessage {
        role: "system",
        content: format!(
            "{}\n\nTELEMETRIA_VERIFICADA:\n{}",
            query.system_prompt, query.facts_json
        ),
    });
    for turn in query.recent_turns.iter().rev().take(4).rev() {
        let role = if turn.role == "engineer" {
            "assistant"
        } else {
            "user"
        };
        messages.push(OpenAiChatMessage {
            role,
            content: turn.text.clone(),
        });
    }
    messages.push(OpenAiChatMessage {
        role: "user",
        content: query.driver_question.to_string(),
    });

    let req_body = serde_json::to_vec(&OpenAiChatRequest {
        messages,
        temperature: 0.25,
        max_tokens: query.max_tokens.clamp(32, 220),
        stream: false,
    })
    .map_err(|e| DomainError::VoiceProcessing(format!("Error serializando prompt LLM: {e}")))?;

    let addr: SocketAddr = format!("127.0.0.1:{port}").parse().unwrap();
    let mut stream = TcpStream::connect_timeout(&addr, Duration::from_millis(450))
        .map_err(|e| DomainError::VoiceProcessing(format!("No conectó con llama-server: {e}")))?;
    let _ = stream.set_read_timeout(Some(query.timeout));
    let _ = stream.set_write_timeout(Some(query.timeout));

    let header = format!(
        "POST /v1/chat/completions HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        req_body.len()
    );
    let mut full_req = Vec::with_capacity(header.len() + req_body.len());
    full_req.extend_from_slice(header.as_bytes());
    full_req.extend_from_slice(&req_body);

    stream
        .write_all(&full_req)
        .and_then(|_| stream.flush())
        .map_err(|e| DomainError::VoiceProcessing(format!("Error enviando a llama-server: {e}")))?;

    let mut raw_resp = Vec::with_capacity(2048);
    stream
        .read_to_end(&mut raw_resp)
        .map_err(|e| DomainError::VoiceProcessing(format!("Timeout leyendo llama-server: {e}")))?;

    let resp_str = String::from_utf8_lossy(&raw_resp);
    let (_, body_part) = resp_str
        .split_once("\r\n\r\n")
        .ok_or_else(|| DomainError::VoiceProcessing("Respuesta HTTP incompleta de llama-server.".into()))?;

    let json_slice = extract_json_object(body_part);
    let parsed: OpenAiChatResponse = serde_json::from_str(json_slice).map_err(|e| {
        DomainError::VoiceProcessing(format!("JSON inválido de llama-server: {e}"))
    })?;

    let text = parsed
        .choices
        .into_iter()
        .next()
        .map(|c| sanitize_spoken_llm_reply(&c.message.content))
        .unwrap_or_default();

    if text.is_empty() {
        return Err(DomainError::VoiceProcessing(
            "llama-server devolvió una respuesta vacía.".into(),
        ));
    }
    Ok(text)
}

fn extract_json_object(raw_body: &str) -> &str {
    let start = raw_body.find('{').unwrap_or(0);
    let end = raw_body
        .rfind('}')
        .map(|idx| idx + 1)
        .unwrap_or(raw_body.len());
    if start < end {
        &raw_body[start..end]
    } else {
        raw_body.trim()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn posts_chat_completion_to_local_mock_server_and_sanitizes_markdown() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();

        let handle = thread::spawn(move || {
            let (mut sock, _) = listener.accept().unwrap();
            let mut acc = Vec::new();
            let mut buf = [0u8; 2048];
            loop {
                let n = sock.read(&mut buf).unwrap();
                if n == 0 {
                    break;
                }
                acc.extend_from_slice(&buf[..n]);
                let s = String::from_utf8_lossy(&acc);
                if s.contains("\r\n\r\n") && s.contains("TELEMETRIA_VERIFICADA") {
                    break;
                }
            }
            let req = String::from_utf8_lossy(&acc);
            assert!(req.contains("POST /v1/chat/completions"));
            assert!(req.contains("TELEMETRIA_VERIFICADA"));

            let payload = r#"{"choices":[{"message":{"content":"**Copiado**, mantén ritmo actual: tienes `8.5` vueltas seguras."}}]}"#;
            let resp = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                payload.len(),
                payload
            );
            sock.write_all(resp.as_bytes()).unwrap();
        });

        let reply = post_chat_completion_to_port(
            port,
            &GroundedLlmQuery {
                system_prompt: "Eres ingeniero FDA",
                facts_json: r#"{"fuel_liters":28.4}"#,
                recent_turns: &[],
                driver_question: "¿Aguanto 5 vueltas más?",
                max_tokens: 80,
                timeout: Duration::from_secs(2),
            },
        )
        .unwrap();

        handle.join().unwrap();
        assert_eq!(
            reply,
            "Copiado, mantén ritmo actual: tienes 8.5 vueltas seguras."
        );
    }
}
