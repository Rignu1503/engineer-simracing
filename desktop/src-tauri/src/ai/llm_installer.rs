//! One-click background installer for optional Local AI assets:
//! - Latest `llama-server.exe` Windows x64 CPU bundle from `ggml-org/llama.cpp` Releases
//! - `qwen2.5-1.5b-instruct-q4_k_m.gguf` from `Qwen/Qwen2.5-1.5B-Instruct-GGUF` on Hugging Face
//!
//! Uses Windows built-in `curl.exe` and `tar.exe` (zero extra Rust dependencies or console flash).

use std::fs;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

use serde::{Deserialize, Serialize};

use crate::config::store::default_app_data_dir;
use crate::core::diagnostics::DiagnosticHub;
use crate::voice::stt_backends::CREATE_NO_WINDOW;

const LLAMA_RELEASES_API_URL: &str =
    "https://api.github.com/repos/ggml-org/llama.cpp/releases?per_page=10";
const QWEN_MODEL_FILENAME: &str = "qwen2.5-1.5b-instruct-q4_k_m.gguf";
const QWEN_MODEL_URL: &str =
    "https://huggingface.co/Qwen/Qwen2.5-1.5B-Instruct-GGUF/resolve/main/qwen2.5-1.5b-instruct-q4_k_m.gguf";

const ESTIMATED_SERVER_ZIP_BYTES: u64 = 34 * 1024 * 1024;
const ESTIMATED_MODEL_BYTES: u64 = 1_117_320_736; // ~1.04 GiB Q4_K_M
const MIN_VALID_MODEL_BYTES: u64 = 500 * 1024 * 1024;
const MIN_VALID_ZIP_BYTES: u64 = 2 * 1024 * 1024;
const POLL_INTERVAL: Duration = Duration::from_millis(250);

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LlmInstallProgress {
    pub state: String,
    pub progress_pct: u8,
    pub downloaded_mb: f32,
    pub total_mb: f32,
    pub stage_label: String,
    pub error: Option<String>,
}

impl Default for LlmInstallProgress {
    fn default() -> Self {
        Self {
            state: "IDLE".to_string(),
            progress_pct: 0,
            downloaded_mb: 0.0,
            total_mb: 0.0,
            stage_label: String::new(),
            error: None,
        }
    }
}

#[derive(Deserialize)]
struct GithubAsset {
    name: String,
    browser_download_url: String,
    #[serde(default)]
    size: u64,
}

#[derive(Deserialize)]
struct GithubRelease {
    #[serde(default)]
    assets: Vec<GithubAsset>,
}

pub struct LocalLlmInstaller {
    progress: Arc<Mutex<LlmInstallProgress>>,
    is_running: Arc<AtomicBool>,
    cancel_flag: Arc<AtomicBool>,
}

impl Default for LocalLlmInstaller {
    fn default() -> Self {
        Self::new()
    }
}

impl LocalLlmInstaller {
    pub fn new() -> Self {
        Self {
            progress: Arc::new(Mutex::new(LlmInstallProgress::default())),
            is_running: Arc::new(AtomicBool::new(false)),
            cancel_flag: Arc::new(AtomicBool::new(false)),
        }
    }

    pub fn progress(&self) -> LlmInstallProgress {
        self.progress
            .lock()
            .map(|p| p.clone())
            .unwrap_or_default()
    }

    pub fn cancel(&self) {
        self.cancel_flag.store(true, Ordering::SeqCst);
    }

