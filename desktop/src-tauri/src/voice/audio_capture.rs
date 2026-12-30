//! Microphone enumeration, preferred device selection with automatic fallback, live level metering,
//! and 16 kHz mono WAV encoding (in-memory & file).

use std::io::Cursor;
use std::path::Path;
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::{Arc, Mutex};

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::Stream;

use crate::core::diagnostics::{AudioInputDeviceInfo, DiagnosticHub};
use crate::core::errors::DomainError;
use crate::voice::dsp::{
    compute_rms, downmix_smart_mono_f32, downmix_smart_mono_i16, rms_to_meter_pct,
    TARGET_SAMPLE_RATE,
};

pub struct OpenedMicStream {
    pub stream: Stream,
    pub device_name: String,
    pub sample_rate: u32,
    pub channels: u16,
    pub samples: Arc<Mutex<Vec<f32>>>,
    pub live_level_pct: Arc<AtomicU8>,
}

pub fn list_audio_input_devices() -> Vec<AudioInputDeviceInfo> {
    let host = cpal::default_host();
    let default_name = host
        .default_input_device()
        .and_then(|d| d.name().ok())
        .unwrap_or_default();

    let Ok(devices) = host.input_devices() else {
        return Vec::new();
    };

    let mut list = Vec::new();
    for dev in devices {
        let Ok(name) = dev.name() else {
            continue;
        };
        let trimmed = name.trim().to_string();
        if trimmed.is_empty() {
            continue;
        }
        let (sample_rate_hz, channels) = dev
            .default_input_config()
            .map(|cfg| (cfg.sample_rate().0, cfg.channels()))
            .unwrap_or((48_000, 1));
        let is_default = !default_name.is_empty() && trimmed.eq_ignore_ascii_case(default_name.trim());
        list.push(AudioInputDeviceInfo {
            id: trimmed.clone(),
            name: trimmed,
            is_default,
            sample_rate_hz,
            channels,
        });
    }

    // Sort default device first, then alphabetical
    list.sort_by(|a, b| {
        b.is_default
            .cmp(&a.is_default)
            .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
    });
    list
}

pub fn resolve_input_device(
    preferred_name: Option<&str>,
    diag: &DiagnosticHub,
) -> Result<(cpal::Device, String), DomainError> {
    let host = cpal::default_host();
    let wanted = preferred_name.map(str::trim).filter(|s| !s.is_empty());

    if let Some(target) = wanted {
        if let Ok(mut devices) = host.input_devices() {
            if let Some(matched) = devices.find(|d| {
                d.name()
                    .map(|n| {
                        let clean = n.trim();
                        clean.eq_ignore_ascii_case(target)
                            || clean.to_lowercase().contains(&target.to_lowercase())
                    })
                    .unwrap_or(false)
            }) {
                let actual_name = matched.name().unwrap_or_else(|_| target.to_string());
                return Ok((matched, actual_name));
            }
        }
        diag.warn(
            "VOICE_MIC",
            format!(
                "El micrófono seleccionado «{target}» no está conectado; usando micrófono predeterminado de Windows."
            ),
            None,
        );
    }

    let device = host.default_input_device().ok_or_else(|| {
        DomainError::VoiceProcessing(
            "No se detectó ningún micrófono conectado en Windows.".to_string(),
        )
    })?;
    let name = device
        .name()
        .unwrap_or_else(|_| "Micrófono predeterminado".to_string());
    Ok((device, name))
}

