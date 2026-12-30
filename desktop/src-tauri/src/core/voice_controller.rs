//! Voice, microphone, Push-to-Talk, radio routing, corner-loss spoken replies, and system diagnostics.

use std::time::Duration;

use uuid::Uuid;

use crate::ai::intent_parser::{parse_driver_message, IntentType};
use crate::ai::response_builder::{build_corner_time_loss_reply, build_query_reply};
use crate::analysis::comparator::{compare_traces, CompareLapMeta};
use crate::analysis::reference_io::{
    check_compatibility, ReferenceLapCompatibility, TargetLapCompatibility,
};
use crate::core::diagnostics::{
    AudioInputDeviceInfo, MicTestResult, SystemDiagnosticsSnapshot,
};
use crate::core::errors::DomainError;
use crate::core::models::{
    now_ms, CompatibilityReport, ControllerButtonBinding, DriverReplyPayload, MessageCategory,
    PitStopRequest, RadioMessage, SetupCompatibility, SourceMode, VoiceStatus,
};
use crate::core::runtime::EngineerRuntime;
use crate::core::shared_state::MAX_RADIO_LOG;
use crate::voice::audio_capture::list_audio_input_devices;
use crate::voice::tts::SpeechPriority;

impl EngineerRuntime {
    pub fn handle_driver_message(&self, text: &str, origin: &str) -> DriverReplyPayload {
        let parsed = parse_driver_message(text);

        if origin == "VOICE" {
            self.diag.update_last_voice_intent(
                &parsed.normalized_text,
                parsed.intent_type.as_str(),
                parsed.confidence,
                parsed.match_method,
            );
            if parsed.intent_type == IntentType::Unknown {
                self.diag.warn(
                    "INTENT_NLU",
                    format!("Mensaje de voz sin intención reconocida: «{}»", parsed.raw_text),
                    Some(format!("normalized={}", parsed.normalized_text)),
                );
            }
        }

        self.append_radio_message(
            parsed.category,
            Some(parsed.intent_type.as_str()),
            parsed.raw_text.clone(),
            origin,
            false,
            SpeechPriority::Info,
        );

        match parsed.intent_type {
            IntentType::PreparePitStop => {
                let req = PitStopRequest {
                    compound: parsed.pit_params.compound,
                    fuel_to_add_liters: parsed.pit_params.fuel_to_add_liters,
                    change_tyres: parsed.pit_params.change_tyres.unwrap_or(true),
                    refuel: parsed.pit_params.refuel.unwrap_or(true),
                    target_lap: parsed.pit_params.target_lap,
                    repair_bodywork: parsed.pit_params.repair_bodywork,
                    origin: origin.to_string(),
                };
                match self.prepare_pit_stop(&req) {
                    Ok(plan) => DriverReplyPayload {
                        category: parsed.category,
                        intent_type: parsed.intent_type.as_str().to_string(),
                        reply: plan
                            .confirmation_prompt
                            .clone()
                            .unwrap_or_else(|| "Parada preparada.".to_string()),
                        pit_stop: Some(plan),
                    },
                    Err(err) => {
                        let msg = err.to_string();
                        self.append_radio_message(
                            MessageCategory::Alert,
                            Some(parsed.intent_type.as_str()),
                            msg.clone(),
                            "SYSTEM",
                            true,
                            SpeechPriority::Critical,
                        );
                        self.emit_snapshot();
                        DriverReplyPayload {
                            category: parsed.category,
                            intent_type: parsed.intent_type.as_str().to_string(),
                            reply: msg,
                            pit_stop: None,
                        }
                    }
                }
            }
            IntentType::ConfirmPitStop => match self.confirm_pit_stop() {
                Ok(resp) => DriverReplyPayload {
                    category: parsed.category,
                    intent_type: parsed.intent_type.as_str().to_string(),
                    reply: resp.result.message,
                    pit_stop: Some(resp.pit_stop),
                },
                Err(err) => {
                    let msg = err.to_string();
                    self.append_radio_message(
                        MessageCategory::EngineerReply,
                        Some(parsed.intent_type.as_str()),
                        msg.clone(),
                        "SYSTEM",
                        true,
                        SpeechPriority::Reply,
                    );
                    self.emit_snapshot();
                    DriverReplyPayload {
                        category: parsed.category,
                        intent_type: parsed.intent_type.as_str().to_string(),
                        reply: msg,
                        pit_stop: None,
                    }
                }
            },
            IntentType::CancelPitStop => {
                let plan = self.cancel_pit_stop();
                DriverReplyPayload {
                    category: parsed.category,
                    intent_type: parsed.intent_type.as_str().to_string(),
                    reply: "Parada cancelada.".to_string(),
                    pit_stop: Some(plan),
                }
            }
            IntentType::CornerTimeLoss => {
                let reply = self.build_corner_time_loss_voice_reply();
                self.append_radio_message(
                    MessageCategory::EngineerReply,
                    Some(parsed.intent_type.as_str()),
                    reply.clone(),
                    "SYSTEM",
                    true,
                    SpeechPriority::Reply,
                );
                self.emit_snapshot();
                DriverReplyPayload {
                    category: parsed.category,
                    intent_type: parsed.intent_type.as_str().to_string(),
                    reply,
                    pit_stop: None,
                }
            }
            _ => {
                let snapshot = self.get_snapshot();
                let reply = build_query_reply(parsed.intent_type, &snapshot);
                self.append_radio_message(
                    MessageCategory::EngineerReply,
                    Some(parsed.intent_type.as_str()),
                    reply.clone(),
                    "SYSTEM",
                    true,
                    SpeechPriority::Reply,
                );
                self.emit_snapshot();
                DriverReplyPayload {
                    category: parsed.category,
                    intent_type: parsed.intent_type.as_str().to_string(),
                    reply,
                    pit_stop: None,
                }
            }
        }
    }

