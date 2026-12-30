//! Live tactical race-engineering advisor:
//! - Limiting wheel remaining stint life & real-vs-practice wear drift alerts.
//! - Fuel Save (Lift & Coast) detector when saving <= 12% burn eliminates a pit stop with net time gain.
//! - Undercut / Overcut 2-lap delta estimator and next pit-stop target parameters.

use crate::core::models::{
    CompoundStintProfile, FuelSaveTarget, LapSummary, OptimizedStrategyPlan, RaceRulesConfig,
    TacticalLiveAdvice, TelemetryFrame,
};
use crate::telemetry::processor::current_limiting_wheel;

pub struct TacticalLiveInput<'a> {
    pub frame: &'a TelemetryFrame,
    pub rules: &'a RaceRulesConfig,
    pub pit_transit_loss_s: f32,
    pub remaining_laps: Option<f32>,
    pub burn_per_lap_liters: Option<f32>,
    pub historical_wear_for_current: Option<f32>,
    pub live_laps: &'a [LapSummary],
    pub compound_profiles: &'a [CompoundStintProfile],
    pub optimized_plans: &'a [OptimizedStrategyPlan],
    pub pinned_plan_id: Option<&'a str>,
}

fn round_1(v: f32) -> f32 {
    (v * 10.0).round() / 10.0
}

fn round_2(v: f32) -> f32 {
    (v * 100.0).round() / 100.0
}

pub fn evaluate_tactical_live_advice(input: &TacticalLiveInput<'_>) -> TacticalLiveAdvice {
    let (live_min_wear, live_wheel) = current_limiting_wheel(input.frame);
    let current_compound = input.frame.tyres.compound.trim();

    let active_profile = input
        .compound_profiles
        .iter()
        .find(|p| p.compound.eq_ignore_ascii_case(current_compound));

    let limiting_wheel = live_wheel
        .or_else(|| active_profile.and_then(|p| p.limiting_wheel.clone()));

    let effective_wear_rate = active_profile.and_then(|p| p.wear_pct_per_lap);
    let estimated_tyre_laps_left = match (live_min_wear, effective_wear_rate) {
        (Some(cur_w), Some(rate)) if rate > 0.05 => {
            let safe_floor = input.rules.min_safe_tyre_life_pct.clamp(5.0, 60.0);
            Some(round_1(((cur_w - safe_floor).max(0.0)) / rate))
        }
        _ => None,
    };

    // Real-time wear drift vs pre-race historical benchmark
    let live_wear_samples: Vec<f32> = input
        .live_laps
        .iter()
        .filter(|l| {
            l.is_valid_for_pace
                && !l.is_in_lap
                && !l.is_out_lap
                && l.tyre_compound.eq_ignore_ascii_case(current_compound)
        })
        .filter_map(|l| l.wear_delta_pct)
        .collect();

    let (wear_drift_pct, wear_drift_warning) = match (
        input.historical_wear_for_current.filter(|&h| h > 0.1),
        (!live_wear_samples.is_empty()).then(|| {
            live_wear_samples.iter().sum::<f32>() / live_wear_samples.len() as f32
        }),
    ) {
        (Some(hist_w), Some(live_w)) => {
            let drift = ((live_w - hist_w) / hist_w) * 100.0;
            let warn = if drift >= 12.0 {
                let w_tag = limiting_wheel.as_deref().unwrap_or("goma");
                Some(format!(
                    "Desgaste real +{:.0}% sobre práctica en {} ({:.2}%/vta); revisa ventana de parada.",
                    drift, w_tag, live_w
                ))
            } else {
                None
            };
            (Some(round_1(drift)), warn)
        }
        _ => (None, None),
    };

    // Resolve active strategy plan (pinned if feasible, otherwise top recommended)
    let active_plan = input
        .pinned_plan_id
        .and_then(|pid| input.optimized_plans.iter().find(|p| p.id == pid && p.is_feasible))
        .or_else(|| input.optimized_plans.iter().find(|p| p.is_recommended && p.is_feasible))
        .or_else(|| input.optimized_plans.iter().find(|p| p.is_feasible));

    let next_stop_idx = active_plan.and_then(|plan| {
        plan.pit_laps
            .iter()
            .position(|&lap| lap >= input.frame.completed_laps)
    });

    let next_stop_lap = match (active_plan, next_stop_idx) {
        (Some(plan), Some(i)) => plan.pit_laps.get(i).copied(),
        _ => None,
    };
    let next_stop_fuel_liters = match (active_plan, next_stop_idx) {
        (Some(plan), Some(i)) => plan.fuel_to_add_per_stop_liters.get(i).copied(),
        _ => None,
    };
    let next_stop_compound = match (active_plan, next_stop_idx) {
        (Some(plan), Some(i)) => plan.compounds_sequence.get(i + 1).cloned(),
        _ => None,
    };

    // Undercut 2-lap delta: gain over next 2 laps of fresh next-stint tyres vs staying out on degraded tyres
    let undercut_gain_s = compute_undercut_two_lap_gain(
        active_profile,
        next_stop_compound.as_deref(),
        input.compound_profiles,
        input.live_laps,
    );

    // Fuel Save / Lift & Coast Advisor
    let fuel_save = evaluate_fuel_save_opportunity(input, estimated_tyre_laps_left);

    let pit_recommendation_reason = if let Some(ref fs) = fuel_save {
        Some(fs.summary.clone())
    } else if let Some(ref warn) = wear_drift_warning {
        Some(warn.clone())
    } else if let (Some(lap), Some(comp)) = (next_stop_lap, next_stop_compound.as_deref()) {
        let undercut_note = undercut_gain_s
            .filter(|&g| g >= 0.35)
            .map(|g| format!(" (undercut estimado +{g:.1} s en 2 vtas)"))
            .unwrap_or_default();
        Some(format!("Próxima parada óptima en V{lap} → {comp}{undercut_note}."))
    } else {
        active_plan.map(|p| p.rationale.clone())
    };

    TacticalLiveAdvice {
        active_plan_id: active_plan.map(|p| p.id.clone()),
        active_plan_label: active_plan.map(|p| p.label.clone()),
        limiting_wheel,
        limiting_wheel_life_pct: live_min_wear,
        estimated_tyre_laps_left,
        wear_drift_pct,
        wear_drift_warning,
        undercut_gain_s,
        pit_recommendation_reason,
        fuel_save,
        next_stop_compound,
        next_stop_fuel_liters,
        next_stop_lap,
    }
}

