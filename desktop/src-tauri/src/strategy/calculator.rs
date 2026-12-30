//! Pure, side-effect-free deterministic Strategy Engine calculations.
//! Combines verified fuel autonomy with multivariable total-race-time optimization
//! and live tactical advice when historical/live compound profiles are available.

use crate::core::models::{
    FuelMetrics, FuelStrategySnapshot, LapSummary, OptimizedStrategyPlan, RaceRulesConfig,
    StrategyOption, StrategyStatus, TelemetryFrame, DEFAULT_PIT_TRANSIT_LOSS_S,
};
use crate::storage::strategy_repo::HistoricalCompoundLapRow;
use crate::telemetry::processor::current_limiting_wheel;

use super::compound_profiler::{build_compound_profiles, CompoundProfilerInput};
use super::optimizer::{optimize_race_strategies, LiveRacePosition, OptimizerInput};
use super::planner::{build_strategy_options, PlannerInput};
use super::tactical_live::{evaluate_tactical_live_advice, TacticalLiveInput};

pub struct LiveStrategyContext<'a> {
    pub frame: Option<&'a TelemetryFrame>,
    pub fuel_metrics: &'a FuelMetrics,
    pub reference_lap_ms: Option<i32>,
    pub safety_margin_laps: f32,
    pub rules: &'a RaceRulesConfig,
    pub pit_transit_loss_s: f32,
    pub known_compounds: &'a [String],
    pub historical_rows: &'a [HistoricalCompoundLapRow],
    pub live_laps: &'a [LapSummary],
    pub pinned_plan_id: Option<&'a str>,
}

fn round_to(value: f32, decimals: i32) -> f32 {
    let factor = 10_f32.powi(decimals);
    (value * factor).round() / factor
}

fn estimate_remaining_laps(
    frame: &TelemetryFrame,
    reference_lap_ms: Option<i32>,
    leader_pace_offset_s: f32,
) -> Option<f32> {
    if frame.total_laps > 0 && !frame.is_timed_race {
        return Some((frame.total_laps - frame.completed_laps).max(0) as f32);
    }
    if frame.is_timed_race && frame.session_time_left_s > 0.0 {
        let own_best_or_ref = if frame.best_lap_ms > 15_000 {
            reference_lap_ms
                .filter(|&r| r > 15_000)
                .map_or(frame.best_lap_ms, |r| r.min(frame.best_lap_ms))
        } else {
            reference_lap_ms.filter(|&v| v > 0)?
        };
        let leader_s = ((own_best_or_ref as f32 / 1000.0) - leader_pace_offset_s.max(0.0)).max(15.0);
        let mut laps_left = (frame.session_time_left_s / leader_s).ceil() as i32;
        if frame.has_extra_lap {
            laps_left += 1;
        }
        return Some(laps_left.max(0) as f32);
    }
    None
}

pub fn calculate_fuel_strategy(
    frame: Option<&TelemetryFrame>,
    fuel_metrics: &FuelMetrics,
    reference_lap_ms: Option<i32>,
    safety_margin_laps: f32,
) -> FuelStrategySnapshot {
    let mut default_rules = RaceRulesConfig::fda_sprint_default();
    default_rules.safety_margin_laps = safety_margin_laps;
    calculate_enriched_live_strategy(&LiveStrategyContext {
        frame,
        fuel_metrics,
        reference_lap_ms,
        safety_margin_laps,
        rules: &default_rules,
        pit_transit_loss_s: DEFAULT_PIT_TRANSIT_LOSS_S,
        known_compounds: &[],
        historical_rows: &[],
        live_laps: &[],
        pinned_plan_id: None,
    })
}

