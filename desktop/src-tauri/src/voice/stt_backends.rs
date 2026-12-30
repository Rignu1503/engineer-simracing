//! Whisper asset locator (`auto -> small-q5_1 -> base`), hallucination shield,
//! `whisper-cli.exe` beam-search fallback, and Windows SAPI Spanish grammar fallback.

use std::fs;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::OnceLock;

use crate::config::store::default_app_data_dir;
use crate::core::diagnostics::DiagnosticHub;
use crate::core::errors::DomainError;

pub const CREATE_NO_WINDOW: u32 = 0x0800_0000;
const SAPI_SCRIPT: &str = include_str!("sapi_recognize.ps1");
const SAPI_SCRIPT_FILE: &str = "fda_sapi_recognize_v3.ps1";

/// Concise lexical glossary prompt (avoids narrative sentences that cause Whisper prompt bleed).
pub const WHISPER_GLOSSARY_PROMPT: &str =
    "combustible, gasolina, litros, vueltas, autonomía, boxes, pit stop, parada, neumáticos, \
     blandos, medios, duros, secos, lluvia, Soft, Medium, Hard, Dry, Wet, ritmo, velocidad, \
     posición, diferencia, primero, cuánto falta, final de la carrera, curva, frenada, confirmo, cancela";

#[derive(Debug, Clone)]
pub struct WhisperAssets {
    pub server_exe: Option<PathBuf>,
    pub cli_exe: Option<PathBuf>,
    pub model_path: PathBuf,
    pub model_label: String,
}

#[derive(Debug, Clone)]
pub enum SttBackendSelection {
    WhisperServer(WhisperAssets),
    WhisperCli(WhisperAssets),
    WindowsSapi,
    Unavailable,
}

impl SttBackendSelection {
    pub fn backend_id(&self) -> &'static str {
        match self {
            Self::WhisperServer(_) => "whisper-server",
            Self::WhisperCli(_) => "whisper.cpp",
            Self::WindowsSapi => "windows-sapi",
            Self::Unavailable => "unavailable",
        }
    }

    pub fn resolved_model_label(&self) -> String {
        match self {
            Self::WhisperServer(a) | Self::WhisperCli(a) => a.model_label.clone(),
            Self::WindowsSapi => "grammar-es".to_string(),
            Self::Unavailable => "none".to_string(),
        }
    }
}

pub fn locate_whisper_assets(requested_model: &str) -> Option<WhisperAssets> {
    let mut search_dirs = vec![default_app_data_dir().join("models").join("whisper")];
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            search_dirs.push(dir.join("models").join("whisper"));
        }
    }
    search_dirs.push(PathBuf::from("data").join("models").join("whisper"));

    let server_exe = search_dirs
        .iter()
        .map(|d| d.join("whisper-server.exe"))
        .find(|p| p.is_file());

    let cli_exe = search_dirs
        .iter()
        .flat_map(|d| [d.join("whisper-cli.exe"), d.join("main.exe")])
        .find(|p| p.is_file());

    if server_exe.is_none() && cli_exe.is_none() {
        return None;
    }

    let ordered_candidates: &[(&str, &str)] = match requested_model.trim().to_ascii_lowercase().as_str() {
        "small" => &[
            ("ggml-small-q5_1.bin", "small-q5_1"),
            ("ggml-small.bin", "small"),
            ("ggml-small-q8_0.bin", "small-q8_0"),
            ("ggml-base.bin", "base"),
            ("ggml-base-q5_1.bin", "base-q5_1"),
            ("ggml-tiny.bin", "tiny"),
        ],
        "base" => &[
            ("ggml-base.bin", "base"),
            ("ggml-base-q5_1.bin", "base-q5_1"),
            ("ggml-small-q5_1.bin", "small-q5_1"),
            ("ggml-tiny.bin", "tiny"),
        ],
        "tiny" => &[
            ("ggml-tiny.bin", "tiny"),
            ("ggml-tiny-q5_1.bin", "tiny-q5_1"),
            ("ggml-base.bin", "base"),
            ("ggml-small-q5_1.bin", "small-q5_1"),
        ],
        // "auto" (default): prefer Small Q5_1 when present for high-accuracy Spanish race radio
        _ => &[
            ("ggml-small-q5_1.bin", "small-q5_1"),
            ("ggml-small.bin", "small"),
            ("ggml-small-q8_0.bin", "small-q8_0"),
            ("ggml-base.bin", "base"),
            ("ggml-base-q5_1.bin", "base-q5_1"),
            ("ggml-tiny.bin", "tiny"),
        ],
    };

    for &(file_name, label) in ordered_candidates {
        if let Some(found) = search_dirs
            .iter()
            .map(|d| d.join(file_name))
            .find(|p| p.is_file())
        {
            return Some(WhisperAssets {
                server_exe,
                cli_exe,
                model_path: found,
                model_label: label.to_string(),
            });
        }
    }
    None
}

