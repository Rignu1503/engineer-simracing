//! Context-aware Spanish race-radio reply builder strictly grounded in verified state snapshots,
//! honoring `radio_brevity` (`race_concise` vs `detailed`) and editable `dialogues_es.json` variants.

use crate::ai::dialogue_catalog::{DialogueCatalog, DialogueContext, RadioBrevity};
use crate::core::models::{
    ConnectionState, DataQuality, EngineerStateSnapshot, LapComparisonResult, PaceTrend,
    PitExecutionMode, PitStopStatus, SessionType, StrategyStatus,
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

pub fn dialogue_context_from_snapshot(
    state: &EngineerStateSnapshot,
    brevity: RadioBrevity,
) -> DialogueContext {
    let (position, session_type) = state
        .telemetry
        .as_ref()
        .map(|t| (t.position, t.session_type))
        .unwrap_or((0, SessionType::Unknown));
    DialogueContext {
        brevity,
        position,
        session_type,
    }
}

pub fn build_query_reply(intent: IntentType, state: &EngineerStateSnapshot) -> String {
    let default_catalog = DialogueCatalog::in_memory();
    build_contextual_query_reply(intent, state, &default_catalog, RadioBrevity::Detailed)
}

pub fn build_contextual_query_reply(
    intent: IntentType,
    state: &EngineerStateSnapshot,
    catalog: &DialogueCatalog,
    brevity: RadioBrevity,
) -> String {
    let ctx = dialogue_context_from_snapshot(state, brevity);
    match intent {
        IntentType::FuelRemaining => build_fuel_reply(state, catalog, ctx),
        IntentType::LapsRemaining => build_laps_reply(state, catalog, ctx),
        IntentType::SessionRemaining => build_session_remaining_reply(state, ctx),
        IntentType::GapStatus => build_gap_reply(state, ctx),
        IntentType::PitRecommendation => build_pit_recommendation_reply(state, catalog, ctx),
        IntentType::PaceAnalysis => build_pace_reply(state, catalog, ctx),
        IntentType::TyreStatus => build_tyre_reply(state, ctx),
        IntentType::TyrePressuresStatus => build_tyre_pressures_reply(state, catalog, ctx),
        IntentType::TrackConditionsStatus => build_track_conditions_reply(state, catalog, ctx),
        IntentType::PitPlanStatus => build_pit_status_reply(state),
        IntentType::SessionSummary => build_summary_reply(state, ctx),
        IntentType::CarLiveStatus => build_car_live_reply(state),
        IntentType::PositionStatus => build_position_reply(state, catalog, ctx),
        IntentType::LapTimeStatus => build_lap_time_reply(state, ctx),
        IntentType::OptimalStrategyQuery => build_optimal_strategy_reply(state, catalog, ctx),
        IntentType::FuelSaveQuery => build_fuel_save_reply(state, catalog, ctx),
        IntentType::TyreStintLifeQuery => build_tyre_stint_life_reply(state, catalog, ctx),
        IntentType::CornerTimeLoss => {
            "Necesito una vuelta limpia completada con trazada para comparar en qué curva pierdes tiempo."
                .to_string()
        }
        IntentType::SegmentTimeLoss => {
            "Necesito una vuelta limpia completada con trazada para analizar en qué segmento pierdes más."
                .to_string()
        }
        _ => "No entendí la consulta. Pregunta por combustible, vueltas, presiones, temperatura de pista y grip, ritmo, en qué curva o segmento pierdes tiempo, mejor teórico, o pide preparar una parada.".to_string(),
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
        "Vas a {:.0} km/h en {} a {} rpm.",
        frame.speed_kmh,
        gear_label(frame.gear),
        frame.rpms
    )
}

fn build_position_reply(
    state: &EngineerStateSnapshot,
    catalog: &DialogueCatalog,
    ctx: DialogueContext,
) -> String {
    let Some(frame) = state.telemetry.as_ref() else {
        return "Sin conexión con el simulador.".to_string();
    };
    let lap_str = (frame.completed_laps + 1).to_string();
    let total_suffix = if frame.total_laps > 0 {
        format!(" de {}", frame.total_laps)
    } else {
        String::new()
    };
    if frame.position <= 0 {
        return format!(
            "El simulador no reporta posición en esta sesión, vuelta {lap_str}{total_suffix}."
        );
    }
    let pos_str = frame.position.to_string();
    catalog.render(
        "position_status",
        ctx,
        &[
            ("pos", &pos_str),
            ("lap", &lap_str),
            ("total_suffix", &total_suffix),
        ],
        "Vas en posición {pos}, vuelta {lap}{total_suffix}.",
    )
}

fn build_session_remaining_reply(state: &EngineerStateSnapshot, ctx: DialogueContext) -> String {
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
        let mut reply = if ctx.brevity == RadioBrevity::RaceConcise {
            format!("Quedan {mins}:{rem_s:02}{extra}.")
        } else {
            format!("Quedan {mins} minutos y {rem_s:02} segundos para el final{extra}.")
        };
        if let Some(est_laps) = state.strategy.laps_remaining_est {
            reply.push_str(&format!(" Unas {est_laps:.1} vueltas estimadas."));
        }
        return reply;
    }

    if frame.total_laps > 0 {
        let remaining = (frame.total_laps - frame.completed_laps).max(0);
        return if ctx.brevity == RadioBrevity::RaceConcise {
            format!("Faltan {remaining} vueltas (vta {} de {}).", (frame.completed_laps + 1).min(frame.total_laps), frame.total_laps)
        } else {
            format!(
                "Faltan {remaining} vueltas para el final; estás en la vuelta {} de {}.",
                (frame.completed_laps + 1).min(frame.total_laps),
                frame.total_laps
            )
        };
    }

    format!(
        "Sesión abierta sin límite fijo. Llevas {} vueltas completadas.",
        frame.completed_laps
    )
}