pub fn calculate_enriched_live_strategy(ctx: &LiveStrategyContext<'_>) -> FuelStrategySnapshot {
    let margin = ctx.safety_margin_laps.max(0.0);
    let Some(frame) = ctx.frame else {
        return FuelStrategySnapshot {
            status: StrategyStatus::InsufficientData,
            status_reason: "Sin conexión con el simulador.".to_string(),
            safety_margin_laps: margin,
            fuel_metrics: ctx.fuel_metrics.clone(),
            ..Default::default()
        };
    };

    let compound_profiles = build_compound_profiles(&CompoundProfilerInput {
        known_compounds: ctx.known_compounds,
        historical_rows: ctx.historical_rows,
        live_laps: ctx.live_laps,
        manual_overrides: &ctx.rules.manual_compound_overrides,
        fuel_weight_penalty_s_per_kg_lap: ctx.rules.fuel_weight_penalty_s_per_kg_lap,
        min_safe_tyre_life_pct: ctx.rules.min_safe_tyre_life_pct,
        fallback_fuel_burn_l_per_lap: ctx.fuel_metrics.conservative_per_lap_liters,
    });

    let historical_only_profiles = if !ctx.historical_rows.is_empty() {
        build_compound_profiles(&CompoundProfilerInput {
            known_compounds: ctx.known_compounds,
            historical_rows: ctx.historical_rows,
            live_laps: &[],
            manual_overrides: &[],
            fuel_weight_penalty_s_per_kg_lap: ctx.rules.fuel_weight_penalty_s_per_kg_lap,
            min_safe_tyre_life_pct: ctx.rules.min_safe_tyre_life_pct,
            fallback_fuel_burn_l_per_lap: None,
        })
    } else {
        Vec::new()
    };

    let hist_burn_fallback = compound_profiles
        .iter()
        .find(|p| p.compound.eq_ignore_ascii_case(&frame.tyres.compound))
        .and_then(|p| p.fuel_burn_l_per_lap)
        .or_else(|| compound_profiles.iter().find_map(|p| p.fuel_burn_l_per_lap));

    let Some(burn) = ctx
        .fuel_metrics
        .conservative_per_lap_liters
        .or(hist_burn_fallback)
        .filter(|&v| v > 0.0)
    else {
        return FuelStrategySnapshot {
            status: StrategyStatus::InsufficientData,
            status_reason: "Aún no hay vueltas limpias para calcular consumo real (puedes definir un consumo base en el perfil del vehículo).".to_string(),
            safety_margin_laps: margin,
            fuel_metrics: ctx.fuel_metrics.clone(),
            compound_profiles,
            pit_transit_loss_s: Some(ctx.pit_transit_loss_s),
            ..Default::default()
        };
    };

    let raw_laps = frame.fuel_liters / burn;
    let safe_laps = (raw_laps - margin).max(0.0);
    let remaining_laps =
        estimate_remaining_laps(frame, ctx.reference_lap_ms, ctx.rules.leader_pace_offset_s);
    let pit_start = (frame.pit_window_start > 0)
        .then_some(frame.pit_window_start)
        .or(ctx.rules.pit_window_start);
    let pit_end = (frame.pit_window_end > 0)
        .then_some(frame.pit_window_end)
        .or(ctx.rules.pit_window_end);

    let historical_wear_cur = historical_only_profiles
        .iter()
        .find(|p| p.compound.eq_ignore_ascii_case(&frame.tyres.compound))
        .and_then(|p| p.wear_pct_per_lap);

    let Some(remaining) = remaining_laps else {
        let tactical = evaluate_tactical_live_advice(&TacticalLiveInput {
            frame,
            rules: ctx.rules,
            pit_transit_loss_s: ctx.pit_transit_loss_s,
            remaining_laps: None,
            burn_per_lap_liters: Some(burn),
            historical_wear_for_current: historical_wear_cur,
            live_laps: ctx.live_laps,
            compound_profiles: &compound_profiles,
            optimized_plans: &[],
            pinned_plan_id: ctx.pinned_plan_id,
        });
        return FuelStrategySnapshot {
            status: StrategyStatus::Ok,
            status_reason: "Sesión sin límite de vueltas definido; mostrando autonomía actual.".to_string(),
            safety_margin_laps: margin,
            laps_remaining_est: None,
            laps_of_fuel_raw: Some(round_to(raw_laps, 2)),
            laps_of_fuel_safe: Some(round_to(safe_laps, 2)),
            fuel_needed_to_finish_liters: None,
            fuel_delta_liters: None,
            recommended_fuel_to_add_liters: None,
            recommended_pit_lap: Some(frame.completed_laps + (safe_laps.floor() as i32).max(1)),
            pit_window_start: pit_start,
            pit_window_end: pit_end,
            strategy_options: Vec::new(),
            fuel_metrics: ctx.fuel_metrics.clone(),
            optimized_plans: Vec::new(),
            tactical_advice: Some(tactical),
            compound_profiles,
            pit_transit_loss_s: Some(ctx.pit_transit_loss_s),
        };
    };

    let fuel_needed = (remaining + margin) * burn;
    let fuel_delta = frame.fuel_liters - fuel_needed;
    let fuel_to_add = (-fuel_delta).max(0.0);

    // Sync live frame rules (pit window, mandatory pit) with active rules config
    let mut live_rules = ctx.rules.clone();
    live_rules.safety_margin_laps = margin;
    if pit_start.is_some() {
        live_rules.pit_window_start = pit_start;
    }
    if pit_end.is_some() {
        live_rules.pit_window_end = pit_end;
    }
    if matches!((pit_start, pit_end), (Some(_), Some(e)) if e > 0) {
        live_rules.mandatory_pit_stop = true;
    }

    let has_usable_compound_pace = compound_profiles
        .iter()
        .any(|p| p.base_lap_time_ms.is_some());

    let optimized_plans = if has_usable_compound_pace {
        let current_stint_done = ctx
            .live_laps
            .last()
            .map(|l| l.stint_lap_index)
            .unwrap_or(1);
        let (live_min_wear, _) = current_limiting_wheel(frame);
        optimize_race_strategies(&OptimizerInput {
            rules: &live_rules,
            pit_transit_loss_s: ctx.pit_transit_loss_s,
            max_fuel_liters: frame.max_fuel_liters,
            compound_profiles: &compound_profiles,
            fallback_burn_l_per_lap: Some(burn),
            fallback_lap_time_ms: ctx.reference_lap_ms,
            pinned_plan_id: ctx.pinned_plan_id,
            live_state: Some(LiveRacePosition {
                current_lap: frame.completed_laps,
                remaining_laps_override: Some(remaining),
                current_fuel_liters: frame.fuel_liters,
                current_compound: &frame.tyres.compound,
                current_stint_laps_done: current_stint_done,
                current_min_wear_pct: live_min_wear,
                mandatory_pit_done: frame.mandatory_pit_done,
            }),
        })
    } else {
        Vec::new()
    };

    let options = if !optimized_plans.is_empty() {
        map_optimized_to_strategy_options(&optimized_plans)
    } else {
        build_strategy_options(&PlannerInput {
            current_lap: frame.completed_laps,
            remaining_laps: remaining,
            fuel_current_liters: frame.fuel_liters,
            max_fuel_liters: frame.max_fuel_liters,
            burn_per_lap_liters: burn,
            safety_margin_laps: margin,
            pit_window_start: pit_start,
            pit_window_end: pit_end,
        })
    };

    let tactical = evaluate_tactical_live_advice(&TacticalLiveInput {
        frame,
        rules: &live_rules,
        pit_transit_loss_s: ctx.pit_transit_loss_s,
        remaining_laps: Some(remaining),
        burn_per_lap_liters: Some(burn),
        historical_wear_for_current: historical_wear_cur,
        live_laps: ctx.live_laps,
        compound_profiles: &compound_profiles,
        optimized_plans: &optimized_plans,
        pinned_plan_id: ctx.pinned_plan_id,
    });

    let preferred = options
        .iter()
        .find(|o| o.is_feasible && optimized_plans.first().is_some_and(|p| Some(&p.id) == o.plan_id.as_ref()))
        .or_else(|| options.iter().find(|o| o.stops == 1 && o.is_feasible))
        .or_else(|| options.iter().find(|o| o.is_feasible && o.stops > 0));

    let recommended_pit_lap = tactical
        .next_stop_lap
        .or_else(|| preferred.and_then(|opt| opt.pit_laps.first().copied()))
        .or_else(|| {
            (fuel_to_add > 0.1)
                .then(|| frame.completed_laps + (safe_laps.floor() as i32).max(1))
        });

    let recommended_add = tactical
        .next_stop_fuel_liters
        .unwrap_or_else(|| round_to(fuel_to_add, 1));

    FuelStrategySnapshot {
        status: StrategyStatus::Ok,
        status_reason: if !optimized_plans.is_empty() {
            "Estrategia multivariable optimizada por tiempo total.".to_string()
        } else {
            "Estrategia calculada con datos verificados.".to_string()
        },
        safety_margin_laps: margin,
        laps_remaining_est: Some(round_to(remaining, 1)),
        laps_of_fuel_raw: Some(round_to(raw_laps, 2)),
        laps_of_fuel_safe: Some(round_to(safe_laps, 2)),
        fuel_needed_to_finish_liters: Some(round_to(fuel_needed, 2)),
        fuel_delta_liters: Some(round_to(fuel_delta, 2)),
        recommended_fuel_to_add_liters: Some(round_to(recommended_add, 1)),
        recommended_pit_lap,
        pit_window_start: pit_start,
        pit_window_end: pit_end,
        strategy_options: options,
        fuel_metrics: ctx.fuel_metrics.clone(),
        optimized_plans,
        tactical_advice: Some(tactical),
        compound_profiles,
        pit_transit_loss_s: Some(ctx.pit_transit_loss_s),
    }
}

