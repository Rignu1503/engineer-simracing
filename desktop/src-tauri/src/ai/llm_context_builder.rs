//! Grounded JSON telemetry context builder for optional local LLM race-engineering queries.
//! Serializes ONLY verified deterministic values and explicit `null` markers so the LLM
//! never hallucinates unavailable simulator telemetry.

use serde::Serialize;

use crate::ai::dialogue_catalog::RadioBrevity;
use crate::core::models::{
    ConnectionState, DataQuality, EngineerStateSnapshot, WheelQuad,
};

#[derive(Debug, Clone, Default, Serialize)]
pub struct ExtraEngineeringFacts {
    pub active_setup_name: Option<String>,
    pub active_setup_delta_vs_base_s: Option<f32>,
    pub personal_best_lap: Option<String>,
    pub theoretical_best_lap: Option<String>,
    pub driving_potential_s: Option<f32>,
    pub worst_corner_summary: Option<String>,
    pub worst_segment_summary: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct VerifiedTelemetryFacts {
    pub connected: bool,
    pub simulator: String,
    pub car_model: Option<String>,
    pub track_name: Option<String>,
    pub session_type: Option<String>,
    pub position: Option<i32>,
    pub current_lap: Option<i32>,
    pub total_laps: Option<i32>,
    pub session_time_left_s: Option<f32>,
    pub speed_kmh: Option<f32>,
    pub fuel_liters: Option<f32>,
    pub max_fuel_liters: Option<f32>,
    pub avg_fuel_per_lap_liters: Option<f32>,
    pub safe_laps_of_fuel: Option<f32>,
    pub fuel_delta_to_finish_liters: Option<f32>,
    pub recommended_pit_lap: Option<i32>,
    pub recommended_fuel_to_add_liters: Option<f32>,
    pub tyre_compound: Option<String>,
    pub available_compounds: Vec<String>,
    pub tyre_core_temp_c: Option<WheelQuad>,
    pub tyre_pressure_psi: Option<WheelQuad>,
    pub tyre_wear_pct: Option<WheelQuad>,
    pub road_temp_c: Option<f32>,
    pub air_temp_c: Option<f32>,
    pub surface_grip_pct: Option<f32>,
    pub last_lap_time: Option<String>,
    pub session_best_lap_time: Option<String>,
    pub pace_trend: String,
    pub pit_plan_status: String,
    pub pit_plan_compound: Option<String>,
    pub pit_plan_fuel_to_add_liters: f32,
    pub active_setup_name: Option<String>,
    pub active_setup_delta_vs_base_s: Option<f32>,
    pub personal_best_lap: Option<String>,
    pub theoretical_best_lap: Option<String>,
    pub driving_potential_s: Option<f32>,
    pub worst_corner_summary: Option<String>,
    pub worst_segment_summary: Option<String>,
    pub best_strategy_summary: Option<String>,
    pub runner_up_strategy_delta_s: Option<f32>,
    pub fuel_save_advice: Option<String>,
    pub limiting_wheel: Option<String>,
    pub estimated_tyre_laps_left: Option<f32>,
    pub ac1_limitations_note: &'static str,
}

fn fmt_ms(ms: i32) -> Option<String> {
    if ms <= 0 {
        return None;
    }
    let total_s = ms as f64 / 1000.0;
    let mins = (total_s / 60.0).floor() as i32;
    let secs = total_s - f64::from(mins) * 60.0;
    Some(format!("{mins}:{secs:06.3}"))
}

pub fn build_verified_facts(
    state: &EngineerStateSnapshot,
    extra: &ExtraEngineeringFacts,
) -> VerifiedTelemetryFacts {
    let connected = state.connection_state == ConnectionState::Connected;
    let t = state.telemetry.as_ref();

    VerifiedTelemetryFacts {
        connected,
        simulator: state.capabilities.simulator_name.clone(),
        car_model: t.map(|f| f.car_model.clone()).filter(|s| !s.is_empty()),
        track_name: t.map(|f| f.track_name.clone()).filter(|s| !s.is_empty()),
        session_type: t.map(|f| f.session_type.as_str().to_string()),
        position: t.map(|f| f.position).filter(|&p| p > 0),
        current_lap: t.map(|f| f.completed_laps + 1),
        total_laps: t.map(|f| f.total_laps).filter(|&l| l > 0),
        session_time_left_s: t
            .map(|f| f.session_time_left_s)
            .filter(|&s| s > 0.5),
        speed_kmh: t.map(|f| f.speed_kmh),
        fuel_liters: t.map(|f| f.fuel_liters),
        max_fuel_liters: t.map(|f| f.max_fuel_liters).filter(|&m| m > 0.0),
        avg_fuel_per_lap_liters: state.strategy.fuel_metrics.avg_per_lap_liters,
        safe_laps_of_fuel: state.strategy.laps_of_fuel_safe,
        fuel_delta_to_finish_liters: state.strategy.fuel_delta_liters,
        recommended_pit_lap: state.strategy.recommended_pit_lap,
        recommended_fuel_to_add_liters: state.strategy.recommended_fuel_to_add_liters,
        tyre_compound: t
            .map(|f| f.tyres.compound.clone())
            .filter(|s| !s.is_empty()),
        available_compounds: state.available_compounds.clone(),
        tyre_core_temp_c: t.and_then(|f| {
            (f.tyres.temp_quality == DataQuality::Live).then(|| f.tyres.core_temp_c.clone())
        }),
        tyre_pressure_psi: t.and_then(|f| {
            let p = &f.tyres.pressure_psi;
            (p.fl.is_some() || p.fr.is_some()).then(|| p.clone())
        }),
        tyre_wear_pct: t.and_then(|f| {
            (f.tyres.wear_quality == DataQuality::Live).then(|| f.tyres.wear_pct.clone())
        }),
        road_temp_c: t.and_then(|f| f.environment.road_temp_c),
        air_temp_c: t.and_then(|f| f.environment.air_temp_c),
        surface_grip_pct: t
            .and_then(|f| f.environment.surface_grip)
            .map(|g| (g * 1000.0).round() / 10.0),
        last_lap_time: t.and_then(|f| fmt_ms(f.last_lap_ms)),
        session_best_lap_time: t.and_then(|f| fmt_ms(f.best_lap_ms)),
        pace_trend: format!("{:?}", state.pace.trend),
        pit_plan_status: state.pit_stop.status.as_str().to_string(),
        pit_plan_compound: state.pit_stop.compound.clone(),
        pit_plan_fuel_to_add_liters: state.pit_stop.fuel_to_add_liters,
        active_setup_name: extra.active_setup_name.clone(),
        active_setup_delta_vs_base_s: extra.active_setup_delta_vs_base_s,
        personal_best_lap: extra.personal_best_lap.clone(),
        theoretical_best_lap: extra.theoretical_best_lap.clone(),
        driving_potential_s: extra.driving_potential_s,
        worst_corner_summary: extra.worst_corner_summary.clone(),
        worst_segment_summary: extra.worst_segment_summary.clone(),
        best_strategy_summary: state
            .strategy
            .optimized_plans
            .iter()
            .find(|p| p.is_feasible)
            .map(|p| format!("{}: {}", p.label, p.rationale)),
        runner_up_strategy_delta_s: state
            .strategy
            .optimized_plans
            .iter()
            .filter(|p| p.is_feasible)
            .nth(1)
            .and_then(|p| p.delta_vs_best_ms)
            .map(|ms| (ms as f32 / 100.0).round() / 10.0),
        fuel_save_advice: state
            .strategy
            .tactical_advice
            .as_ref()
            .and_then(|ta| ta.fuel_save.as_ref())
            .filter(|fs| fs.is_viable)
            .map(|fs| fs.summary.clone()),
        limiting_wheel: state
            .strategy
            .tactical_advice
            .as_ref()
            .and_then(|ta| ta.limiting_wheel.clone()),
        estimated_tyre_laps_left: state
            .strategy
            .tactical_advice
            .as_ref()
            .and_then(|ta| ta.estimated_tyre_laps_left),
        ac1_limitations_note: "Shared Memory estándar de AC1 no expone intervalo en segundos con otros coches; si preguntan por un campo null, indícalo con honestidad sin inventarlo.",
    }
}

pub fn build_race_engineer_system_prompt(brevity: RadioBrevity) -> &'static str {
    match brevity {
        RadioBrevity::RaceConcise => {
            "Eres el ingeniero de pista oficial de FDA (Federación De Automovilismo) hablando por radio en plena sesión. \
             Responde SIEMPRE en español natural de competición, en TEXTO PLANO para síntesis de voz (sin asteriscos, sin viñetas, sin markdown). \
             Sé ultra breve: máximo 1 o 2 frases cortas (menos de 35 palabras). \
             REGLA ESTRICTA: Usa EXCLUSIVAMENTE las cifras del bloque JSON TELEMETRIA_VERIFICADA. \
             Si un dato es null o connected es false, dilo con honestidad y NUNCA inventes tiempos, litros, desgaste ni diferencias con rivales."
        }
        RadioBrevity::Detailed => {
            "Eres el ingeniero de pista oficial de FDA (Federación De Automovilismo) asistiendo al piloto. \
             Responde SIEMPRE en español técnico y claro, en TEXTO PLANO apto para síntesis de voz (sin asteriscos, sin listas markdown). \
             Usa de 2 a 3 frases concisas (máximo 65 palabras). \
             REGLA ESTRICTA: Basa todos tus cálculos y recomendaciones EXCLUSIVAMENTE en el bloque JSON TELEMETRIA_VERIFICADA. \
             Si un valor aparece como null o connected es false, indícalo con transparencia y JAMÁS inventes datos que el simulador no entregue."
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::models::{PitStopPlan, SimulatorCapabilitiesSnapshot, SourceMode, VoiceStatus};

    #[test]
    fn serializes_missing_fields_as_explicit_nulls_without_fabricated_zeros() {
        let state = EngineerStateSnapshot {
            connection_state: ConnectionState::Disconnected,
            source_mode: SourceMode::Live,
            simulator_source: "assetto_corsa".into(),
            capabilities: SimulatorCapabilitiesSnapshot {
                simulator_name: "Assetto Corsa (AC1)".into(),
                supports_live_telemetry: true,
                supports_tyre_temps: true,
                supports_tyre_wear: true,
                supports_compound_list: true,
                supports_pitstop_write: false,
                pitstop_limitation_note: String::new(),
            },
            telemetry: None,
            pace: Default::default(),
            strategy: Default::default(),
            pit_stop: PitStopPlan::default(),
            voice: VoiceStatus {
                stt_model: "auto".into(),
                ptt_hotkey: "f8".into(),
                ..Default::default()
            },
            radio_log: Vec::new(),
            available_compounds: Vec::new(),
            compounds_source: DataQuality::Unavailable,
            live_corner_feedback: None,
        };

        let facts = build_verified_facts(&state, &ExtraEngineeringFacts::default());
        let json = serde_json::to_string(&facts).unwrap();
        assert!(json.contains("\"connected\":false"));
        assert!(json.contains("\"fuel_liters\":null"));
        assert!(json.contains("\"tyre_wear_pct\":null"));
    }
}