fn build_gap_reply(state: &EngineerStateSnapshot, ctx: DialogueContext) -> String {
    let Some(frame) = state.telemetry.as_ref() else {
        return "Sin conexión con el simulador.".to_string();
    };
    if frame.position == 1 {
        return format!("Lideras la sesión en P1, vuelta {}.", frame.completed_laps + 1);
    }
    if frame.position > 1 {
        return if ctx.brevity == RadioBrevity::RaceConcise {
            format!(
                "Vas P{}, vuelta {}. AC1 Shared Memory no reporta el intervalo en segundos con el líder.",
                frame.position,
                frame.completed_laps + 1
            )
        } else {
            format!(
                "Vas en P{}, vuelta {}. Shared Memory estándar de Assetto Corsa no expone el intervalo exacto en segundos con el líder.",
                frame.position,
                frame.completed_laps + 1
            )
        };
    }
    "Assetto Corsa no reporta tabla de posiciones ni intervalos con rivales en este tipo de sesión."
        .to_string()
}

fn build_lap_time_reply(state: &EngineerStateSnapshot, ctx: DialogueContext) -> String {
    let Some(frame) = state.telemetry.as_ref() else {
        return "Sin conexión con el simulador.".to_string();
    };
    if ctx.brevity == RadioBrevity::RaceConcise {
        format!(
            "Última {}, mejor {}.",
            format_lap_time(Some(frame.last_lap_ms)),
            format_lap_time(Some(frame.best_lap_ms))
        )
    } else {
        format!(
            "Vuelta actual {}, última {}, mejor {}.",
            format_lap_time(Some(frame.current_lap_ms)),
            format_lap_time(Some(frame.last_lap_ms)),
            format_lap_time(Some(frame.best_lap_ms))
        )
    }
}