fn map_optimized_to_strategy_options(plans: &[OptimizedStrategyPlan]) -> Vec<StrategyOption> {
    plans
        .iter()
        .take(4)
        .map(|p| StrategyOption {
            stops: p.stops,
            label: p.label.clone(),
            is_feasible: p.is_feasible,
            pit_laps: p.pit_laps.clone(),
            fuel_to_add_per_stop_liters: p.fuel_to_add_per_stop_liters.clone(),
            total_fuel_needed_liters: p.total_fuel_needed_liters,
            rationale: p.rationale.clone(),
            plan_id: Some(p.id.clone()),
            compounds_sequence: p.compounds_sequence.clone(),
            estimated_total_time_ms: p.estimated_total_time_ms,
            delta_vs_best_ms: p.delta_vs_best_ms,
            starting_fuel_liters: Some(p.starting_fuel_liters),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::models::{
        DataQuality, EnvironmentTelemetry, RaceFlag, SessionType, SimStatus, SourceMode,
        TyreTelemetry,
    };

    fn test_frame(fuel: f32, completed: i32, total: i32, max_fuel: f32) -> TelemetryFrame {
        TelemetryFrame {
            timestamp_ms: 1,
            packet_id: 1,
            source_mode: SourceMode::Live,
            simulator_name: "AC1".into(),
            sim_status: SimStatus::Live,
            session_type: SessionType::Race,
            car_model: "gt3".into(),
            track_name: "spa".into(),
            track_config: String::new(),
            driver_name: String::new(),
            speed_kmh: 200.0,
            rpms: 7000,
            max_rpm: 8500,
            gear: 4,
            gas: 1.0,
            brake: 0.0,
            fuel_liters: fuel,
            max_fuel_liters: max_fuel,
            completed_laps: completed,
            total_laps: total,
            is_timed_race: false,
            has_extra_lap: false,
            session_time_left_s: 0.0,
            position: 2,
            current_lap_ms: 0,
            last_lap_ms: 0,
            best_lap_ms: 0,
            normalized_spline_pos: 0.0,
            is_in_pit: false,
            is_in_pit_lane: false,
            pit_window_start: 6,
            pit_window_end: 15,
            mandatory_pit_done: false,
            flag: RaceFlag::None,
            tyres: TyreTelemetry::default(),
            environment: EnvironmentTelemetry::default(),
            steer_angle: 0.0,
            acc_g_lat: 0.0,
            acc_g_lon: 0.0,
            wheel_slip: crate::core::models::WheelQuad::default(),
            car_pos_x: 0.0,
            car_pos_y: 0.0,
            car_pos_z: 0.0,
            track_length_m: 7000.0,
        }
    }

    #[test]
    fn returns_insufficient_data_without_burn_rate() {
        let frame = test_frame(20.0, 5, 20, 100.0);
        let snap = calculate_fuel_strategy(Some(&frame), &FuelMetrics::default(), None, 1.0);
        assert_eq!(snap.status, StrategyStatus::InsufficientData);
        assert!(snap.laps_of_fuel_raw.is_none());
        assert!(snap.recommended_pit_lap.is_none());
    }

    #[test]
    fn calculates_deficit_and_one_stop_window() {
        let frame = test_frame(20.0, 5, 20, 100.0);
        let metrics = FuelMetrics {
            current_fuel_liters: Some(20.0),
            max_fuel_liters: Some(100.0),
            avg_per_lap_liters: Some(2.5),
            recent_per_lap_liters: Some(2.5),
            conservative_per_lap_liters: Some(2.5),
            sample_laps_count: 4,
            quality: DataQuality::Derived,
        };
        let snap = calculate_fuel_strategy(Some(&frame), &metrics, Some(138_000), 1.0);
        assert_eq!(snap.status, StrategyStatus::Ok);
        assert_eq!(snap.laps_remaining_est, Some(15.0));
        assert_eq!(snap.laps_of_fuel_raw, Some(8.0));
        assert_eq!(snap.laps_of_fuel_safe, Some(7.0));
        assert_eq!(snap.fuel_needed_to_finish_liters, Some(40.0));
        assert_eq!(snap.recommended_fuel_to_add_liters, Some(20.0));
        assert_eq!(snap.recommended_pit_lap, Some(12));
    }

    #[test]
    fn timed_race_adds_extra_lap() {
        let mut frame = test_frame(15.0, 2, 0, 80.0);
        frame.is_timed_race = true;
        frame.has_extra_lap = true;
        frame.session_time_left_s = 600.0;
        let metrics = FuelMetrics {
            current_fuel_liters: Some(15.0),
            max_fuel_liters: Some(80.0),
            avg_per_lap_liters: Some(3.0),
            recent_per_lap_liters: Some(3.0),
            conservative_per_lap_liters: Some(3.0),
            sample_laps_count: 2,
            quality: DataQuality::Derived,
        };
        let snap = calculate_fuel_strategy(Some(&frame), &metrics, Some(120_000), 1.0);
        assert_eq!(snap.laps_remaining_est, Some(6.0));
        assert_eq!(snap.fuel_needed_to_finish_liters, Some(21.0));
        assert_eq!(snap.recommended_fuel_to_add_liters, Some(6.0));
    }
}
