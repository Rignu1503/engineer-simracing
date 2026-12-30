//! Concise Spanish race-radio reply builder strictly grounded in verified state snapshots.

use crate::core::models::{
    ConnectionState, DataQuality, EngineerStateSnapshot, LapComparisonResult, PaceTrend,
    PitExecutionMode, PitStopStatus, StrategyStatus,
};

use super::intent_parser::IntentType;

fn format_lap_time(ms: Option<i32>) -> String {
    let Some(ms) = ms.filter(|&v| v > 0) else {
        return "sin registro".to_string();
    };
    let total_s = ms as f64 / 1000.0;
    let minutes = (total_s / 60.0).floor() as i32;
    let seconds = total_s - f64::from(minutes) * 60.0;
    format!("{minutes}:{seconds:06.3}")
}

pub fn build_query_reply(intent: IntentType, state: &EngineerStateSnapshot) -> String {
    match intent {
        IntentType::FuelRemaining => build_fuel_reply(state),
        IntentType::LapsRemaining => build_laps_reply(state),
        IntentType::SessionRemaining => build_session_remaining_reply(state),
        IntentType::GapStatus => build_gap_reply(state),
        IntentType::PitRecommendation => build_pit_recommendation_reply(state),
        IntentType::PaceAnalysis => build_pace_reply(state),
        IntentType::TyreStatus => build_tyre_reply(state),
        IntentType::PitPlanStatus => build_pit_status_reply(state),
        IntentType::SessionSummary => build_summary_reply(state),
        IntentType::CarLiveStatus => build_car_live_reply(state),
        IntentType::PositionStatus => build_position_reply(state),
        IntentType::LapTimeStatus => build_lap_time_reply(state),
        IntentType::CornerTimeLoss => {
            "Necesito una vuelta limpia completada con trazada para comparar en qué curva pierdes tiempo."
                .to_string()
        }
        _ => "No entendí la consulta. Pregunta por combustible, cuánto falta de carrera, vueltas de autonomía, ritmo, velocidad, posición, neumáticos, en qué curva pierdes tiempo, o di 'prepara una parada con Medium y 35 litros'.".to_string(),
    }
}

fn source_prefix(state: &EngineerStateSnapshot) -> &'static str {
    if state.connection_state == ConnectionState::Replay {
        "[REPLAY] "
    } else {
        ""
    }
}

fn gear_label(gear: i32) -> String {
    match gear {
        g if g < 0 => "reversa".to_string(),
        0 => "neutro".to_string(),
        g => format!("{g}ª marcha"),
    }
}

fn build_car_live_reply(state: &EngineerStateSnapshot) -> String {
    let Some(frame) = state.telemetry.as_ref() else {
        return "Sin conexión con el simulador. No tengo datos del coche en vivo.".to_string();
    };
    format!(
        "{}Vas a {:.0} km/h en {} a {} rpm.",
        source_prefix(state),
        frame.speed_kmh,
        gear_label(frame.gear),
        frame.rpms
    )
}

fn build_position_reply(state: &EngineerStateSnapshot) -> String {
    let Some(frame) = state.telemetry.as_ref() else {
        return "Sin conexión con el simulador.".to_string();
    };
    let mut reply = if frame.position > 0 {
        format!("{}Vas en posición {}", source_prefix(state), frame.position)
    } else {
        format!("{}El simulador no reporta posición en esta sesión", source_prefix(state))
    };
    reply.push_str(&format!(", vuelta {}", frame.completed_laps + 1));
    if frame.total_laps > 0 {
        reply.push_str(&format!(" de {}", frame.total_laps));
    }
    reply.push('.');
    reply
}

fn build_session_remaining_reply(state: &EngineerStateSnapshot) -> String {
    let Some(frame) = state.telemetry.as_ref() else {
        return "Sin conexión con el simulador para consultar lo que resta de sesión.".to_string();
    };

    if frame.is_timed_race || frame.session_time_left_s > 0.5 {
        let secs = frame.session_time_left_s.max(0.0).round() as u64;
        let mins = secs / 60;
        let rem_s = secs % 60;
        let extra = if frame.has_extra_lap {
            " más una vuelta extra"
        } else {
            ""
        };
        let mut reply = format!(
            "{}Quedan {mins} minutos y {rem_s:02} segundos para el final{extra}.",
            source_prefix(state)
        );
        if let Some(est_laps) = state.strategy.laps_remaining_est {
            reply.push_str(&format!(" Estimamos unas {est_laps:.1} vueltas restantes."));
        }
        return reply;
    }

    if frame.total_laps > 0 {
        let remaining = (frame.total_laps - frame.completed_laps).max(0);
        return format!(
            "{}Faltan {remaining} vueltas para el final; estás en la vuelta {} de {}.",
            source_prefix(state),
            (frame.completed_laps + 1).min(frame.total_laps),
            frame.total_laps
        );
    }

    format!(
        "{}Sesión abierta sin límite fijo de vueltas ni tiempo. Llevas {} vueltas completadas.",
        source_prefix(state),
        frame.completed_laps
    )
}