fn build_fuel_reply(
    state: &EngineerStateSnapshot,
    catalog: &DialogueCatalog,
    ctx: DialogueContext,
) -> String {
    let Some(frame) = state.telemetry.as_ref() else {
        return "Sin conexión con el simulador. No tengo lectura de combustible.".to_string();
    };
    let metrics = &state.strategy.fuel_metrics;
    let fuel_str = format!("{:.1}", frame.fuel_liters);
    let max_str = format!("{:.0}", frame.max_fuel_liters);

    let Some(avg) = metrics.avg_per_lap_liters else {
        return format!(
            "Llevas {fuel_str} litros de {max_str}. Aún no tengo vueltas limpias para calcular consumo por vuelta."
        );
    };
    let avg_str = format!("{avg:.2}");
    let note = if metrics.quality == DataQuality::ManualProfile {
        " (perfil manual)"
    } else {
        ""
    };
    let safe_str = state
        .strategy
        .laps_of_fuel_safe
        .map(|s| format!("{s:.1}"))
        .unwrap_or_else(|| "N/D".to_string());

    catalog.render(
        "fuel_with_burn",
        ctx,
        &[
            ("fuel", &fuel_str),
            ("max_fuel", &max_str),
            ("avg_burn", &avg_str),
            ("burn_note", note),
            ("laps_safe", &safe_str),
        ],
        "Llevas {fuel} litros de {max_fuel}. Consumo medio {avg_burn} L/vta{burn_note}. Autonomía segura: {laps_safe} vueltas.",
    )
}

fn build_laps_reply(
    state: &EngineerStateSnapshot,
    catalog: &DialogueCatalog,
    ctx: DialogueContext,
) -> String {
    let Some(frame) = state.telemetry.as_ref() else {
        return "Sin conexión con el simulador.".to_string();
    };
    if state.strategy.status != StrategyStatus::Ok {
        return format!(
            "Tienes {:.1} litros, pero aún no tengo vueltas limpias de consumo para estimar autonomía.",
            frame.fuel_liters
        );
    }
    let raw_str = format!("{:.1}", state.strategy.laps_of_fuel_raw.unwrap_or(0.0));
    let safe_str = format!("{:.1}", state.strategy.laps_of_fuel_safe.unwrap_or(0.0));
    let margin_str = format!("{:.1}", state.strategy.safety_margin_laps);
    let race_rem = state
        .strategy
        .laps_remaining_est
        .map(|r| format!(" Quedan {r:.0} vueltas de carrera."))
        .unwrap_or_default();

    catalog.render(
        "laps_remaining",
        ctx,
        &[
            ("laps_raw", &raw_str),
            ("laps_safe", &safe_str),
            ("margin", &margin_str),
            ("race_rem", &race_rem),
        ],
        "Puedes hacer {laps_raw} vueltas al límite, o {laps_safe} manteniendo {margin} de margen.{race_rem}",
    )
}

fn build_pit_recommendation_reply(
    state: &EngineerStateSnapshot,
    catalog: &DialogueCatalog,
    ctx: DialogueContext,
) -> String {
    if state.telemetry.is_none() {
        return "Sin telemetría activa para recomendar una parada.".to_string();
    }
    if state.strategy.status != StrategyStatus::Ok {
        return "Todavía no tengo vueltas válidas de consumo para recomendarte una vuelta de parada."
            .to_string();
    }
    if let Some(delta) = state.strategy.fuel_delta_liters {
        if delta >= 0.0 {
            let delta_str = format!("{delta:.1}");
            if let (Some(ws), Some(we)) =
                (state.strategy.pit_window_start, state.strategy.pit_window_end)
            {
                return format!(
                    "Vas cubierto de combustible (+{delta_str} L), pero la ventana obligatoria es entre vueltas {ws} y {we}."
                );
            }
            return catalog.render(
                "pit_rec_covered",
                ctx,
                &[("delta", &delta_str)],
                "No necesitas parar por combustible; tienes un margen de {delta} litros.",
            );
        }
    }
    let add_str = format!(
        "{:.1}",
        state.strategy.recommended_fuel_to_add_liters.unwrap_or(0.0)
    );
    if let Some(ref fs) = state
        .strategy
        .tactical_advice
        .as_ref()
        .and_then(|t| t.fuel_save.clone())
        .filter(|f| f.is_viable)
    {
        return fs.summary.clone();
    }
    if let Some(lap) = state.strategy.recommended_pit_lap {
        let lap_str = lap.to_string();
        let comp_suffix = state
            .strategy
            .tactical_advice
            .as_ref()
            .and_then(|t| t.next_stop_compound.as_deref())
            .map(|c| format!(" y montar {c}"))
            .unwrap_or_default();
        let base = catalog.render(
            "pit_rec_stop",
            ctx,
            &[("lap", &lap_str), ("add_l", &add_str)],
            "Recomiendo entrar en la vuelta {lap} y añadir {add_l} litros.",
        );
        if comp_suffix.is_empty() {
            base
        } else {
            format!("{} Próximo compuesto sugerido: {}.", base, comp_suffix.trim_start_matches(" y montar "))
        }
    } else {
        format!("Necesitarás añadir {add_str} litros para terminar con margen.")
    }
}