pub fn select_stt_backend(requested_model: &str) -> SttBackendSelection {
    if let Some(assets) = locate_whisper_assets(requested_model) {
        if assets.server_exe.is_some() {
            SttBackendSelection::WhisperServer(assets)
        } else {
            SttBackendSelection::WhisperCli(assets)
        }
    } else if has_sapi_spanish_recognizer() {
        SttBackendSelection::WindowsSapi
    } else {
        SttBackendSelection::Unavailable
    }
}

/// Filters common Whisper non-speech hallucinations, bracketed sound tags, and prompt echoes.
pub fn sanitize_whisper_transcript(raw: &str) -> Option<String> {
    let mut cleaned_parts = Vec::new();
    for line in raw.lines() {
        let mut s = line.trim();
        if s.is_empty() {
            continue;
        }
        if let Some(idx) = s.find(']') {
            if s.starts_with('[') && s.contains("-->") {
                s = s[idx + 1..].trim();
            }
        }
        if s.is_empty()
            || (s.starts_with('[') && s.ends_with(']'))
            || (s.starts_with('(') && s.ends_with(')'))
            || (s.starts_with('*') && s.ends_with('*'))
        {
            continue;
        }
        cleaned_parts.push(s);
    }

    let joined = cleaned_parts.join(" ").trim().to_string();
    if joined.is_empty() {
        return None;
    }

    let lower = joined.to_lowercase();
    const HALLUCINATION_PATTERNS: &[&str] = &[
        "subtítulos realizados",
        "subtitulos realizados",
        "subtítulos por",
        "amara.org",
        "gracias por ver",
        "suscríbete",
        "suscribete",
        "dale a like",
        "música de fondo",
        "blank_audio",
        "combustible, gasolina, litros, vueltas, autonomía",
    ];
    if HALLUCINATION_PATTERNS.iter().any(|pat| lower.contains(pat)) {
        return None;
    }

    // Reject punctuation-only or single stray letter hallucinations
    let alnum_count = joined.chars().filter(|c| c.is_alphanumeric()).count();
    if alnum_count < 2 {
        return None;
    }

    Some(joined)
}

pub fn optimal_whisper_threads() -> String {
    std::thread::available_parallelism()
        .map(|n| n.get().clamp(2, 6))
        .unwrap_or(4)
        .to_string()
}