    pub(crate) fn build_corner_time_loss_voice_reply(&self) -> String {
        let (driver, source_mode_str, last_lap_id, explicit_ref_id, active_car_track) = {
            let Ok(guard) = self.shared.read() else {
                return "Estado ocupado para analizar curvas.".to_string();
            };
            let mode = if guard.source_mode == SourceMode::Replay {
                "REPLAY"
            } else {
                "LIVE"
            };
            let car_track = guard.telemetry.as_ref().map(|f| {
                (
                    f.car_model.clone(),
                    f.track_name.clone(),
                    f.track_config.clone(),
                )
            });
            (
                guard.settings.driver_name.clone(),
                mode,
                guard.last_completed_lap_id,
                guard.explicit_reference_id.clone(),
                car_track,
            )
        };

        let target_opt = last_lap_id
            .and_then(|id| self.session_store.get_lap_with_trace(id, &driver).ok())
            .or_else(|| {
                let (car, track, cfg) = active_car_track.as_ref()?;
                self.session_store.get_latest_lap_with_trace(
                    car,
                    track,
                    cfg,
                    Some(source_mode_str),
                    &driver,
                    true,
                )
            });

        let Some((target_rec, target_trace)) = target_opt else {
            return "Aún no tengo una vuelta limpia completada con trazada para comparar curvas."
                .to_string();
        };

        let explicit_match = explicit_ref_id.as_deref().and_then(|ref_id| {
            let (rec, trace) = self
                .session_store
                .get_reference_lap_with_trace(ref_id)
                .ok()?;
            if rec.car_model.eq_ignore_ascii_case(&target_rec.car_model)
                && rec.track_name.eq_ignore_ascii_case(&target_rec.track_name)
                && rec.track_config.eq_ignore_ascii_case(&target_rec.track_config)
            {
                Some((rec, trace))
            } else {
                None
            }
        });

        let (is_explicit_ref, ref_label, ref_lap_ms, ref_track_len, ref_trace, compat) =
            if let Some((rec, trace)) = explicit_match {
                let compat = check_compatibility(
                    &TargetLapCompatibility {
                        car_model: &target_rec.car_model,
                        track_name: &target_rec.track_name,
                        track_config: &target_rec.track_config,
                        compound: &target_rec.tyre_compound,
                        setup_hash: None,
                        road_temp_c: None,
                    },
                    &ReferenceLapCompatibility {
                        car_model: &rec.car_model,
                        track_name: &rec.track_name,
                        track_config: &rec.track_config,
                        compound: &rec.tyre_compound,
                        setup_name: &rec.setup_name,
                        setup_hash: rec.setup_hash.as_deref(),
                        road_temp_c: rec.road_temp_c,
                    },
                );
                (
                    true,
                    format!("{} ({})", rec.driver_name, rec.setup_name),
                    rec.lap_time_ms,
                    rec.track_length_m,
                    trace,
                    compat,
                )
            } else {
                let Some((best_rec, best_trace)) =
                    self.session_store.get_best_lap_for_car_track_in_mode(
                        &target_rec.car_model,
                        &target_rec.track_name,
                        &target_rec.track_config,
                        Some(source_mode_str),
                        &driver,
                    )
                else {
                    return "Aún no tengo una vuelta de referencia válida con trazada para comparar curvas.".to_string();
                };

                if best_rec.id == target_rec.id {
                    return "Tu última vuelta es tu mejor vuelta propia hasta ahora; completa otra vuelta para comparar curvas.".to_string();
                }

                let compat = CompatibilityReport {
                    status: SetupCompatibility::ExactSetupMatch,
                    headline: "Mejor vuelta propia".to_string(),
                    notices: Vec::new(),
                };
                (
                    false,
                    format!("Mejor propia (Vta {})", best_rec.lap_number),
                    best_rec.lap_time_ms,
                    best_rec.track_length_m,
                    best_trace,
                    compat,
                )
            };

        match compare_traces(
            &CompareLapMeta {
                label: format!("Vuelta {}", target_rec.lap_number),
                lap_time_ms: target_rec.lap_time_ms,
                track_length_m: target_rec.track_length_m,
            },
            &target_trace,
            &CompareLapMeta {
                label: ref_label,
                lap_time_ms: ref_lap_ms,
                track_length_m: ref_track_len,
            },
            &ref_trace,
            compat,
        ) {
            Ok(cmp) => build_corner_time_loss_reply(&cmp, is_explicit_ref),
            Err(_) => {
                "No pude alinear la trazada de la última vuelta para analizar las curvas."
                    .to_string()
            }
        }
    }