fn build_pace_reply(
    state: &EngineerStateSnapshot,
    catalog: &DialogueCatalog,
    ctx: DialogueContext,
) -> String {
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
            "Última vuelta {last_str}, mejor {best_str}. Necesito tres vueltas limpias para evaluar tendencia."
        );
    }
    let sign = if delta_ms >= 0.0 { "+" } else { "" };
    let delta_str = format!("{sign}{:.2}", delta_ms / 1000.0);
    let trend_label = match pace.trend {
        PaceTrend::Improving => "mejorando",
        PaceTrend::Degrading => "cayendo",
        _ => "estable",
    };
    catalog.render(
        "pace_trend",
        ctx,
        &[
            ("last", &last_str),
            ("best", &best_str),
            ("trend", trend_label),
            ("delta", &delta_str),
        ],
        "Última vuelta {last}, ritmo {trend} ({delta} s). Tu mejor vuelta es {best}.",
    )
}

fn build_tyre_reply(state: &EngineerStateSnapshot, ctx: DialogueContext) -> String {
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
        parts.push("Temperaturas no disponibles.".to_string());
    }
    if tyres.wear_quality == DataQuality::Live {
        let fl = tyres.wear_pct.fl.unwrap_or(0.0);
        let fr = tyres.wear_pct.fr.unwrap_or(0.0);
        let rl = tyres.wear_pct.rl.unwrap_or(0.0);
        let rr = tyres.wear_pct.rr.unwrap_or(0.0);
        parts.push(format!("Desgaste {fl:.0}/{fr:.0}/{rl:.0}/{rr:.0}%."));
    } else if ctx.brevity == RadioBrevity::Detailed {
        parts.push("El simulador no reporta desgaste de neumáticos aquí.".to_string());
    }
    parts.join(" ")
}

fn build_tyre_pressures_reply(
    state: &EngineerStateSnapshot,
    catalog: &DialogueCatalog,
    ctx: DialogueContext,
) -> String {
    let Some(frame) = state.telemetry.as_ref() else {
        return "Sin conexión con el simulador para leer presiones.".to_string();
    };
    let p = &frame.tyres.pressure_psi;
    if p.fl.is_none() && p.fr.is_none() && p.rl.is_none() && p.rr.is_none() {
        return "El simulador no reporta presiones de neumáticos en este momento.".to_string();
    }
    let fl = p.fl.unwrap_or(0.0);
    let fr = p.fr.unwrap_or(0.0);
    let rl = p.rl.unwrap_or(0.0);
    let rr = p.rr.unwrap_or(0.0);

    let comp = if frame.tyres.compound.trim().is_empty() {
        "actuales"
    } else {
        frame.tyres.compound.as_str()
    };

    let diff_front = (fl - fr).abs();
    let diff_rear = (rl - rr).abs();
    let note = if diff_front >= 0.8 || diff_rear >= 0.8 {
        " Hay asimetría izquierda-derecha mayor a 0.8 PSI."
    } else {
        ""
    };

    let fl_s = format!("{fl:.1}");
    let fr_s = format!("{fr:.1}");
    let rl_s = format!("{rl:.1}");
    let rr_s = format!("{rr:.1}");

    catalog.render(
        "tyre_pressures",
        ctx,
        &[
            ("compound", comp),
            ("fl", &fl_s),
            ("fr", &fr_s),
            ("rl", &rl_s),
            ("rr", &rr_s),
            ("note", note),
        ],
        "Presiones ({compound}): delante {fl}/{fr}, detrás {rl}/{rr} PSI.{note}",
    )
}