fn build_gap_reply(state: &EngineerStateSnapshot) -> String {
    let Some(frame) = state.telemetry.as_ref() else {
        return "Sin conexión con el simulador.".to_string();
    };
    if frame.position == 1 {
        return format!(
            "{}Lideras la sesión en P1, vuelta {}.",
            source_prefix(state),
            frame.completed_laps + 1
        );
    }
    if frame.position > 1 {
        return format!(
            "{}Vas en P{}, vuelta {}. Shared Memory estándar de Assetto Corsa no expone el intervalo exacto en segundos con el líder.",
            source_prefix(state),
            frame.position,
            frame.completed_laps + 1
        );
    }
    format!(
        "{}Assetto Corsa no reporta tabla de posiciones ni intervalos con rivales en este tipo de sesión.",
        source_prefix(state)
    )
}

fn build_lap_time_reply(state: &EngineerStateSnapshot) -> String {
    let Some(frame) = state.telemetry.as_ref() else {
        return "Sin conexión con el simulador.".to_string();
    };
    format!(
        "{}Vuelta actual {}, última {}, mejor {}.",
        source_prefix(state),
        format_lap_time(Some(frame.current_lap_ms)),
        format_lap_time(Some(frame.last_lap_ms)),
        format_lap_time(Some(frame.best_lap_ms))
    )
}

fn build_fuel_reply(state: &EngineerStateSnapshot) -> String {
    let Some(frame) = state.telemetry.as_ref() else {
        return "Sin conexión con el simulador. No tengo lectura de combustible.".to_string();
    };
    let metrics = &state.strategy.fuel_metrics;
    let base = format!(
        "Llevas {:.1} litros de {:.0}.",
        frame.fuel_liters, frame.max_fuel_liters
    );
    let Some(avg) = metrics.avg_per_lap_liters else {
        return format!("{base} Aún no tengo vueltas limpias para calcular el consumo por vuelta.");
    };
    let note = if metrics.quality == DataQuality::ManualProfile {
        " (estimado del perfil manual)"
    } else {
        ""
    };
    let mut reply = format!("{base} Consumo medio {avg:.2} litros por vuelta{note}.");
    if let Some(safe) = state.strategy.laps_of_fuel_safe {
        reply.push_str(&format!(" Autonomía segura: {safe:.1} vueltas."));
    }
    reply
}

fn build_laps_reply(state: &EngineerStateSnapshot) -> String {
    let Some(frame) = state.telemetry.as_ref() else {
        return "Sin conexión con el simulador.".to_string();
    };
    if state.strategy.status != StrategyStatus::Ok {
        return format!(
            "Tienes {:.1} litros, pero aún no tengo datos suficientes de consumo para estimar vueltas restantes.",
            frame.fuel_liters
        );
    }
    let raw = state.strategy.laps_of_fuel_raw.unwrap_or(0.0);
    let safe = state.strategy.laps_of_fuel_safe.unwrap_or(0.0);
    let mut reply = format!(
        "Puedes hacer {raw:.1} vueltas al límite, o {safe:.1} vueltas manteniendo {:.1} de margen.",
        state.strategy.safety_margin_laps
    );
    if let Some(rem) = state.strategy.laps_remaining_est {
        reply.push_str(&format!(" Quedan {rem:.0} vueltas de carrera."));
    }
    reply
}

fn build_pit_recommendation_reply(state: &EngineerStateSnapshot) -> String {
    if state.telemetry.is_none() {
        return "Sin telemetría activa para recomendar una parada.".to_string();
    }
    if state.strategy.status != StrategyStatus::Ok {
        return "Todavía no tengo vueltas válidas de consumo para recomendarte una vuelta de parada."
            .to_string();
    }
    if let Some(delta) = state.strategy.fuel_delta_liters {
        if delta >= 0.0 {
            if let (Some(ws), Some(we)) =
                (state.strategy.pit_window_start, state.strategy.pit_window_end)
            {
                return format!(
                    "Vas sobrado de combustible por {delta:.1} litros, pero hay ventana de parada entre vueltas {ws} y {we}."
                );
            }
            return format!(
                "No necesitas parar por combustible; tienes un margen de {delta:.1} litros."
            );
        }
    }
    let add_l = state.strategy.recommended_fuel_to_add_liters.unwrap_or(0.0);
    if let Some(lap) = state.strategy.recommended_pit_lap {
        format!("Recomiendo entrar en la vuelta {lap} y añadir {add_l:.1} litros.")
    } else {
        format!("Necesitarás añadir {add_l:.1} litros para terminar con margen.")
    }
}