    pub fn start_install<F>(
        &self,
        diag: Arc<DiagnosticHub>,
        on_completed: F,
    ) -> LlmInstallProgress
    where
        F: FnOnce() + Send + 'static,
    {
        if self.is_running.swap(true, Ordering::SeqCst) {
            return self.progress();
        }

        self.cancel_flag.store(false, Ordering::SeqCst);
        let initial = LlmInstallProgress {
            state: "RESOLVING".to_string(),
            progress_pct: 2,
            downloaded_mb: 0.0,
            total_mb: bytes_to_mb(ESTIMATED_SERVER_ZIP_BYTES + ESTIMATED_MODEL_BYTES),
            stage_label: "Buscando última versión de llama-server.exe…".to_string(),
            error: None,
        };
        set_progress(&self.progress, initial.clone());

        let progress = Arc::clone(&self.progress);
        let is_running = Arc::clone(&self.is_running);
        let cancel_flag = Arc::clone(&self.cancel_flag);

        let _ = thread::Builder::new()
            .name("fda-llm-installer".into())
            .spawn(move || {
                let target_dir = default_app_data_dir().join("models").join("llm");
                let result = run_install_pipeline(&target_dir, &progress, &cancel_flag, &diag);

                match result {
                    Ok(()) => {
                        set_progress(
                            &progress,
                            LlmInstallProgress {
                                state: "COMPLETED".to_string(),
                                progress_pct: 100,
                                downloaded_mb: bytes_to_mb(
                                    ESTIMATED_SERVER_ZIP_BYTES + ESTIMATED_MODEL_BYTES,
                                ),
                                total_mb: bytes_to_mb(
                                    ESTIMATED_SERVER_ZIP_BYTES + ESTIMATED_MODEL_BYTES,
                                ),
                                stage_label: "IA Local instalada y lista.".to_string(),
                                error: None,
                            },
                        );
                        diag.info(
                            "LOCAL_LLM",
                            "Paquete IA Local instalado correctamente (1 clic).",
                            Some(target_dir.to_string_lossy().into_owned()),
                        );
                        is_running.store(false, Ordering::SeqCst);
                        on_completed();
                    }
                    Err(InstallError::Cancelled) => {
                        set_progress(
                            &progress,
                            LlmInstallProgress {
                                state: "CANCELLED".to_string(),
                                progress_pct: 0,
                                downloaded_mb: 0.0,
                                total_mb: 0.0,
                                stage_label: "Instalación cancelada por el piloto.".to_string(),
                                error: None,
                            },
                        );
                        is_running.store(false, Ordering::SeqCst);
                    }
                    Err(InstallError::Failed(msg)) => {
                        diag.warn("LOCAL_LLM", "Falló la instalación 1-clic de IA Local", Some(msg.clone()));
                        set_progress(
                            &progress,
                            LlmInstallProgress {
                                state: "ERROR".to_string(),
                                progress_pct: 0,
                                downloaded_mb: 0.0,
                                total_mb: 0.0,
                                stage_label: "Error al descargar la IA Local.".to_string(),
                                error: Some(msg),
                            },
                        );
                        is_running.store(false, Ordering::SeqCst);
                    }
                }
            });

        initial
    }
}

enum InstallError {
    Cancelled,
    Failed(String),
}

fn bytes_to_mb(bytes: u64) -> f32 {
    ((bytes as f64 / (1024.0 * 1024.0)) * 10.0).round() as f32 / 10.0
}

fn set_progress(slot: &Arc<Mutex<LlmInstallProgress>>, next: LlmInstallProgress) {
    if let Ok(mut guard) = slot.lock() {
        *guard = next;
    }
}