    pub fn start_ptt(&self) -> VoiceStatus {
        self.ptt.start_recording();
        self.get_snapshot().voice
    }

    pub fn stop_ptt(&self) -> VoiceStatus {
        self.ptt.stop_recording();
        self.get_snapshot().voice
    }

    pub fn update_ptt_bindings(
        &self,
        hotkey: String,
        controller: Option<ControllerButtonBinding>,
    ) {
        self.ptt_input
            .update_bindings(hotkey.clone(), controller.clone());
        if let Ok(mut guard) = self.shared.write() {
            guard.voice_status.ptt_hotkey = hotkey;
            guard.voice_status.ptt_controller_label = controller
                .as_ref()
                .map(ControllerButtonBinding::display_label);
        }
        self.emit_snapshot();
    }

    pub fn capture_controller_button(
        &self,
        timeout_ms: u64,
    ) -> Result<Option<ControllerButtonBinding>, String> {
        let clamped_ms = timeout_ms.clamp(500, 30_000);
        self.ptt_input
            .capture_controller_button(Duration::from_millis(clamped_ms))
    }

    pub fn cancel_controller_capture(&self) {
        self.ptt_input.cancel_controller_capture();
    }

    pub fn set_ptt_capture_paused(&self, paused: bool) {
        self.ptt_input.set_capture_paused(paused);
    }

    pub fn list_input_microphones(&self) -> Vec<AudioInputDeviceInfo> {
        list_audio_input_devices()
    }