fn compute_undercut_two_lap_gain(
    current_profile: Option<&CompoundStintProfile>,
    next_compound: Option<&str>,
    all_profiles: &[CompoundStintProfile],
    live_laps: &[LapSummary],
) -> Option<f32> {
    let cur = current_profile?;
    let cur_base = cur.base_lap_time_ms?;
    let cur_deg = cur.pace_deg_ms_per_lap.unwrap_or(0.0);

    let target_prof = next_compound
        .and_then(|nc| all_profiles.iter().find(|p| p.compound.eq_ignore_ascii_case(nc)))
        .unwrap_or(cur);
    let next_base = target_prof.base_lap_time_ms?;
    let next_deg = target_prof.pace_deg_ms_per_lap.unwrap_or(0.0);

    let current_stint_age = live_laps
        .last()
        .map(|l| l.stint_lap_index.max(1))
        .unwrap_or(1) as f64;

    let stay_out_2laps_ms =
        (cur_base + current_stint_age * cur_deg) + (cur_base + (current_stint_age + 1.0) * cur_deg);
    let pit_fresh_2laps_ms = next_base + (next_base + next_deg);
    let gain_s = ((stay_out_2laps_ms - pit_fresh_2laps_ms) / 1000.0) as f32;
    Some(round_2(gain_s))
}