fn run_install_pipeline(
    target_dir: &Path,
    progress: &Arc<Mutex<LlmInstallProgress>>,
    cancel_flag: &AtomicBool,
    diag: &DiagnosticHub,
) -> Result<(), InstallError> {
    fs::create_dir_all(target_dir).map_err(|e| {
        InstallError::Failed(format!("No se pudo crear la carpeta de modelos: {e}"))
    })?;

    let server_exe_path = target_dir.join("llama-server.exe");
    let model_final_path = target_dir.join(QWEN_MODEL_FILENAME);
    let need_server = !server_exe_path.is_file();
    let need_model = !model_final_path.is_file()
        || fs::metadata(&model_final_path)
            .map(|m| m.len() < MIN_VALID_MODEL_BYTES)
            .unwrap_or(true);

    if need_server {
        diag.info(
            "LOCAL_LLM",
            "Descargando llama-server.exe (Windows x64 CPU)…",
            None,
        );
        let (zip_url, zip_size) = resolve_latest_llama_win64_zip()?;
        if cancel_flag.load(Ordering::SeqCst) {
            return Err(InstallError::Cancelled);
        }

        let expected_zip_bytes = if zip_size > MIN_VALID_ZIP_BYTES {
            zip_size
        } else {
            ESTIMATED_SERVER_ZIP_BYTES
        };
        let zip_part = target_dir.join("llama-server-win64.zip.part");
        let extract_dir = target_dir.join("_extract_llama_tmp");
        let _ = fs::remove_file(&zip_part);
        let _ = fs::remove_dir_all(&extract_dir);

        download_with_progress(
            &DownloadSpec {
                url: &zip_url,
                part_path: &zip_part,
                expected_bytes: expected_zip_bytes,
                min_valid_bytes: MIN_VALID_ZIP_BYTES,
                state_name: "DOWNLOADING_SERVER",
                stage_label: "Descargando motor llama-server.exe…",
            },
            progress,
            cancel_flag,
        )?;

        set_progress(
            progress,
            LlmInstallProgress {
                state: "EXTRACTING_SERVER".to_string(),
                progress_pct: 12,
                downloaded_mb: bytes_to_mb(expected_zip_bytes),
                total_mb: bytes_to_mb(expected_zip_bytes),
                stage_label: "Extrayendo llama-server.exe y librerías…".to_string(),
                error: None,
            },
        );

        fs::create_dir_all(&extract_dir).map_err(|e| {
            let _ = fs::remove_file(&zip_part);
            InstallError::Failed(format!("Error preparando extracción: {e}"))
        })?;

        let tar_status = Command::new("tar.exe")
            .args(["-xf"])
            .arg(&zip_part)
            .arg("-C")
            .arg(&extract_dir)
            .creation_flags(CREATE_NO_WINDOW)
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .map_err(|e| {
                let _ = fs::remove_file(&zip_part);
                let _ = fs::remove_dir_all(&extract_dir);
                InstallError::Failed(format!("No se pudo ejecutar tar.exe: {e}"))
            })?;

        let _ = fs::remove_file(&zip_part);
        if !tar_status.success() {
            let _ = fs::remove_dir_all(&extract_dir);
            return Err(InstallError::Failed(
                "No se pudo descomprimir el paquete de llama-server.exe.".to_string(),
            ));
        }

        let mut copied_server = false;
        copy_llama_binaries_recursive(&extract_dir, target_dir, &mut copied_server);
        let _ = fs::remove_dir_all(&extract_dir);

        if !copied_server || !server_exe_path.is_file() {
            return Err(InstallError::Failed(
                "El paquete descargado no contenía llama-server.exe.".to_string(),
            ));
        }
    }

    if cancel_flag.load(Ordering::SeqCst) {
        return Err(InstallError::Cancelled);
    }

    if need_model {
        diag.info(
            "LOCAL_LLM",
            "Descargando modelo Qwen2.5-1.5B-Instruct Q4_K_M…",
            None,
        );
        let model_part = target_dir.join(format!("{QWEN_MODEL_FILENAME}.part"));
        let _ = fs::remove_file(&model_part);

        let remote_size = probe_content_length(QWEN_MODEL_URL).unwrap_or(ESTIMATED_MODEL_BYTES);
        download_with_progress(
            &DownloadSpec {
                url: QWEN_MODEL_URL,
                part_path: &model_part,
                expected_bytes: remote_size,
                min_valid_bytes: MIN_VALID_MODEL_BYTES,
                state_name: "DOWNLOADING_MODEL",
                stage_label: "Descargando modelo Qwen2.5-1.5B (Q4_K_M)…",
            },
            progress,
            cancel_flag,
        )?;

        if model_final_path.is_file() {
            let _ = fs::remove_file(&model_final_path);
        }
        fs::rename(&model_part, &model_final_path).map_err(|e| {
            let _ = fs::remove_file(&model_part);
            InstallError::Failed(format!("Error guardando el modelo GGUF: {e}"))
        })?;
    }

    Ok(())
}

pub fn pick_llama_win64_zip_asset(releases_json: &str) -> Option<(String, u64)> {
    // Supports either a GitHub releases array (`releases?per_page=10`) or a single release object
    let releases: Vec<GithubRelease> = serde_json::from_str::<Vec<GithubRelease>>(releases_json)
        .or_else(|_| serde_json::from_str::<GithubRelease>(releases_json).map(|r| vec![r]))
        .ok()?;

    for release in releases {
        if let Some(asset) = release.assets.into_iter().find(|a| {
            let lower = a.name.to_ascii_lowercase();
            lower.starts_with("llama-")
                && lower.ends_with(".zip")
                && lower.contains("bin-win-cpu-x64")
        }) {
            return Some((asset.browser_download_url, asset.size));
        }
    }
    None
}

fn resolve_latest_llama_win64_zip() -> Result<(String, u64), InstallError> {
    let output = Command::new("curl.exe")
        .args([
            "-fsSL",
            "--connect-timeout",
            "15",
            "-H",
            "User-Agent: FDA-Race-Engineer",
            LLAMA_RELEASES_API_URL,
        ])
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .map_err(|e| InstallError::Failed(format!("No se pudo ejecutar curl.exe: {e}")))?;

    if !output.status.success() {
        return Err(InstallError::Failed(
            "No se pudo consultar GitHub Releases de llama.cpp (revisa tu conexión).".to_string(),
        ));
    }

    let body = String::from_utf8_lossy(&output.stdout);
    pick_llama_win64_zip_asset(&body).ok_or_else(|| {
        InstallError::Failed(
            "No se encontró el paquete Windows x64 CPU en las últimas releases de llama.cpp."
                .to_string(),
        )
    })
}

fn probe_content_length(url: &str) -> Option<u64> {
    let output = Command::new("curl.exe")
        .args(["-fsIL", "--connect-timeout", "10", url])
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    let headers = String::from_utf8_lossy(&output.stdout);
    let mut last_len: Option<u64> = None;
    for line in headers.lines() {
        if let Some((name, val)) = line.split_once(':') {
            if name.trim().eq_ignore_ascii_case("content-length") {
                if let Ok(parsed) = val.trim().parse::<u64>() {
                    if parsed > 0 {
                        last_len = Some(parsed);
                    }
                }
            }
        }
    }
    last_len
}