pub fn open_mic_capture_stream(
    preferred_device: Option<&str>,
    max_record_seconds: usize,
    diag: Arc<DiagnosticHub>,
) -> Result<OpenedMicStream, DomainError> {
    let (device, device_name) = resolve_input_device(preferred_device, &diag)?;
    let config = device.default_input_config().map_err(|e| {
        diag.error(
            "VOICE_MIC",
            format!("No se pudo leer configuración de «{device_name}»"),
            Some(e.to_string()),
        );
        DomainError::VoiceProcessing(format!(
            "No se pudo leer la configuración del micrófono «{device_name}»."
        ))
    })?;

    let sample_rate = config.sample_rate().0;
    let channels_u16 = config.channels();
    let channels = usize::from(channels_u16);
    let max_samples = sample_rate as usize * max_record_seconds.max(1);
    let samples = Arc::new(Mutex::new(Vec::<f32>::with_capacity(
        sample_rate as usize * 4,
    )));
    let live_level_pct = Arc::new(AtomicU8::new(0));

    let samples_cb = Arc::clone(&samples);
    let level_cb = Arc::clone(&live_level_pct);
    let err_diag = Arc::clone(&diag);
    let err_dev_name = device_name.clone();

    let err_fn = move |err: cpal::StreamError| {
        err_diag.error(
            "VOICE_MIC",
            format!("Error de stream de audio en «{err_dev_name}»"),
            Some(err.to_string()),
        );
    };

    let stream = match config.sample_format() {
        cpal::SampleFormat::F32 => {
            let stream_cfg: cpal::StreamConfig = config.into();
            device.build_input_stream(
                &stream_cfg,
                move |data: &[f32], _| {
                    if let Ok(mut buf) = samples_cb.lock() {
                        let start_idx = buf.len();
                        downmix_smart_mono_f32(data, channels, &mut buf, max_samples);
                        if buf.len() > start_idx {
                            let chunk_rms = compute_rms(&buf[start_idx..]);
                            level_cb.store(rms_to_meter_pct(chunk_rms), Ordering::Relaxed);
                        }
                    }
                },
                err_fn,
                None,
            )
        }
        cpal::SampleFormat::I16 => {
            let stream_cfg: cpal::StreamConfig = config.into();
            device.build_input_stream(
                &stream_cfg,
                move |data: &[i16], _| {
                    if let Ok(mut buf) = samples_cb.lock() {
                        let start_idx = buf.len();
                        downmix_smart_mono_i16(data, channels, &mut buf, max_samples);
                        if buf.len() > start_idx {
                            let chunk_rms = compute_rms(&buf[start_idx..]);
                            level_cb.store(rms_to_meter_pct(chunk_rms), Ordering::Relaxed);
                        }
                    }
                },
                err_fn,
                None,
            )
        }
        cpal::SampleFormat::U16 => {
            let stream_cfg: cpal::StreamConfig = config.into();
            device.build_input_stream(
                &stream_cfg,
                move |data: &[u16], _| {
                    let converted: Vec<i16> = data
                        .iter()
                        .map(|&u| (i32::from(u) - 32_768) as i16)
                        .collect();
                    if let Ok(mut buf) = samples_cb.lock() {
                        let start_idx = buf.len();
                        downmix_smart_mono_i16(&converted, channels, &mut buf, max_samples);
                        if buf.len() > start_idx {
                            let chunk_rms = compute_rms(&buf[start_idx..]);
                            level_cb.store(rms_to_meter_pct(chunk_rms), Ordering::Relaxed);
                        }
                    }
                },
                err_fn,
                None,
            )
        }
        other => {
            return Err(DomainError::VoiceProcessing(format!(
                "Formato de audio no soportado ({other:?}) en «{device_name}»."
            )));
        }
    }
    .map_err(|e| {
        diag.error(
            "VOICE_MIC",
            format!("Fallo abriendo micrófono «{device_name}»"),
            Some(e.to_string()),
        );
        DomainError::VoiceProcessing(format!(
            "No se pudo abrir el micrófono «{device_name}». Verifica permisos de micrófono en Windows."
        ))
    })?;

    stream.play().map_err(|e| {
        diag.error(
            "VOICE_MIC",
            format!("Fallo iniciando stream de «{device_name}»"),
            Some(e.to_string()),
        );
        DomainError::VoiceProcessing("Error al iniciar captura de audio.".to_string())
    })?;

    Ok(OpenedMicStream {
        stream,
        device_name,
        sample_rate,
        channels: channels_u16,
        samples,
        live_level_pct,
    })
}

pub fn encode_wav_16k_bytes(samples: &[f32]) -> Result<Vec<u8>, DomainError> {
    let spec = hound::WavSpec {
        channels: 1,
        sample_rate: TARGET_SAMPLE_RATE,
        bits_per_sample: 16,
        sample_format: hound::SampleFormat::Int,
    };
    let mut cursor = Cursor::new(Vec::with_capacity(44 + samples.len() * 2));
    {
        let mut writer = hound::WavWriter::new(&mut cursor, spec)
            .map_err(|e| DomainError::VoiceProcessing(format!("Error creando WAV en memoria: {e}")))?;
        for &s in samples {
            let clamped = (s.clamp(-1.0, 1.0) * f32::from(i16::MAX)) as i16;
            writer
                .write_sample(clamped)
                .map_err(|e| DomainError::VoiceProcessing(format!("Error codificando muestra WAV: {e}")))?;
        }
        writer
            .finalize()
            .map_err(|e| DomainError::VoiceProcessing(format!("Error cerrando WAV: {e}")))?;
    }
    Ok(cursor.into_inner())
}

pub fn write_wav_16k_file(path: &Path, samples: &[f32]) -> Result<(), DomainError> {
    let bytes = encode_wav_16k_bytes(samples)?;
    std::fs::write(path, bytes)
        .map_err(|e| DomainError::VoiceProcessing(format!("Error guardando WAV temporal: {e}")))
}
