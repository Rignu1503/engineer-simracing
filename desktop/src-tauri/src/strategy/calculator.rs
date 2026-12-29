//! Pure, side-effect-free deterministic Strategy Engine calculations.

use crate::core::models::{
    FuelMetrics, FuelStrategySnapshot, StrategyStatus, TelemetryFrame,
};

use super::planner::{build_strategy_options, PlannerInput};

fn round_to(value: f32, decimals: i32) -> f32 {
    let factor = 10_f32.powi(decimals);
    (value * factor).round() / factor
}

fn estimate_remaining_laps(frame: &TelemetryFrame, reference_lap_ms: Option<i32>) -> Option<f32> {
    if frame.total_laps > 0 && !frame.is_timed_race {
        return Some((frame.total_laps - frame.completed_laps).max(0) as f32);
    }
    if frame.is_timed_race && frame.session_time_left_s > 0.0 {
        let ref_ms = reference_lap_ms.filter(|&v| v > 0)?;
        let mut laps_left = (frame.session_time_left_s / (ref_ms as f32 / 1000.0)).ceil() as i32;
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
    let margin = safety_margin_laps.max(0.0);
    let Some(frame) = frame else {
        return FuelStrategySnapshot {
            status: StrategyStatus::InsufficientData,
            status_reason: "Sin conexión con el simulador.".to_string(),
            safety_margin_laps: margin,
            fuel_metrics: fuel_metrics.clone(),
            ..Default::default()
        };
    };

    let Some(burn) = fuel_metrics
        .conservative_per_lap_liters
        .filter(|&v| v > 0.0)
    else {
        return FuelStrategySnapshot {
            status: StrategyStatus::InsufficientData,
            status_reason: "Aún no hay vueltas limpias para calcular consumo real (puedes definir un consumo base en el perfil del vehículo).".to_string(),
            safety_margin_laps: margin,
            fuel_metrics: fuel_metrics.clone(),
            ..Default::default()
        };
    };

    let raw_laps = frame.fuel_liters / burn;
    let safe_laps = (raw_laps - margin).max(0.0);
    let remaining_laps = estimate_remaining_laps(frame, reference_lap_ms);
    let pit_start = (frame.pit_window_start > 0).then_some(frame.pit_window_start);
    let pit_end = (frame.pit_window_end > 0).then_some(frame.pit_window_end);

    let Some(remaining) = remaining_laps else {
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
            fuel_metrics: fuel_metrics.clone(),
        };
    };

    let fuel_needed = (remaining + margin) * burn;
    let fuel_delta = frame.fuel_liters - fuel_needed;
    let fuel_to_add = (-fuel_delta).max(0.0);

    let options = build_strategy_options(&PlannerInput {
        current_lap: frame.completed_laps,
        remaining_laps: remaining,
        fuel_current_liters: frame.fuel_liters,
        max_fuel_liters: frame.max_fuel_liters,
        burn_per_lap_liters: burn,
        safety_margin_laps: margin,
        pit_window_start: pit_start,
        pit_window_end: pit_end,
    });

    let preferred = options
        .iter()
        .find(|o| o.stops == 1 && o.is_feasible)
        .or_else(|| options.iter().find(|o| o.is_feasible && o.stops > 0));

    let recommended_pit_lap = if let Some(opt) = preferred {
        opt.pit_laps.first().copied()
    } else if fuel_to_add > 0.1 {
        Some(frame.completed_laps + (safe_laps.floor() as i32).max(1))
    } else {
        None
    };

    FuelStrategySnapshot {
        status: StrategyStatus::Ok,
        status_reason: "Estrategia calculada con datos verificados.".to_string(),
        safety_margin_laps: margin,
        laps_remaining_est: Some(round_to(remaining, 1)),
        laps_of_fuel_raw: Some(round_to(raw_laps, 2)),
        laps_of_fuel_safe: Some(round_to(safe_laps, 2)),
        fuel_needed_to_finish_liters: Some(round_to(fuel_needed, 2)),
        fuel_delta_liters: Some(round_to(fuel_delta, 2)),
        recommended_fuel_to_add_liters: Some(round_to(fuel_to_add, 1)),
        recommended_pit_lap,
        pit_window_start: pit_start,
        pit_window_end: pit_end,
        strategy_options: options,
        fuel_metrics: fuel_metrics.clone(),
    }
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