    pub fn test_microphone(&self, duration_ms: u64) -> Result<MicTestResult, DomainError> {
        let raw = self.ptt.run_microphone_diagnostic_test(duration_ms)?;
        let parsed = parse_driver_message(&raw.transcript);
        self.diag.update_last_voice_intent(
            &parsed.normalized_text,
            parsed.intent_type.as_str(),
            parsed.confidence,
            parsed.match_method,
        );

        let snapshot = self.get_snapshot();
        let preview_reply = match parsed.intent_type {
            IntentType::CornerTimeLoss => self.build_corner_time_loss_voice_reply(),
            IntentType::PreparePitStop => {
                let comp = parsed
                    .pit_params
                    .compound
                    .as_deref()
                    .unwrap_or("automático");
                let fuel = parsed
                    .pit_params
                    .fuel_to_add_liters
                    .map(|l| format!("{l:.0} L"))
                    .unwrap_or_else(|| "combustible auto".to_string());
                format!("Simulación parada: compuesto {comp}, {fuel}.")
            }
            IntentType::ConfirmPitStop => "Simulación: confirmaría la parada pendiente.".to_string(),
            IntentType::CancelPitStop => "Simulación: cancelaría la parada activa.".to_string(),
            IntentType::Unknown => String::new(),
            other => build_query_reply(other, &snapshot),
        };

        let advice = if !raw.report.vad_passed {
            format!(
                "No entró voz útil ({:.0} dBFS pico). Elige el micrófono de tu casco o sube la ganancia (+6 a +12 dB).",
                raw.report.peak_db
            )
        } else if raw.transcript.is_empty() {
            "Se detectó señal de audio, pero no se pudo transcribir texto. Habla claro en español cerca del micrófono.".to_string()
        } else if raw.report.peak_db < -32.0 {
            format!(
                "Voz reconocida, aunque el micrófono entra bajo ({:.0} dBFS). Recomendado añadir +6 dB de pre-ganancia.",
                raw.report.peak_db
            )
        } else if parsed.intent_type == IntentType::Unknown {
            "Voz transcrita correctamente, pero la frase no coincide con una orden de radio (prueba: «¿Cuánto combustible me queda?»).".to_string()
        } else {
            format!(
                "Micrófono y reconocimiento óptimos ({:.0} dBFS, respuesta en {} ms).",
                raw.report.peak_db, raw.inference_latency_ms
            )
        };

        Ok(MicTestResult {
            succeeded: raw.report.vad_passed && !raw.transcript.is_empty(),
            device_name: raw.device_name,
            capture_duration_ms: raw.capture_duration_ms,
            speech_duration_ms: raw.report.speech_duration_ms,
            rms_db: raw.report.raw_rms_db,
            peak_db: raw.report.peak_db,
            noise_floor_db: raw.report.noise_floor_db,
            vad_passed: raw.report.vad_passed,
            stt_backend: raw.stt_backend,
            stt_model: raw.stt_model,
            inference_latency_ms: raw.inference_latency_ms,
            transcript: raw.transcript,
            normalized_transcript: parsed.normalized_text,
            matched_intent: parsed.intent_type.as_str().to_string(),
            intent_confidence: parsed.confidence,
            engineer_preview_reply: preview_reply,
            advice,
        })
    }

    pub fn get_diagnostics(&self) -> SystemDiagnosticsSnapshot {
        let (selected_input, active_input, tts_backend) = self
            .shared
            .read()
            .map(|g| {
                (
                    g.settings.audio_input_device.clone(),
                    g.voice_status.active_input_device.clone(),
                    g.voice_status.tts_backend.clone(),
                )
            })
            .unwrap_or((None, None, "unknown".to_string()));

        SystemDiagnosticsSnapshot {
            log_file_path: self.diag.log_file_path(),
            stt_backend: self.ptt.backend_name().to_string(),
            stt_model_resolved: self.ptt.resolved_model_label(),
            whisper_server_warm: self.ptt.is_whisper_warm(),
            tts_backend,
            selected_input_device: selected_input,
            active_input_device: active_input,
            last_voice_capture: self.diag.last_voice_capture(),
            events: self.diag.events(),
        }
    }

    pub fn clear_diagnostics(&self) {
        self.diag.clear_events();
    }

    pub fn list_radio_history(&self, limit: usize) -> Vec<RadioMessage> {
        self.session_store.list_recent_radio(limit.clamp(1, 200))
    }

    pub(crate) fn append_radio_message(
        &self,
        category: MessageCategory,
        intent_type: Option<&str>,
        text: String,
        origin: &str,
        speak: bool,
        priority: SpeechPriority,
    ) {
        let msg = RadioMessage {
            id: Uuid::new_v4().to_string()[..10].to_string(),
            timestamp_ms: now_ms(),
            category,
            intent_type: intent_type.map(ToOwned::to_owned),
            text: text.clone(),
            origin: origin.to_string(),
        };
        if let Ok(mut guard) = self.shared.write() {
            if guard.radio_log.len() >= MAX_RADIO_LOG {
                guard.radio_log.pop_front();
            }
            guard.radio_log.push_back(msg.clone());
        }
        self.session_store.record_radio_message(&msg);
        if speak {
            self.tts_queue.enqueue(text, priority);
        }
    }
}