fn build_track_conditions_reply(
    state: &EngineerStateSnapshot,
    catalog: &DialogueCatalog,
    ctx: DialogueContext,
) -> String {
    let Some(frame) = state.telemetry.as_ref() else {
        return "Sin conexión con el simulador para leer condiciones de pista.".to_string();
    };
    let env = &frame.environment;
    let road_s = env
        .road_temp_c
        .map(|v| format!("{v:.1}"))
        .unwrap_or_else(|| "N/D".to_string());
    let air_s = env
        .air_temp_c
        .map(|v| format!("{v:.1}"))
        .unwrap_or_else(|| "N/D".to_string());
    let grip_s = env
        .surface_grip
        .map(|v| format!("{:.1}", v * 100.0))
        .unwrap_or_else(|| "N/D".to_string());

    let wind_short = env
        .wind_speed_kmh
        .filter(|&w| w >= 1.0)
        .map(|w| format!(" Viento {w:.0} km/h."))
        .unwrap_or_default();
    let wind_detail = match (env.wind_speed_kmh, env.wind_direction_deg) {
        (Some(w), Some(deg)) if w >= 0.5 => format!(" Viento de {w:.1} km/h ({deg:.0}°)."),
        (Some(w), None) if w >= 0.5 => format!(" Viento de {w:.1} km/h."),
        _ => " Sin viento significativo.".to_string(),
    };

    catalog.render(
        "track_conditions",
        ctx,
        &[
            ("road_temp", &road_s),
            ("air_temp", &air_s),
            ("grip", &grip_s),
            ("wind_short", &wind_short),
            ("wind_detail", &wind_detail),
        ],
        "Pista {road_temp} °C, aire {air_temp} °C, grip {grip}%.{wind_short}",
    )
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

fn build_optimal_strategy_reply(
    state: &EngineerStateSnapshot,
    catalog: &DialogueCatalog,
    ctx: DialogueContext,
) -> String {
    render_optimal_plans_reply(&state.strategy.optimized_plans, &state.strategy.strategy_options, catalog, ctx)
}

pub fn render_optimal_plans_reply(
    plans: &[crate::core::models::OptimizedStrategyPlan],
    fallback_opts: &[crate::core::models::StrategyOption],
    catalog: &DialogueCatalog,
    ctx: DialogueContext,
) -> String {
    let feasible: Vec<_> = plans.iter().filter(|p| p.is_feasible).collect();
    if let Some(best) = feasible.first() {
        let pit_summary = if best.pit_laps.is_empty() {
            format!(" Salida con {:.1} L sin parar.", best.starting_fuel_liters)
        } else {
            let laps = best
                .pit_laps
                .iter()
                .map(|l| format!("V{l}"))
                .collect::<Vec<_>>()
                .join(", ");
            let adds = best
                .fuel_to_add_per_stop_liters
                .iter()
                .map(|a| format!("+{a:.1} L"))
                .collect::<Vec<_>>()
                .join("/");
            format!(" Box en {laps} ({adds}), salida {:.1} L.", best.starting_fuel_liters)
        };
        let runner_up = feasible
            .get(1)
            .and_then(|second| {
                let d_ms = second.delta_vs_best_ms?;
                Some(format!(
                    " Segunda opción: {} (+{:.1} s).",
                    second.label,
                    d_ms as f64 / 1000.0
                ))
            })
            .unwrap_or_default();

        return catalog.render(
            "optimal_strategy",
            ctx,
            &[
                ("best_label", &best.label),
                ("pit_summary", &pit_summary),
                ("runner_up", &runner_up),
            ],
            "La estrategia óptima es {best_label}.{pit_summary}{runner_up}",
        );
    }

    if let Some(opt) = fallback_opts.iter().find(|o| o.is_feasible) {
        return format!("Mejor opción por combustible: {}. {}", opt.label, opt.rationale);
    }

    "Aún no tengo suficientes vueltas limpias para calcular el ranking de estrategias por tiempo total."
        .to_string()
}

fn build_fuel_save_reply(
    state: &EngineerStateSnapshot,
    catalog: &DialogueCatalog,
    ctx: DialogueContext,
) -> String {
    if state.telemetry.is_none() {
        return "Sin conexión con el simulador para evaluar ahorro de combustible en vivo.".to_string();
    }
    if state.strategy.status != StrategyStatus::Ok {
        return "Necesito al menos una vuelta limpia para calcular tu consumo y objetivo de ahorro.".to_string();
    }
    if let Some(ref fs) = state
        .strategy
        .tactical_advice
        .as_ref()
        .and_then(|t| t.fuel_save.clone())
        .filter(|f| f.is_viable)
    {
        let deficit_s = format!("{:.2}", fs.deficit_liters);
        let save_s = format!("{:.2}", fs.save_per_lap_liters);
        let target_s = format!("{:.2}", fs.target_burn_per_lap_liters);
        let laps_s = fs.laps_to_save.to_string();
        let gain_s = format!("{:.0}", fs.estimated_time_saved_s);
        return catalog.render(
            "fuel_save_viable",
            ctx,
            &[
                ("deficit_l", &deficit_s),
                ("save_l", &save_s),
                ("target_l", &target_s),
                ("laps", &laps_s),
                ("gain_s", &gain_s),
            ],
            "Ahorra {save_l} L/vta (objetivo {target_l} L/vta por {laps} vtas) y evitas parada (+{gain_s} s).",
        );
    }
    if let Some(delta) = state.strategy.fuel_delta_liters {
        if delta >= 0.0 {
            return format!(
                "Ya estás cubierto de combustible (+{delta:.1} L); no necesitas hacer lift and coast."
            );
        }
        return format!(
            "Faltan {:.1} litros: el déficit es demasiado alto para evitar la parada solo con ahorro; conviene parar en boxes.",
            delta.abs()
        );
    }
    "Sesión abierta sin distancia fija para calcular ahorro hacia meta.".to_string()
}

fn build_tyre_stint_life_reply(
    state: &EngineerStateSnapshot,
    catalog: &DialogueCatalog,
    ctx: DialogueContext,
) -> String {
    let Some(frame) = state.telemetry.as_ref() else {
        return "Sin conexión con el simulador para medir desgaste por rueda.".to_string();
    };
    if let Some(ref tac) = state.strategy.tactical_advice {
        if let (Some(ref wheel), Some(life_pct)) = (&tac.limiting_wheel, tac.limiting_wheel_life_pct)
        {
            let life_s = format!("{life_pct:.0}");
            if let Some(laps_left) = tac.estimated_tyre_laps_left {
                let laps_s = format!("{laps_left:.0}");
                let drift_note = tac
                    .wear_drift_warning
                    .as_ref()
                    .map(|w| format!(" {w}"))
                    .unwrap_or_default();
                return catalog.render(
                    "tyre_stint_life",
                    ctx,
                    &[
                        ("wheel", wheel),
                        ("life_pct", &life_s),
                        ("laps_left", &laps_s),
                        ("drift_note", &drift_note),
                    ],
                    "Rueda limitante {wheel} al {life_pct}%: quedan ~{laps_left} vueltas seguras.{drift_note}",
                );
            }
            return format!(
                "La rueda que más sufre es {wheel} al {life_s}% de vida, pero necesito más vueltas en este compuesto para proyectar su caída."
            );
        }
    }
    let _ = frame;
    "El simulador aún no reporta desgaste suficiente por rueda para estimar la vida del stint."
        .to_string()
}

fn build_summary_reply(state: &EngineerStateSnapshot, ctx: DialogueContext) -> String {
    if state.connection_state == ConnectionState::Disconnected {
        return "Sin conexión con Assetto Corsa. Entra a pista para recibir telemetría en vivo."
            .to_string();
    }
    let Some(frame) = state.telemetry.as_ref() else {
        return "Sin conexión con Assetto Corsa.".to_string();
    };
    let mut base = if frame.position == 1 && ctx.is_race() {
        format!("Liderando P1, vuelta {}", frame.completed_laps + 1)
    } else {
        format!("Posición {}, vuelta {}", frame.position, frame.completed_laps + 1)
    };
    if frame.total_laps > 0 {
        base.push_str(&format!(" de {}", frame.total_laps));
    }
    base.push_str(&format!(". Combustible {:.1} L.", frame.fuel_liters));
    if let Some(safe) = state.strategy.laps_of_fuel_safe {
        base.push_str(&format!(" Autonomía segura {safe:.1} vueltas."));
    }
    if ctx.brevity == RadioBrevity::Detailed {
        if let Some(road) = frame.environment.road_temp_c {
            base.push_str(&format!(" Pista a {road:.1} °C."));
        }
    }
    base
}

pub fn build_segment_time_loss_reply(
    comparison: &LapComparisonResult,
    catalog: &DialogueCatalog,
    ctx: DialogueContext,
) -> String {
    let worst = comparison
        .segments
        .iter()
        .max_by(|a, b| a.delta_ms.total_cmp(&b.delta_ms));

    let Some(seg) = worst else {
        return "No hay segmentos suficientes en la trazada para comparar sectores.".to_string();
    };

    if seg.delta_ms <= 12.0 {
        return format!(
            "Ritmo muy sólido por sectores: ningún segmento pierde tiempo relevante frente a {}.",
            comparison.ref_label
        );
    }

    let loss_s = format!("{:.2}", seg.delta_ms / 1000.0);
    let corner_tag = seg
        .corner_label
        .as_deref()
        .filter(|s| !s.trim().is_empty())
        .map(|c| format!(" ({c})"))
        .unwrap_or_default();

    let min_diff = seg.target_min_speed_kmh - seg.ref_min_speed_kmh;
    let exit_diff = seg.target_exit_speed_kmh - seg.ref_exit_speed_kmh;
    let speed_note = if exit_diff <= -3.0 {
        format!(" Sales {:.0} km/h más lento a recta.", exit_diff.abs())
    } else if min_diff <= -3.0 {
        format!(" Paso mínimo {:.0} km/h menor.", min_diff.abs())
    } else {
        String::new()
    };

    catalog.render(
        "segment_time_loss",
        ctx,
        &[
            ("segment", &seg.label),
            ("corner_tag", &corner_tag),
            ("loss_s", &loss_s),
            ("ref_label", &comparison.ref_label),
            ("speed_note", &speed_note),
        ],
        "Pierdes más en {segment}{corner_tag} (+{loss_s} s).{speed_note}",
    )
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
        CompatibilityReport, CornerLossInsight, EnvironmentTelemetry, HandlingBalance,
        PitStopPlan, SetupCompatibility, TelemetryFrame, TheoreticalBestSummary,
        TrackSegmentAnalysis, TyreTelemetry, WheelQuad,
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
            segments: vec![TrackSegmentAnalysis {
                segment_index: 2,
                label: "Segmento 2".into(),
                corner_index: Some(3),
                corner_label: Some("Curva 3".into()),
                direction: Some("DER".into()),
                start_m: 300.0,
                end_m: 650.0,
                anchor_m: 420.0,
                target_time_ms: 8420,
                ref_time_ms: 8050,
                delta_ms: 370.0,
                target_entry_speed_kmh: 210.0,
                ref_entry_speed_kmh: 212.0,
                target_min_speed_kmh: 88.0,
                ref_min_speed_kmh: 94.0,
                target_exit_speed_kmh: 145.0,
                ref_exit_speed_kmh: 152.0,
                best_lap_number: Some(1),
            }],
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
    fn builds_pressures_track_conditions_and_segment_loss_replies() {
        let cat = DialogueCatalog::in_memory();
        let cmp = sample_comparison(Vec::new());
        let seg_reply = build_segment_time_loss_reply(
            &cmp,
            &cat,
            DialogueContext {
                brevity: RadioBrevity::RaceConcise,
                position: 2,
                session_type: SessionType::Race,
            },
        );
        assert!(seg_reply.contains("Segmento 2"));
        assert!(seg_reply.contains("0.37"));

        let mut frame = TelemetryFrame {
            timestamp_ms: 1000,
            packet_id: 1,
            source_mode: crate::core::models::SourceMode::Live,
            simulator_name: "AC1".into(),
            sim_status: crate::core::models::SimStatus::Live,
            session_type: SessionType::Race,
            car_model: "gt3".into(),
            track_name: "monza".into(),
            track_config: String::new(),
            driver_name: "FDA".into(),
            speed_kmh: 210.0,
            rpms: 7200,
            max_rpm: 8500,
            gear: 5,
            gas: 1.0,
            brake: 0.0,
            fuel_liters: 40.0,
            max_fuel_liters: 100.0,
            completed_laps: 3,
            total_laps: 15,
            is_timed_race: false,
            has_extra_lap: false,
            session_time_left_s: 0.0,
            position: 1,
            current_lap_ms: 40_000,
            last_lap_ms: 108_000,
            best_lap_ms: 107_500,
            normalized_spline_pos: 0.5,
            is_in_pit: false,
            is_in_pit_lane: false,
            pit_window_start: 0,
            pit_window_end: 0,
            mandatory_pit_done: false,
            flag: crate::core::models::RaceFlag::None,
            tyres: TyreTelemetry::default(),
            environment: EnvironmentTelemetry {
                air_temp_c: Some(24.0),
                road_temp_c: Some(33.5),
                surface_grip: Some(0.985),
                wind_speed_kmh: Some(9.0),
                wind_direction_deg: Some(120.0),
            },
            steer_angle: 0.0,
            acc_g_lat: 0.0,
            acc_g_lon: 0.0,
            wheel_slip: WheelQuad::default(),
            car_pos_x: 0.0,
            car_pos_y: 0.0,
            car_pos_z: 0.0,
            track_length_m: 5793.0,
        };
        frame.tyres.compound = "Medium".into();
        frame.tyres.pressure_psi = WheelQuad {
            fl: Some(27.3),
            fr: Some(27.5),
            rl: Some(26.8),
            rr: Some(26.9),
        };

        let state = EngineerStateSnapshot {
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
            telemetry: Some(frame),
            pace: Default::default(),
            strategy: Default::default(),
            pit_stop: PitStopPlan::default(),
            voice: crate::core::models::VoiceStatus {
                stt_available: true,
                stt_backend: "sapi".into(),
                stt_model: "es".into(),
                tts_available: true,
                tts_backend: "sapi".into(),
                ptt_hotkey: "F8".into(),
                ..Default::default()
            },
            radio_log: Vec::new(),
            available_compounds: Vec::new(),
            compounds_source: DataQuality::Unavailable,
            live_corner_feedback: None,
        };

        let p_reply = build_contextual_query_reply(
            IntentType::TyrePressuresStatus,
            &state,
            &cat,
            RadioBrevity::RaceConcise,
        );
        assert!(p_reply.contains("27.3"));
        assert!(p_reply.contains("PSI"));

        let t_reply = build_contextual_query_reply(
            IntentType::TrackConditionsStatus,
            &state,
            &cat,
            RadioBrevity::Detailed,
        );
        assert!(t_reply.contains("33.5"));
        assert!(t_reply.contains("98.5%"));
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
                ptt_hotkey: "F8".into(),
                ..Default::default()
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
