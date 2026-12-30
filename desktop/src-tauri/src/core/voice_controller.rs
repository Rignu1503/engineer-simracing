//! Voice, microphone, Push-to-Talk, contextual radio routing, short-term conversational memory,
//! lap-scoped radio silence, optional local LLM fallback, and system diagnostics.

use std::time::Duration;

use uuid::Uuid;

use crate::ai::dialogue_catalog::{DialogueContext, RadioBrevity};
use crate::ai::intent_parser::{
    parse_driver_message, parse_driver_message_with_context, IntentType,
};
use crate::ai::llm_context_builder::{
    build_race_engineer_system_prompt, build_verified_facts, ExtraEngineeringFacts,
};
use crate::ai::llm_daemon::{discover_llm_assets, GroundedLlmQuery};
use crate::ai::response_builder::{
    build_contextual_query_reply, build_corner_time_loss_reply, build_segment_time_loss_reply,
    dialogue_context_from_snapshot, render_optimal_plans_reply,
};
use crate::analysis::comparator::{compare_traces, CompareLapMeta};
use crate::analysis::reference_io::{
    check_compatibility, ReferenceLapCompatibility, TargetLapCompatibility,
};
use crate::core::diagnostics::{
    AudioInputDeviceInfo, MicTestResult, SystemDiagnosticsSnapshot,
};
use crate::core::errors::DomainError;
use crate::core::models::{
    now_ms, CompatibilityReport, ControllerButtonBinding, DriverReplyPayload,
    EngineerStateSnapshot, LapComparisonResult, MessageCategory, PitStopRequest, RadioMessage,
    SessionType, SetupCompatibility, VoiceStatus,
};
use crate::core::runtime::EngineerRuntime;
use crate::core::shared_state::MAX_RADIO_LOG;
use crate::voice::audio_capture::list_audio_input_devices;
use crate::voice::tts::SpeechPriority;