fn evaluate_fuel_save_opportunity(
    input: &TacticalLiveInput<'_>,
    tyre_laps_left: Option<f32>,
) -> Option<FuelSaveTarget> {
    let rem_laps_f = input.remaining_laps.filter(|&r| r >= 3.0)?;
    let burn = input.burn_per_lap_liters.filter(|&b| b > 0.1)?;
    let laps_to_save = rem_laps_f.ceil() as i32;

    let mandatory_blocking = input.rules.mandatory_pit_stop
        && !input.frame.mandatory_pit_done
        && input.frame.pit_window_end >= input.frame.completed_laps;
    if mandatory_blocking {
        return None;
    }

    // Ensure tyres can actually survive the remaining laps without hitting the cliff
    if let Some(t_left) = tyre_laps_left {
        if t_left + 0.5 < rem_laps_f {
            return None;
        }
    }

    // Keep at least 0.35 lap emergency margin at checkered flag when fuel-saving
    let min_finish_margin_laps = (input.rules.safety_margin_laps * 0.45).clamp(0.3, 0.8);
    let needed_liters = (rem_laps_f + min_finish_margin_laps) * burn;
    let deficit = needed_liters - input.frame.fuel_liters;

    // Only trigger when we are currently short of 0-stop, and deficit is achievable via Lift & Coast (<= 12% burn)
    if deficit <= 0.05 {
        return None;
    }
    let save_per_lap = deficit / rem_laps_f;
    let max_realistic_save = (burn * 0.12).min(0.45);
    if save_per_lap > max_realistic_save || deficit > 2.5 {
        return None;
    }

    let target_burn = (burn - save_per_lap).max(0.1);
    let full_stop_cost_s =
        input.pit_transit_loss_s.max(10.0) + input.rules.tyre_change_time_s.max(4.0) * 0.5;
    // Lift & coast typically costs ~0.22s per 1% fuel saved per lap
    let pct_saved = (save_per_lap / burn) * 100.0;
    let pace_loss_total_s = pct_saved * 0.18 * rem_laps_f;
    let net_time_saved_s = full_stop_cost_s - pace_loss_total_s;

    if net_time_saved_s < 2.5 {
        return None;
    }

    let summary = format!(
        "Ahorro viable: faltan {:.2} L. Baja consumo a {:.2} L/vta (-{:.2} L/vta por {} vtas) y evitas parada (+{:.0} s netos).",
        deficit, target_burn, save_per_lap, laps_to_save, net_time_saved_s
    );

    Some(FuelSaveTarget {
        is_viable: true,
        stops_saved: 1,
        deficit_liters: round_2(deficit),
        current_burn_per_lap_liters: round_2(burn),
        target_burn_per_lap_liters: round_2(target_burn),
        save_per_lap_liters: round_2(save_per_lap),
        laps_to_save,
        estimated_time_saved_s: round_1(net_time_saved_s),
        summary,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::models::{
        DataQuality, EnvironmentTelemetry, RaceFlag, SessionType, SimStatus, SourceMode,
        TyreTelemetry, WheelQuad,
    };

    fn base_frame(fuel: f32, completed: i32, total: i32) -> TelemetryFrame {
        let tyres = TyreTelemetry {
            compound: "Medium".into(),
            wear_pct: WheelQuad {
                fl: Some(78.0),
                fr: Some(82.0),
                rl: Some(84.0),
                rr: Some(85.0),
            },
            ..Default::default()
        };
        TelemetryFrame {
            timestamp_ms: 10_000,
            packet_id: 10,
            source_mode: SourceMode::Live,
            simulator_name: "AC1".into(),
            sim_status: SimStatus::Live,
            session_type: SessionType::Race,
            car_model: "gt3".into(),
            track_name: "watkins_glen".into(),
            track_config: String::new(),
            driver_name: "RIGNU".into(),
            speed_kmh: 205.0,
            rpms: 7100,
            max_rpm: 8500,
            gear: 5,
            gas: 1.0,
            brake: 0.0,
            fuel_liters: fuel,
            max_fuel_liters: 100.0,
            completed_laps: completed,
            total_laps: total,
            is_timed_race: false,
            has_extra_lap: false,
            session_time_left_s: 0.0,
            position: 2,
            current_lap_ms: 0,
            last_lap_ms: 105_000,
            best_lap_ms: 104_500,
            normalized_spline_pos: 0.4,
            is_in_pit: false,
            is_in_pit_lane: false,
            pit_window_start: 0,
            pit_window_end: 0,
            mandatory_pit_done: true,
            flag: RaceFlag::None,
            tyres,
            environment: EnvironmentTelemetry::default(),
            steer_angle: 0.0,
            acc_g_lat: 0.0,
            acc_g_lon: 0.0,
            wheel_slip: WheelQuad::default(),
            car_pos_x: 0.0,
            car_pos_y: 0.0,
            car_pos_z: 0.0,
            track_length_m: 5400.0,
        }
    }

    #[test]
    fn detects_lift_and_coast_fuel_save_and_wear_drift() {
        // 10 laps left, 2.50 L/lap -> needs 10.45 * 2.5 = 26.125 L; current fuel = 25.1 L (deficit ~1.02 L => 0.10 L/lap save!)
        let frame = base_frame(25.1, 10, 20);
        let mut rules = RaceRulesConfig::fda_sprint_default();
        rules.mandatory_pit_stop = false;

        let profiles = vec![CompoundStintProfile {
            compound: "Medium".into(),
            quality: DataQuality::Live,
            sample_laps: 6,
            live_sample_laps: 3,
            base_lap_time_ms: Some(104_500.0),
            pace_deg_ms_per_lap: Some(95.0),
            wear_pct_per_lap: Some(2.6),
            limiting_wheel: Some("FL".into()),
            fuel_burn_l_per_lap: Some(2.5),
            estimated_max_stint_laps: Some(30),
            cliff_lap: Some(32),
            notes: String::new(),
        }];
        let live_laps = vec![LapSummary {
            lap_number: 10,
            lap_time_ms: 105_100,
            is_valid_for_pace: true,
            tyre_compound: "Medium".into(),
            wear_delta_pct: Some(2.8), // +27% above 2.2% historical practice!
            stint_lap_index: 10,
            ..Default::default()
        }];

        let advice = evaluate_tactical_live_advice(&TacticalLiveInput {
            frame: &frame,
            rules: &rules,
            pit_transit_loss_s: 22.0,
            remaining_laps: Some(10.0),
            burn_per_lap_liters: Some(2.5),
            historical_wear_for_current: Some(2.2),
            live_laps: &live_laps,
            compound_profiles: &profiles,
            optimized_plans: &[],
            pinned_plan_id: None,
        });

        assert_eq!(advice.limiting_wheel.as_deref(), Some("FL"));
        assert!(advice.wear_drift_warning.is_some());
        let fs = advice.fuel_save.expect("should recommend lift & coast");
        assert!(fs.is_viable);
        assert!(fs.save_per_lap_liters > 0.08 && fs.save_per_lap_liters < 0.14);
        assert!(fs.estimated_time_saved_s > 15.0);
    }
}