pub fn run_whisper_cli_fallback(
    cli_exe: &Path,
    model_path: &Path,
    wav_path: &Path,
    diag: &DiagnosticHub,
) -> Result<String, DomainError> {
    let threads = optimal_whisper_threads();
    let mut cmd = Command::new(cli_exe);
    if let Some(bin_dir) = cli_exe.parent() {
        cmd.current_dir(bin_dir);
    }
    let output = cmd
        .args([
            "-m",
            model_path.to_str().unwrap_or(""),
            "-l",
            "es",
            "-t",
            &threads,
            "-bo",
            "5",
            "-bs",
            "5",
            "-tp",
            "0.0",
            "-sns",
            "-nth",
            "0.55",
            "-nt",
            "-np",
            "--prompt",
            WHISPER_GLOSSARY_PROMPT,
            "-f",
            wav_path.to_str().unwrap_or(""),
        ])
        .stdin(Stdio::null())
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .map_err(|e| {
            diag.error(
                "VOICE_STT",
                "Fallo ejecutando whisper-cli.exe",
                Some(e.to_string()),
            );
            DomainError::VoiceProcessing(format!("Error lanzando whisper-cli: {e}"))
        })?;

    let stderr_text = String::from_utf8_lossy(&output.stderr).trim().to_string();
    if !output.status.success() {
        diag.error(
            "VOICE_STT",
            format!("whisper-cli terminó con código {:?}", output.status.code()),
            Some(stderr_text),
        );
        return Err(DomainError::VoiceProcessing(
            "whisper-cli devolvió un error procesando el audio.".to_string(),
        ));
    }

    let raw = String::from_utf8_lossy(&output.stdout);
    Ok(sanitize_whisper_transcript(&raw).unwrap_or_default())
}

pub fn registry_output_has_spanish(output: &str) -> bool {
    output
        .lines()
        .filter(|line| line.trim_start().starts_with("Language"))
        .filter_map(|line| line.split_whitespace().last())
        .flat_map(|value| value.split(';'))
        .filter_map(|lcid| u32::from_str_radix(lcid.trim(), 16).ok())
        .any(|lcid| lcid & 0x3FF == 0x0A)
}

pub fn has_sapi_spanish_recognizer() -> bool {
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
            DomainError::VoiceProcessing(format!("No se pudo preparar el reconocedor SAPI: {e}"))
        })?;
    }
    Ok(path)
}

pub fn run_sapi_recognizer(wav_path: &Path, diag: &DiagnosticHub) -> Result<String, DomainError> {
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
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .map_err(|e| {
            diag.error(
                "VOICE_STT",
                "Error ejecutando PowerShell SAPI recognizer",
                Some(e.to_string()),
            );
            DomainError::VoiceProcessing(format!("Error ejecutando reconocedor de Windows: {e}"))
        })?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
        diag.error(
            "VOICE_STT",
            "El reconocedor SAPI de Windows falló",
            Some(stderr),
        );
        return Err(DomainError::VoiceProcessing(
            "El reconocedor de voz de Windows (español) no pudo procesar el audio.".to_string(),
        ));
    }

    let raw = String::from_utf8_lossy(&output.stdout).trim().to_string();
    Ok(sanitize_whisper_transcript(&raw).unwrap_or_default())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_spanish_recognizer_from_registry_output() {
        let es = "HKEY_LOCAL_MACHINE\\...\\MS-3082-80-DESK\\Attributes\n    Language    REG_SZ    C0A;40A\n";
        let en = "HKEY_LOCAL_MACHINE\\...\\MS-1033-80-DESK\\Attributes\n    Language    REG_SZ    409;9\n";
        assert!(registry_output_has_spanish(es));
        assert!(!registry_output_has_spanish(en));
        assert!(registry_output_has_spanish(&format!("{en}{es}")));
    }

    #[test]
    fn filters_whisper_subtitle_hallucinations_and_preserves_valid_commands() {
        assert_eq!(
            sanitize_whisper_transcript("[BLANK_AUDIO]\n(Música)"),
            None
        );
        assert_eq!(
            sanitize_whisper_transcript("Subtítulos realizados por la comunidad de Amara.org"),
            None
        );
        assert_eq!(
            sanitize_whisper_transcript("[00:00:00.000 --> 00:00:02.000]  ¿Cuánto falta para el final? "),
            Some("¿Cuánto falta para el final?".to_string())
        );
    }
}