fn build_pace_reply(state: &EngineerStateSnapshot) -> String {
    let pace = &state.pace;
    if pace.sample_laps_count == 0 || pace.last_lap_ms.is_none() {
        return "Aún no hay vueltas limpias completadas para analizar tu ritmo.".to_string();
    }
    let last_str = format_lap_time(pace.last_lap_ms);
    let best_str = format_lap_time(pace.best_lap_ms);
    let Some(delta_ms) = pace.delta_vs_rolling_ms else {
        return format!("Última vuelta {last_str}, mejor {best_str}.");
    };
    if pace.trend == PaceTrend::InsufficientData {
        return format!(
            "Última vuelta {last_str}, mejor {best_str}. Necesito tres vueltas limpias para ver tendencia."
        );
    }
    let sign = if delta_ms >= 0.0 { "+" } else { "" };
    let trend_label = match pace.trend {
        PaceTrend::Improving => "mejorando",
        PaceTrend::Degrading => "cayendo",
        _ => "estable",
    };
    format!(
        "Última vuelta {last_str}, ritmo {trend_label} ({sign}{:.2} s respecto a tus últimas vueltas). Tu mejor vuelta es {best_str}.",
        delta_ms / 1000.0
    )
}

fn build_tyre_reply(state: &EngineerStateSnapshot) -> String {
    let Some(frame) = state.telemetry.as_ref() else {
        return "Sin conexión con el simulador.".to_string();
    };
    let tyres = &frame.tyres;
    let mut parts = Vec::new();
    if !tyres.compound.is_empty() {
        parts.push(format!("Compuesto {}.", tyres.compound));
    }
    if tyres.temp_quality == DataQuality::Live {
        let fl = tyres.core_temp_c.fl.unwrap_or(0.0);
        let fr = tyres.core_temp_c.fr.unwrap_or(0.0);
        let rl = tyres.core_temp_c.rl.unwrap_or(0.0);
        let rr = tyres.core_temp_c.rr.unwrap_or(0.0);
        parts.push(format!("Core delante {fl:.0}/{fr:.0} °C, detrás {rl:.0}/{rr:.0} °C."));
    } else {
        parts.push("Temperaturas no disponibles en esta sesión.".to_string());
    }
    if tyres.wear_quality == DataQuality::Live {
        let fl = tyres.wear_pct.fl.unwrap_or(0.0);
        let fr = tyres.wear_pct.fr.unwrap_or(0.0);
        let rl = tyres.wear_pct.rl.unwrap_or(0.0);
        let rr = tyres.wear_pct.rr.unwrap_or(0.0);
        parts.push(format!("Desgaste {fl:.0}/{fr:.0}/{rl:.0}/{rr:.0}%."));
    } else {
        parts.push("El simulador no reporta desgaste de neumáticos aquí.".to_string());
    }
    parts.join(" ")
}

fn build_pit_status_reply(state: &EngineerStateSnapshot) -> String {
    let plan = &state.pit_stop;
    match plan.status {
        PitStopStatus::Idle => "No hay ninguna parada preparada.".to_string(),
        PitStopStatus::Cancelled => "La última parada fue cancelada.".to_string(),
        PitStopStatus::AwaitingConfirmation | PitStopStatus::Draft => plan
            .confirmation_prompt
            .clone()
            .unwrap_or_else(|| "Hay una parada pendiente de confirmación.".to_string()),
        PitStopStatus::Confirmed => {
            let lap_text = plan
                .target_lap
                .map_or_else(|| "próxima vuelta".to_string(), |l| format!("vuelta {l}"));
            let comp = plan.compound.as_deref().unwrap_or("sin cambio especificado");
            let mode_text = match plan.execution_mode {
                PitExecutionMode::QuickPitsExperimental => "Modo Quick Pits automático.",
                PitExecutionMode::AssistedSafe => "Modo Asistido Seguro.",
            };
            format!(
                "Parada confirmada para {lap_text}: compuesto {comp}, {:.1} litros. {mode_text}",
                plan.fuel_to_add_liters
            )
        }
    }
}