struct DownloadSpec<'a> {
    url: &'a str,
    part_path: &'a Path,
    expected_bytes: u64,
    min_valid_bytes: u64,
    state_name: &'a str,
    stage_label: &'a str,
}

fn download_with_progress(
    spec: &DownloadSpec<'_>,
    progress: &Arc<Mutex<LlmInstallProgress>>,
    cancel_flag: &AtomicBool,
) -> Result<(), InstallError> {
    let mut child: Child = Command::new("curl.exe")
        .args(["-fSL", "--retry", "2", "--connect-timeout", "15", "-o"])
        .arg(spec.part_path)
        .arg(spec.url)
        .creation_flags(CREATE_NO_WINDOW)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| InstallError::Failed(format!("Error iniciando descarga: {e}")))?;

    loop {
        if cancel_flag.load(Ordering::SeqCst) {
            let _ = child.kill();
            let _ = child.wait();
            let _ = fs::remove_file(spec.part_path);
            return Err(InstallError::Cancelled);
        }

        let current_bytes = fs::metadata(spec.part_path).map(|m| m.len()).unwrap_or(0);
        let raw_pct = if spec.expected_bytes > 0 {
            ((current_bytes as f64 / spec.expected_bytes as f64) * 100.0).round() as u8
        } else {
            0
        };
        let clamped_pct = match spec.state_name {
            "DOWNLOADING_SERVER" => (raw_pct as f32 * 0.12).round() as u8,
            _ => 12 + (raw_pct as f32 * 0.87).round() as u8,
        }
        .min(99);

        set_progress(
            progress,
            LlmInstallProgress {
                state: spec.state_name.to_string(),
                progress_pct: clamped_pct,
                downloaded_mb: bytes_to_mb(current_bytes),
                total_mb: bytes_to_mb(spec.expected_bytes),
                stage_label: spec.stage_label.to_string(),
                error: None,
            },
        );

        match child.try_wait() {
            Ok(Some(status)) => {
                if !status.success() {
                    let _ = fs::remove_file(spec.part_path);
                    return Err(InstallError::Failed(format!(
                        "La descarga falló (código {}). Revisa tu conexión a internet.",
                        status.code().unwrap_or(-1)
                    )));
                }
                break;
            }
            Ok(None) => thread::sleep(POLL_INTERVAL),
            Err(e) => {
                let _ = child.kill();
                let _ = fs::remove_file(spec.part_path);
                return Err(InstallError::Failed(format!("Error monitoreando descarga: {e}")));
            }
        }
    }

    let final_len = fs::metadata(spec.part_path).map(|m| m.len()).unwrap_or(0);
    if final_len < spec.min_valid_bytes {
        let _ = fs::remove_file(spec.part_path);
        return Err(InstallError::Failed(
            "El archivo descargado está incompleto o corrupto. Intenta de nuevo.".to_string(),
        ));
    }
    Ok(())
}

fn copy_llama_binaries_recursive(src: &Path, dst: &Path, copied_server: &mut bool) {
    let Ok(entries) = fs::read_dir(src) else {
        return;
    };
    for entry in entries.flatten() {
        let path: PathBuf = entry.path();
        if path.is_dir() {
            copy_llama_binaries_recursive(&path, dst, copied_server);
            continue;
        }
        let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        let lower = name.to_ascii_lowercase();
        let is_needed = lower == "llama-server.exe" || lower.ends_with(".dll");
        if !is_needed {
            continue;
        }
        let target_file = dst.join(name);
        if fs::copy(&path, &target_file).is_ok() && lower == "llama-server.exe" {
            *copied_server = true;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn picks_windows_cpu_x64_zip_asset_from_github_release_json() {
        let sample = r#"[
            { "assets": [] },
            {
                "assets": [
                    {
                        "name": "cudart-llama-bin-win-cuda-12.4-x64.zip",
                        "browser_download_url": "https://example.com/cuda.zip",
                        "size": 100
                    },
                    {
                        "name": "llama-b13844-bin-win-cpu-x64.zip",
                        "browser_download_url": "https://example.com/win-cpu-x64.zip",
                        "size": 34500000
                    }
                ]
            }
        ]"#;
        let picked = pick_llama_win64_zip_asset(sample).expect("must pick win cpu x64 zip");
        assert_eq!(picked.0, "https://example.com/win-cpu-x64.zip");
        assert_eq!(picked.1, 34_500_000);
    }
}