impl EngineerRuntime {
    pub fn handle_driver_message(&self, text: &str, origin: &str) -> DriverReplyPayload {
        let (last_topic, last_reply, brevity, current_completed_laps, position, session_type) = {
            let Ok(guard) = self.shared.read() else {
                return DriverReplyPayload {
                    category: MessageCategory::System,
                    intent_type: "BUSY".to_string(),
                    reply: "Estado ocupado.".to_string(),
                    pit_stop: None,
                };
            };
            let (laps, pos, stype) = guard
                .telemetry
                .as_ref()
                .map(|t| (t.completed_laps, t.position, t.session_type))
                .unwrap_or((0, 0, SessionType::Unknown));
            (
                guard.conversation_memory.last_topic(),
                guard
                    .conversation_memory
                    .last_engineer_reply()
                    .map(ToOwned::to_owned),
                RadioBrevity::from_setting(&guard.settings.radio_brevity),
                laps,
                pos,
                stype,
            )
        };

        let parsed = parse_driver_message_with_context(text, last_topic);
        let dlg_ctx = DialogueContext {
            brevity,
            position,
            session_type,
        };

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
                    format!("Mensaje de voz sin intención determinista: «{}»", parsed.raw_text),
                    Some(format!("normalized={}", parsed.normalized_text)),
                );
            }
        }

        if let Ok(mut guard) = self.shared.write() {
            guard
                .conversation_memory
                .record_driver_turn(&parsed.raw_text, parsed.intent_type);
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
            IntentType::RepeatLastMessage => {
                let reply = match last_reply {
                    Some(prev) => format!("Repito: {prev}"),
                    None => "Todavía no te he enviado ningún mensaje previo en esta sesión."
                        .to_string(),
                };
                self.record_and_emit_engineer_reply(parsed.intent_type, &reply);
                DriverReplyPayload {
                    category: parsed.category,
                    intent_type: parsed.intent_type.as_str().to_string(),
                    reply,
                    pit_stop: None,
                }
            }
            IntentType::RadioSilenceCommand => {
                if let Ok(mut guard) = self.shared.write() {
                    guard
                        .conversation_memory
                        .activate_silence(current_completed_laps, parsed.silence_laps);
                }
                let scope = match parsed.silence_laps {
                    Some(1) => "por 1 vuelta".to_string(),
                    Some(n) => format!("por {n} vueltas"),
                    None => "hasta que me reactives".to_string(),
                };
                let reply = self.dialogue_catalog.render(
                    "radio_silence_on",
                    dlg_ctx,
                    &[("scope", &scope)],
                    "Copiado, silencio en radio {scope}.",
                );
                self.record_and_emit_engineer_reply(parsed.intent_type, &reply);
                DriverReplyPayload {
                    category: parsed.category,
                    intent_type: parsed.intent_type.as_str().to_string(),
                    reply,
                    pit_stop: None,
                }
            }
            IntentType::RadioResumeCommand => {
                if let Ok(mut guard) = self.shared.write() {
                    guard.conversation_memory.clear_silence();
                }
                let reply = self.dialogue_catalog.render(
                    "radio_silence_off",
                    dlg_ctx,
                    &[],
                    "Radio activa de nuevo. Te escucho.",
                );
                self.record_and_emit_engineer_reply(parsed.intent_type, &reply);
                DriverReplyPayload {
                    category: parsed.category,
                    intent_type: parsed.intent_type.as_str().to_string(),
                    reply,
                    pit_stop: None,
                }
            }
            IntentType::ApplyStrategyPitCommand => {
                match self.apply_strategy_to_pit_stop(None, origin) {
                    Ok(plan) => {
                        let reply = plan
                            .confirmation_prompt
                            .clone()
                            .unwrap_or_else(|| "Parada de estrategia óptima preparada.".to_string());
                        if let Ok(mut guard) = self.shared.write() {
                            guard
                                .conversation_memory
                                .record_engineer_reply(&reply, parsed.intent_type);
                        }
                        DriverReplyPayload {
                            category: parsed.category,
                            intent_type: parsed.intent_type.as_str().to_string(),
                            reply,
                            pit_stop: Some(plan),
                        }
                    }
                    Err(err) => {
                        let msg = err.to_string();
                        self.record_and_emit_engineer_reply(parsed.intent_type, &msg);
                        DriverReplyPayload {
                            category: parsed.category,
                            intent_type: parsed.intent_type.as_str().to_string(),
                            reply: msg,
                            pit_stop: None,
                        }
                    }
                }
            }
            IntentType::OptimalStrategyQuery => {
                let snapshot = self.get_snapshot();
                let reply = if !snapshot.strategy.optimized_plans.is_empty() {
                    build_contextual_query_reply(
                        parsed.intent_type,
                        &snapshot,
                        &self.dialogue_catalog,
                        brevity,
                    )
                } else {
                    let ws = self.get_strategy_workspace(None, None, None);
                    render_optimal_plans_reply(
                        &ws.plans,
                        &snapshot.strategy.strategy_options,
                        &self.dialogue_catalog,
                        dlg_ctx,
                    )
                };
                self.record_and_emit_engineer_reply(parsed.intent_type, &reply);
                DriverReplyPayload {
                    category: parsed.category,
                    intent_type: parsed.intent_type.as_str().to_string(),
                    reply,
                    pit_stop: None,
                }
            }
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
                    Ok(plan) => {
                        let reply = plan
                            .confirmation_prompt
                            .clone()
                            .unwrap_or_else(|| "Parada preparada.".to_string());
                        if let Ok(mut guard) = self.shared.write() {
                            guard
                                .conversation_memory
                                .record_engineer_reply(&reply, parsed.intent_type);
                        }
                        DriverReplyPayload {
                            category: parsed.category,
                            intent_type: parsed.intent_type.as_str().to_string(),
                            reply,
                            pit_stop: Some(plan),
                        }
                    }
                    Err(err) => {
                        let msg = err.to_string();
                        if let Ok(mut guard) = self.shared.write() {
                            guard
                                .conversation_memory
                                .record_engineer_reply(&msg, parsed.intent_type);
                        }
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
                Ok(resp) => {
                    if let Ok(mut guard) = self.shared.write() {
                        guard
                            .conversation_memory
                            .record_engineer_reply(&resp.result.message, parsed.intent_type);
                    }
                    DriverReplyPayload {
                        category: parsed.category,
                        intent_type: parsed.intent_type.as_str().to_string(),
                        reply: resp.result.message,
                        pit_stop: Some(resp.pit_stop),
                    }
                }
                Err(err) => {
                    let msg = err.to_string();
                    self.record_and_emit_engineer_reply(parsed.intent_type, &msg);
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
                let reply = "Parada cancelada.".to_string();
                if let Ok(mut guard) = self.shared.write() {
                    guard
                        .conversation_memory
                        .record_engineer_reply(&reply, parsed.intent_type);
                }
                DriverReplyPayload {
                    category: parsed.category,
                    intent_type: parsed.intent_type.as_str().to_string(),
                    reply,
                    pit_stop: Some(plan),
                }
            }
            IntentType::CornerTimeLoss => {
                let reply = self.build_corner_time_loss_voice_reply();
                self.record_and_emit_engineer_reply(parsed.intent_type, &reply);
                DriverReplyPayload {
                    category: parsed.category,
                    intent_type: parsed.intent_type.as_str().to_string(),
                    reply,
                    pit_stop: None,
                }
            }
            IntentType::SegmentTimeLoss => {
                let reply = self.build_segment_time_loss_voice_reply(dlg_ctx);
                self.record_and_emit_engineer_reply(parsed.intent_type, &reply);
                DriverReplyPayload {
                    category: parsed.category,
                    intent_type: parsed.intent_type.as_str().to_string(),
                    reply,
                    pit_stop: None,
                }
            }
            IntentType::TrackBenchmarkStatus => {
                let reply = self.build_track_benchmark_voice_reply(dlg_ctx);
                self.record_and_emit_engineer_reply(parsed.intent_type, &reply);
                DriverReplyPayload {
                    category: parsed.category,
                    intent_type: parsed.intent_type.as_str().to_string(),
                    reply,
                    pit_stop: None,
                }
            }
            IntentType::ActiveSetupStatus => {
                let reply = self.build_active_setup_voice_reply(dlg_ctx);
                self.record_and_emit_engineer_reply(parsed.intent_type, &reply);
                DriverReplyPayload {
                    category: parsed.category,
                    intent_type: parsed.intent_type.as_str().to_string(),
                    reply,
                    pit_stop: None,
                }
            }
            IntentType::Unknown => {
                let (reply, resolved_intent_label) =
                    self.resolve_open_question_or_fallback(&parsed.raw_text, brevity);
                if let Ok(mut guard) = self.shared.write() {
                    guard
                        .conversation_memory
                        .record_engineer_reply(&reply, IntentType::Unknown);
                }
                self.append_radio_message(
                    MessageCategory::EngineerReply,
                    Some(resolved_intent_label),
                    reply.clone(),
                    "SYSTEM",
                    true,
                    SpeechPriority::Reply,
                );
                self.emit_snapshot();
                DriverReplyPayload {
                    category: parsed.category,
                    intent_type: resolved_intent_label.to_string(),
                    reply,
                    pit_stop: None,
                }
            }
            _ => {
                let snapshot = self.get_snapshot();
                let reply = build_contextual_query_reply(
                    parsed.intent_type,
                    &snapshot,
                    &self.dialogue_catalog,
                    brevity,
                );
                self.record_and_emit_engineer_reply(parsed.intent_type, &reply);
                DriverReplyPayload {
                    category: parsed.category,
                    intent_type: parsed.intent_type.as_str().to_string(),
                    reply,
                    pit_stop: None,
                }
            }
        }
    }

    fn record_and_emit_engineer_reply(&self, intent: IntentType, reply: &str) {
        if let Ok(mut guard) = self.shared.write() {
            guard
                .conversation_memory
                .record_engineer_reply(reply, intent);
        }
        self.append_radio_message(
            MessageCategory::EngineerReply,
            Some(intent.as_str()),
            reply.to_string(),
            "SYSTEM",
            true,
            SpeechPriority::Reply,
        );
        self.emit_snapshot();
    }

    fn resolve_open_question_or_fallback(
        &self,
        raw_question: &str,
        brevity: RadioBrevity,
    ) -> (String, &'static str) {
        let settings = self.get_settings();
        if settings.llm_enabled {
            let assets = discover_llm_assets(&settings.llm_server_path, &settings.llm_model_path);
            if assets.is_complete() {
                let snapshot = self.get_snapshot();
                let extra = self.collect_extra_engineering_facts(&snapshot);
                let facts = build_verified_facts(&snapshot, &extra);
                if let Ok(facts_json) = serde_json::to_string(&facts) {
                    let recent_turns = self
                        .shared
                        .read()
                        .map(|g| g.conversation_memory.recent_turns())
                        .unwrap_or_default();
                    let sys_prompt = build_race_engineer_system_prompt(brevity);
                    let timeout = Duration::from_millis(settings.llm_timeout_ms.clamp(800, 8000));
                    match self.llm_daemon.ask_grounded(
                        &assets,
                        &GroundedLlmQuery {
                            system_prompt: sys_prompt,
                            facts_json: &facts_json,
                            recent_turns: &recent_turns,
                            driver_question: raw_question,
                            max_tokens: settings.llm_max_tokens,
                            timeout,
                        },
                        &self.diag,
                    ) {
                        Ok((llm_reply, latency_ms)) => {
                            self.diag.info(
                                "AI_LLM",
                                format!("Respuesta IA Local generada en {latency_ms} ms"),
                                Some(format!("pregunta={raw_question}")),
                            );
                            return (llm_reply, "AI_CONVERSATIONAL");
                        }
                        Err(err) => {
                            self.diag.warn(
                                "AI_LLM",
                                "Fallback determinista tras error/timeout de IA Local",
                                Some(err.to_string()),
                            );
                        }
                    }
                }
            }
        }

        let snapshot = self.get_snapshot();
        (
            build_contextual_query_reply(
                IntentType::Unknown,
                &snapshot,
                &self.dialogue_catalog,
                brevity,
            ),
            "UNKNOWN",
        )
    }

    fn collect_extra_engineering_facts(
        &self,
        snapshot: &EngineerStateSnapshot,
    ) -> ExtraEngineeringFacts {
        let mut extra = ExtraEngineeringFacts::default();
        let (active_setup, driver) = self
            .shared
            .read()
            .map(|g| (g.active_setup.clone(), g.settings.driver_name.clone()))
            .unwrap_or((None, "Piloto FDA".to_string()));

        if let Some(ref setup) = active_setup {
            extra.active_setup_name = Some(setup.setup_name.clone());
        }

        if let Some(ref t) = snapshot.telemetry {
            if let Ok(overview) = self.session_store.get_car_track_overview(
                &t.car_model,
                &t.track_name,
                &t.track_config,
                "ALL",
                &driver,
                None,
            ) {
                let fmt = |ms: i32| -> String {
                    let s = ms as f64 / 1000.0;
                    let m = (s / 60.0).floor() as i32;
                    format!("{m}:{:06.3}", s - f64::from(m) * 60.0)
                };
                extra.personal_best_lap = overview.summary.best_lap_ms.map(fmt);
                extra.theoretical_best_lap = overview.summary.theoretical_best_ms.map(fmt);
                extra.driving_potential_s = overview
                    .summary
                    .driving_potential_ms
                    .map(|ms| (ms as f32) / 1000.0);

                if let Some(ref setup) = active_setup {
                    if let Some(entry) = overview
                        .setup_leaderboard
                        .iter()
                        .find(|e| e.chassis_hash == setup.chassis_hash)
                    {
                        extra.active_setup_delta_vs_base_s =
                            Some((entry.delta_vs_reference_setup_ms as f32) / 1000.0);
                    }
                }
            }
        }

        if let Ok((cmp, is_explicit)) = self.compute_last_lap_comparison() {
            extra.worst_corner_summary = Some(build_corner_time_loss_reply(&cmp, is_explicit));
            let ctx = dialogue_context_from_snapshot(snapshot, RadioBrevity::RaceConcise);
            extra.worst_segment_summary =
                Some(build_segment_time_loss_reply(&cmp, &self.dialogue_catalog, ctx));
        }

        extra
    }

    pub(crate) fn build_track_benchmark_voice_reply(&self, ctx: DialogueContext) -> String {
        let (car_track, driver) = {
            let Ok(guard) = self.shared.read() else {
                return "Estado ocupado.".to_string();
            };
            let scope = guard.telemetry.as_ref().map(|f| {
                (
                    f.car_model.clone(),
                    f.track_name.clone(),
                    f.track_config.clone(),
                )
            });
            (scope, guard.settings.driver_name.clone())
        };

        let Some((car, track, cfg)) = car_track else {
            return "Entra a pista en Assetto Corsa para consultar tu récord y mejor teórico en este circuito."
                .to_string();
        };

        let Ok(overview) = self
            .session_store
            .get_car_track_overview(&car, &track, &cfg, "ALL", &driver, None)
        else {
            return "No pude consultar la base histórica de este circuito.".to_string();
        };

        let Some(pb_ms) = overview.summary.best_lap_ms else {
            return "Aún no tienes vueltas limpias registradas con este coche y circuito.".to_string();
        };

        let fmt = |ms: i32| -> String {
            let s = ms as f64 / 1000.0;
            let m = (s / 60.0).floor() as i32;
            format!("{m}:{:06.3}", s - f64::from(m) * 60.0)
        };

        let pb_str = fmt(pb_ms);
        let setup_tag = overview
            .summary
            .best_lap_setup_name
            .as_ref()
            .map(|s| format!(" con setup {s}"))
            .unwrap_or_default();

        if let Some(theo_ms) = overview.summary.theoretical_best_ms {
            let theo_str = fmt(theo_ms);
            let pot_str = format!("{:.2}", (pb_ms - theo_ms).max(0) as f64 / 1000.0);
            self.dialogue_catalog.render(
                "track_benchmark",
                ctx,
                &[
                    ("pb", &pb_str),
                    ("setup_tag", &setup_tag),
                    ("theoretical", &theo_str),
                    ("potential_s", &pot_str),
                ],
                "Tu récord aquí es {pb}{setup_tag}. Mejor teórico {theoretical}, potencial {potential_s} s.",
            )
        } else {
            format!("Tu récord aquí es {pb_str}{setup_tag}.")
        }
    }

    pub(crate) fn build_active_setup_voice_reply(&self, ctx: DialogueContext) -> String {
        let (car_track, active_setup, driver) = {
            let Ok(guard) = self.shared.read() else {
                return "Estado ocupado.".to_string();
            };
            let scope = guard.telemetry.as_ref().map(|f| {
                (
                    f.car_model.clone(),
                    f.track_name.clone(),
                    f.track_config.clone(),
                )
            });
            (
                scope,
                guard.active_setup.clone(),
                guard.settings.driver_name.clone(),
            )
        };

        let Some((car, track, cfg)) = car_track else {
            return "Sin sesión activa en pista para validar el setup del coche.".to_string();
        };

        let Some(setup) = active_setup else {
            return "No encontré un archivo setup .ini activo para este coche en Documentos de Assetto Corsa."
                .to_string();
        };

        if let Ok(overview) = self
            .session_store
            .get_car_track_overview(&car, &track, &cfg, "ALL", &driver, None)
        {
            if let Some(entry) = overview
                .setup_leaderboard
                .iter()
                .find(|e| e.chassis_hash == setup.chassis_hash)
            {
                let diff_s = entry.delta_vs_reference_setup_ms as f64 / 1000.0;
                if entry.delta_vs_reference_setup_ms == 0 {
                    return if ctx.brevity == RadioBrevity::RaceConcise {
                        format!("Setup {} activo (referencia más rápida aquí).", setup.setup_name)
                    } else {
                        format!(
                            "Llevas el setup {}, que es tu referencia más rápida en este circuito con {} vueltas limpias.",
                            setup.setup_name, entry.valid_lap_count
                        )
                    };
                }
                let sign = if diff_s > 0.0 { "+" } else { "" };
                return format!(
                    "Llevas el setup {} ({sign}{diff_s:.2} s frente a tu setup base).",
                    setup.setup_name
                );
            }
        }

        format!(
            "Llevas detectado el setup {} ({}). Completa vueltas limpias para medir cuánto vale en crono.",
            setup.setup_name,
            setup.source.as_str()
        )
    }

    fn compute_last_lap_comparison(&self) -> Result<(LapComparisonResult, bool), String> {
        let (driver, last_lap_id, explicit_ref_id, active_car_track) = {
            let Ok(guard) = self.shared.read() else {
                return Err("Estado ocupado para analizar trazadas.".to_string());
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
                guard.last_completed_lap_id,
                guard.explicit_reference_id.clone(),
                car_track,
            )
        };

        let target_opt = last_lap_id
            .and_then(|id| self.session_store.get_lap_with_trace(id, &driver).ok())
            .or_else(|| {
                let (car, track, cfg) = active_car_track.as_ref()?;
                self.session_store
                    .get_latest_lap_with_trace(car, track, cfg, &driver, true)
            });

        let Some((target_rec, target_trace)) = target_opt else {
            return Err(
                "Aún no tengo una vuelta limpia completada con trazada para comparar.".to_string(),
            );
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
                        setup_hash: target_rec.setup_chassis_hash.as_deref(),
                        setup_trim_hash: target_rec.setup_trim_hash.as_deref(),
                        road_temp_c: target_rec.road_temp_c,
                    },
                    &ReferenceLapCompatibility {
                        car_model: &rec.car_model,
                        track_name: &rec.track_name,
                        track_config: &rec.track_config,
                        compound: &rec.tyre_compound,
                        setup_name: &rec.setup_name,
                        setup_hash: rec.setup_hash.as_deref(),
                        setup_trim_hash: rec.setup_trim_hash.as_deref(),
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
                let Some((best_rec, best_trace)) = self.session_store.get_best_lap_for_car_track(
                    &target_rec.car_model,
                    &target_rec.track_name,
                    &target_rec.track_config,
                    &driver,
                ) else {
                    return Err(
                        "Aún no tengo una vuelta de referencia válida con trazada para comparar."
                            .to_string(),
                    );
                };

                if best_rec.id == target_rec.id {
                    return Err(
                        "Tu última vuelta es tu mejor vuelta propia hasta ahora; completa otra vuelta para comparar."
                            .to_string(),
                    );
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

        compare_traces(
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
        )
        .map(|cmp| (cmp, is_explicit_ref))
        .map_err(|_| {
            "No pude alinear la trazada de la última vuelta para analizar la comparación."
                .to_string()
        })
    }

    pub(crate) fn build_corner_time_loss_voice_reply(&self) -> String {
        match self.compute_last_lap_comparison() {
            Ok((cmp, is_explicit_ref)) => build_corner_time_loss_reply(&cmp, is_explicit_ref),
            Err(msg) => msg,
        }
    }

    pub(crate) fn build_segment_time_loss_voice_reply(&self, ctx: DialogueContext) -> String {
        match self.compute_last_lap_comparison() {
            Ok((cmp, _)) => build_segment_time_loss_reply(&cmp, &self.dialogue_catalog, ctx),
            Err(msg) => msg,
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
        let brevity = RadioBrevity::from_setting(&self.get_settings().radio_brevity);
        let ctx = dialogue_context_from_snapshot(&snapshot, brevity);
        let preview_reply = match parsed.intent_type {
            IntentType::CornerTimeLoss => self.build_corner_time_loss_voice_reply(),
            IntentType::SegmentTimeLoss => self.build_segment_time_loss_voice_reply(ctx),
            IntentType::TrackBenchmarkStatus => self.build_track_benchmark_voice_reply(ctx),
            IntentType::ActiveSetupStatus => self.build_active_setup_voice_reply(ctx),
            IntentType::RepeatLastMessage => "Simulación: repetiría el último mensaje.".to_string(),
            IntentType::RadioSilenceCommand => "Simulación: activaría silencio temporal en radio.".to_string(),
            IntentType::RadioResumeCommand => "Simulación: reactivaría la radio.".to_string(),
            IntentType::ApplyStrategyPitCommand => {
                "Simulación: prepararía la parada óptima de la estrategia en boxes.".to_string()
            }
            IntentType::OptimalStrategyQuery => {
                if !snapshot.strategy.optimized_plans.is_empty() {
                    build_contextual_query_reply(
                        parsed.intent_type,
                        &snapshot,
                        &self.dialogue_catalog,
                        brevity,
                    )
                } else {
                    let ws = self.get_strategy_workspace(None, None, None);
                    render_optimal_plans_reply(
                        &ws.plans,
                        &snapshot.strategy.strategy_options,
                        &self.dialogue_catalog,
                        ctx,
                    )
                }
            }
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
            IntentType::Unknown => {
                if self.get_settings().llm_enabled {
                    "Se enrutaría al Modo IA Local (Qwen2.5-1.5B).".to_string()
                } else {
                    String::new()
                }
            }
            other => build_contextual_query_reply(other, &snapshot, &self.dialogue_catalog, brevity),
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
        } else if parsed.intent_type == IntentType::Unknown && !self.get_settings().llm_enabled {
            "Voz transcrita correctamente; para preguntas abiertas activa el Modo IA Local o usa una orden estándar.".to_string()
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

        let llm = self.get_local_llm_status();
        let dlg = self.dialogue_catalog.status();

        SystemDiagnosticsSnapshot {
            log_file_path: self.diag.log_file_path(),
            stt_backend: self.ptt.backend_name().to_string(),
            stt_model_resolved: self.ptt.resolved_model_label(),
            whisper_server_warm: self.ptt.is_whisper_warm(),
            tts_backend,
            selected_input_device: selected_input,
            active_input_device: active_input,
            llm_enabled: llm.enabled,
            llm_server_warm: llm.server_warm,
            llm_model_resolved: llm.model_label,
            llm_last_latency_ms: llm.last_latency_ms,
            llm_last_error: llm.last_error,
            dialogue_catalog_path: dlg.file_path,
            dialogue_catalog_variants: dlg.variant_count,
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
        let mut suppressed_by_silence = false;
        if let Ok(mut guard) = self.shared.write() {
            let completed_laps = guard
                .telemetry
                .as_ref()
                .map(|t| t.completed_laps)
                .unwrap_or(0);
            if priority == SpeechPriority::Info
                && guard.conversation_memory.is_silenced(completed_laps)
            {
                suppressed_by_silence = true;
            }
            if guard.radio_log.len() >= MAX_RADIO_LOG {
                guard.radio_log.pop_front();
            }
            guard.radio_log.push_back(msg.clone());
        }
        self.session_store.record_radio_message(&msg);
        if speak && !suppressed_by_silence {
            self.tts_queue.enqueue(text, priority);
        }
    }
}