fn build_summary_reply(state: &EngineerStateSnapshot) -> String {
    if state.connection_state == ConnectionState::Disconnected {
        return "Sin conexión con Assetto Corsa. Puedes iniciar el modo Replay para pruebas."
            .to_string();
    }
    let Some(frame) = state.telemetry.as_ref() else {
        return "Sin conexión con Assetto Corsa.".to_string();
    };
    let prefix = if state.connection_state == ConnectionState::Replay {
        "[REPLAY] "
    } else {
        ""
    };
    let mut base = format!(
        "{prefix}Posición {}, vuelta {}",
        frame.position, frame.completed_laps
    );
    if frame.total_laps > 0 {
        base.push_str(&format!(" de {}", frame.total_laps));
    }
    base.push_str(&format!(". Combustible {:.1} litros.", frame.fuel_liters));
    if let Some(safe) = state.strategy.laps_of_fuel_safe {
        base.push_str(&format!(" Autonomía segura {safe:.1} vueltas."));
    }
    base
}

pub fn build_corner_time_loss_reply(
    comparison: &LapComparisonResult,
    is_explicit_ref: bool,
) -> String {
    let Some(corner) = comparison.corners.first() else {
        return if is_explicit_ref {
            "No detecté curvas con pérdida clara respecto a la referencia.".to_string()
        } else {
            "No detecté curvas con pérdida clara respecto a tu mejor vuelta.".to_string()
        };
    };

    if corner.time_loss_ms <= 10.0 {
        return if is_explicit_ref {
            "Ritmo limpio: no hay pérdidas significativas por curva frente a la referencia.".to_string()
        } else {
            "Ritmo limpio: no hay pérdidas significativas por curva respecto a tu mejor vuelta."
                .to_string()
        };
    }

    let loss_s = corner.time_loss_ms / 1000.0;
    let apex_note = if corner.min_speed_diff_kmh <= -2.0 {
        format!(
            " y pasaste {:.0} km/h más lento en el vértice",
            corner.min_speed_diff_kmh.abs()
        )
    } else {
        String::new()
    };

    if let Some(bd) = corner.brake_diff_m {
        if bd <= -1.0 {
            let meters = bd.abs().round() as i32;
            return format!(
                "Pierdes más tiempo en {} (+{loss_s:.2} s): te pasaste {meters} metros de frenada{apex_note}.",
                corner.label
            );
        }
        if bd >= 1.0 {
            let meters = bd.round() as i32;
            let ref_phrase = if is_explicit_ref {
                "que la referencia"
            } else {
                "de tu mejor vuelta"
            };
            return format!(
                "Pierdes más tiempo en {} (+{loss_s:.2} s): frenaste {meters} metros antes {ref_phrase}{apex_note}.",
                corner.label
            );
        }
    }

    if corner.min_speed_diff_kmh <= -2.0 {
        return format!(
            "Pierdes más tiempo en {} (+{loss_s:.2} s): pasaste {:.0} km/h más lento en el vértice.",
            corner.label,
            corner.min_speed_diff_kmh.abs()
        );
    }

    let diag = corner.diagnosis.trim();
    if diag.is_empty() {
        format!("Pierdes más tiempo en {} (+{loss_s:.2} s).", corner.label)
    } else {
        let suffix = if diag.ends_with('.') { "" } else { "." };
        format!(
            "Pierdes más tiempo en {} (+{loss_s:.2} s): {diag}{suffix}",
            corner.label
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::models::{
        CompatibilityReport, CornerLossInsight, HandlingBalance, PitStopPlan, SetupCompatibility,
        TheoreticalBestSummary,
    };

    fn sample_comparison(corners: Vec<CornerLossInsight>) -> LapComparisonResult {
        LapComparisonResult {
            target_label: "Vuelta 2".into(),
            ref_label: "Mejor propia (Vta 1)".into(),
            target_lap_ms: 92_400,
            ref_lap_ms: 92_000,
            total_delta_ms: 400,
            track_length_m: 4800.0,
            compatibility: CompatibilityReport {
                status: SetupCompatibility::ExactSetupMatch,
                headline: "OK".into(),
                notices: Vec::new(),
            },
            bins: Vec::new(),
            track_ribbon: Vec::new(),
            corners,
            segments: Vec::new(),
            theoretical_best: TheoreticalBestSummary::default(),
            understeer_pct: 0.0,
            oversteer_pct: 0.0,
            neutral_pct: 100.0,
        }
    }

    fn sample_corner(
        label: &str,
        time_loss_ms: f32,
        brake_diff_m: Option<f32>,
        min_speed_diff_kmh: f32,
        diagnosis: &str,
    ) -> CornerLossInsight {
        CornerLossInsight {
            corner_index: 1,
            label: label.into(),
            direction: "derecha".into(),
            start_m: 300.0,
            apex_m: 380.0,
            end_m: 460.0,
            time_loss_ms,
            brake_before_apex_target_m: Some(100.0),
            brake_before_apex_ref_m: Some(115.0),
            brake_diff_m,
            min_speed_target_kmh: 95.0,
            min_speed_ref_kmh: 100.0,
            min_speed_diff_kmh,
            throttle_diff_m: None,
            handling_issue: HandlingBalance::Neutral,
            handling_severity_pct: 0,
            diagnosis: diagnosis.into(),
        }
    }

    #[test]
    fn corner_time_loss_reply_reports_braking_overshoot_with_exact_phrase() {
        let cmp = sample_comparison(vec![sample_corner("Curva 3", 340.0, Some(-15.0), -1.0, "")]);
        let reply = build_corner_time_loss_reply(&cmp, false);
        assert!(reply.contains("Curva 3"));
        assert!(reply.contains("+0.34 s"));
        assert!(reply.contains("te pasaste 15 metros de frenada"));
    }

    #[test]
    fn corner_time_loss_reply_reports_early_braking_and_apex_speed() {
        let cmp = sample_comparison(vec![sample_corner("Curva 1", 420.0, Some(12.0), -5.0, "")]);
        let reply_own = build_corner_time_loss_reply(&cmp, false);
        assert!(reply_own.contains("Curva 1"));
        assert!(reply_own.contains("frenaste 12 metros antes de tu mejor vuelta"));
        assert!(reply_own.contains("5 km/h más lento en el vértice"));

        let reply_ref = build_corner_time_loss_reply(&cmp, true);
        assert!(reply_ref.contains("frenaste 12 metros antes que la referencia"));
    }

    #[test]
    fn corner_time_loss_reply_handles_clean_pace_and_diagnosis_fallback() {
        let empty = sample_comparison(Vec::new());
        assert!(build_corner_time_loss_reply(&empty, false).contains("mejor vuelta"));

        let clean = sample_comparison(vec![sample_corner("Curva 2", 8.0, Some(-10.0), 0.0, "")]);
        assert!(build_corner_time_loss_reply(&clean, true).contains("Ritmo limpio"));

        let diag = sample_comparison(vec![sample_corner(
            "Curva 4",
            250.0,
            None,
            -0.5,
            "subviraje detectado en apoyo.",
        )]);
        let reply = build_corner_time_loss_reply(&diag, false);
        assert!(reply.contains("Curva 4"));
        assert!(reply.contains("subviraje detectado en apoyo."));
    }

    #[test]
    fn pit_status_reply_reflects_execution_mode() {
        let mut state = EngineerStateSnapshot {
            connection_state: ConnectionState::Connected,
            source_mode: crate::core::models::SourceMode::Live,
            simulator_source: "assetto_corsa".into(),
            capabilities: crate::core::models::SimulatorCapabilitiesSnapshot {
                simulator_name: "Assetto Corsa".into(),
                supports_live_telemetry: true,
                supports_tyre_temps: true,
                supports_tyre_wear: true,
                supports_compound_list: true,
                supports_pitstop_write: true,
                pitstop_limitation_note: String::new(),
            },
            telemetry: None,
            pace: Default::default(),
            strategy: Default::default(),
            pit_stop: PitStopPlan {
                status: PitStopStatus::Confirmed,
                execution_mode: PitExecutionMode::QuickPitsExperimental,
                compound: Some("Soft".into()),
                fuel_to_add_liters: 25.0,
                target_lap: Some(8),
                ..Default::default()
            },
            voice: crate::core::models::VoiceStatus {
                stt_available: true,
                stt_backend: "sapi".into(),
                stt_model: "es".into(),
                tts_available: true,
                tts_backend: "sapi".into(),
                is_listening: false,
                is_speaking: false,
                is_muted: false,
                ptt_hotkey: "F8".into(),
                ptt_controller_label: None,
                input_level_pct: 0,
                active_input_device: None,
                last_error: None,
            },
            radio_log: Vec::new(),
            available_compounds: Vec::new(),
            compounds_source: DataQuality::Unavailable,
            live_corner_feedback: None,
        };
        let quick = build_pit_status_reply(&state);
        assert!(quick.contains("Quick Pits"));
        assert!(!quick.contains("Asistido Seguro"));

        state.pit_stop.execution_mode = PitExecutionMode::AssistedSafe;
        let assisted = build_pit_status_reply(&state);
        assert!(assisted.contains("Modo Asistido Seguro."));
    }
}
