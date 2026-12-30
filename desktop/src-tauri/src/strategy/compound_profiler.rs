//! Empirical tyre compound stint profiler derived strictly from real SQLite & live laps.
//! Uses fuel-mass-corrected Ordinary Least Squares (OLS) for base pace and degradation,
//! identifies the limiting wheel, detects late-stint grip cliffs, and blends live multipliers.

use std::collections::{BTreeMap, BTreeSet};

use crate::core::models::{
    CompoundStintProfile, DataQuality, LapSummary, ManualCompoundOverride,
    FUEL_DENSITY_KG_PER_LITER,
};
use crate::storage::strategy_repo::HistoricalCompoundLapRow;

pub struct CompoundProfilerInput<'a> {
    pub known_compounds: &'a [String],
    pub historical_rows: &'a [HistoricalCompoundLapRow],
    pub live_laps: &'a [LapSummary],
    pub manual_overrides: &'a [ManualCompoundOverride],
    pub fuel_weight_penalty_s_per_kg_lap: f32,
    pub min_safe_tyre_life_pct: f32,
    pub fallback_fuel_burn_l_per_lap: Option<f32>,
}

#[derive(Clone)]
struct CleanStintPoint {
    stint_lap: i32,
    fuel_norm_time_ms: f64,
    wear_delta_pct: Option<f32>,
    min_wear_pct: Option<f32>,
    limiting_wheel: Option<String>,
    fuel_used_l: Option<f32>,
    is_live: bool,
}

fn round_f32(v: f32, decimals: i32) -> f32 {
    let f = 10_f32.powi(decimals);
    (v * f).round() / f
}

fn round_f64(v: f64, decimals: i32) -> f64 {
    let f = 10_f64.powi(decimals);
    (v * f).round() / f
}

fn median_f64(mut vals: Vec<f64>) -> Option<f64> {
    if vals.is_empty() {
        return None;
    }
    vals.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    let mid = vals.len() / 2;
    if vals.len() % 2 == 1 {
        Some(vals[mid])
    } else {
        Some((vals[mid - 1] + vals[mid]) * 0.5)
    }
}

pub fn build_compound_profiles(input: &CompoundProfilerInput<'_>) -> Vec<CompoundStintProfile> {
    let mut ordered_names: Vec<String> = Vec::new();
    let mut seen_lower: BTreeSet<String> = BTreeSet::new();

    for name in input.known_compounds {
        let trimmed = name.trim();
        if !trimmed.is_empty() && seen_lower.insert(trimmed.to_ascii_lowercase()) {
            ordered_names.push(trimmed.to_string());
        }
    }
    for row in input.historical_rows {
        let trimmed = row.tyre_compound.trim();
        if !trimmed.is_empty() && seen_lower.insert(trimmed.to_ascii_lowercase()) {
            ordered_names.push(trimmed.to_string());
        }
    }
    for lap in input.live_laps {
        let trimmed = lap.tyre_compound.trim();
        if !trimmed.is_empty() && seen_lower.insert(trimmed.to_ascii_lowercase()) {
            ordered_names.push(trimmed.to_string());
        }
    }
    for ov in input.manual_overrides {
        let trimmed = ov.compound.trim();
        if !trimmed.is_empty() && seen_lower.insert(trimmed.to_ascii_lowercase()) {
            ordered_names.push(trimmed.to_string());
        }
    }

    let fuel_penalty_ms_per_liter = (FUEL_DENSITY_KG_PER_LITER
        * input.fuel_weight_penalty_s_per_kg_lap.max(0.0)
        * 1000.0) as f64;

    ordered_names
        .into_iter()
        .map(|compound| {
            profile_single_compound(&compound, input, fuel_penalty_ms_per_liter)
        })
        .collect()
}

fn profile_single_compound(
    compound: &str,
    input: &CompoundProfilerInput<'_>,
    fuel_penalty_ms_per_liter: f64,
) -> CompoundStintProfile {
    let mut hist_points: Vec<CleanStintPoint> = input
        .historical_rows
        .iter()
        .filter(|r| {
            r.tyre_compound.trim().eq_ignore_ascii_case(compound)
                && r.is_valid_for_pace
                && !r.is_in_lap
                && !r.is_out_lap
                && !r.had_yellow_flag
                && r.lap_time_ms > 15_000
        })
        .map(|r| CleanStintPoint {
            stint_lap: r.stint_lap_index.max(1),
            fuel_norm_time_ms: r.lap_time_ms as f64
                - (r.fuel_start_liters.max(0.0) as f64 * fuel_penalty_ms_per_liter),
            wear_delta_pct: r.wear_delta_pct,
            min_wear_pct: r.min_wear_pct.or(r.avg_wear_pct),
            limiting_wheel: r.limiting_wheel.clone(),
            fuel_used_l: r.fuel_used_liters.filter(|_| r.is_valid_for_fuel),
            is_live: false,
        })
        .collect();

    let mut live_points: Vec<CleanStintPoint> = input
        .live_laps
        .iter()
        .filter(|l| {
            l.tyre_compound.trim().eq_ignore_ascii_case(compound)
                && l.is_valid_for_pace
                && !l.is_in_lap
                && !l.is_out_lap
                && !l.had_yellow_flag
                && l.lap_time_ms > 15_000
        })
        .map(|l| CleanStintPoint {
            stint_lap: l.stint_lap_index.max(1),
            fuel_norm_time_ms: l.lap_time_ms as f64
                - (l.fuel_start_liters.max(0.0) as f64 * fuel_penalty_ms_per_liter),
            wear_delta_pct: l.wear_delta_pct,
            min_wear_pct: l.min_wear_pct.or(l.avg_wear_pct),
            limiting_wheel: l.limiting_wheel.clone(),
            fuel_used_l: l.fuel_used_liters.filter(|_| l.is_valid_for_fuel),
            is_live: true,
        })
        .collect();

    reject_time_outliers(&mut hist_points);
    reject_time_outliers(&mut live_points);

    let manual = input
        .manual_overrides
        .iter()
        .find(|m| m.compound.trim().eq_ignore_ascii_case(compound));

    let hist_count = hist_points.len();
    let live_count = live_points.len();
    let mut all_points = hist_points;
    all_points.extend(live_points.iter().cloned());

    if all_points.is_empty() && manual.is_none() {
        return CompoundStintProfile {
            compound: compound.to_string(),
            quality: DataQuality::Unavailable,
            sample_laps: 0,
            live_sample_laps: 0,
            base_lap_time_ms: None,
            pace_deg_ms_per_lap: None,
            wear_pct_per_lap: None,
            limiting_wheel: None,
            fuel_burn_l_per_lap: input.fallback_fuel_burn_l_per_lap,
            estimated_max_stint_laps: None,
            cliff_lap: None,
            notes: "Sin datos de práctica registrados para este compuesto.".to_string(),
        };
    }

    let (ols_base_ms, ols_deg_ms) = estimate_ols_pace_and_deg(&all_points);
    let empirical_wear = estimate_blended_wear_rate(&all_points, &live_points);
    let empirical_fuel = estimate_blended_fuel_burn(&all_points, &live_points)
        .or(input.fallback_fuel_burn_l_per_lap);
    let limiting_wheel = dominant_limiting_wheel(&all_points);
    let empirical_cliff = detect_empirical_cliff_lap(&all_points, ols_deg_ms.unwrap_or(0.0));

    let base_lap_time_ms = manual
        .and_then(|m| m.base_lap_time_ms)
        .or(ols_base_ms)
        .map(|v| round_f64(v, 1));
    let pace_deg_ms_per_lap = manual
        .and_then(|m| m.pace_deg_ms_per_lap)
        .or(ols_deg_ms)
        .map(|v| round_f64(v.max(0.0), 1));
    let wear_pct_per_lap = manual
        .and_then(|m| m.wear_pct_per_lap)
        .or(empirical_wear)
        .map(|v| round_f32(v.max(0.05), 3));
    let fuel_burn_l_per_lap = manual
        .and_then(|m| m.fuel_burn_l_per_lap)
        .or(empirical_fuel)
        .map(|v| round_f32(v.max(0.05), 3));

    let safe_life_budget = (100.0 - input.min_safe_tyre_life_pct.clamp(5.0, 70.0)).max(10.0);
    let estimated_max_stint_laps = wear_pct_per_lap
        .filter(|&w| w > 0.05)
        .map(|w| ((safe_life_budget / w).floor() as i32).clamp(2, 120));

    let cliff_lap = empirical_cliff.or_else(|| {
        wear_pct_per_lap
            .filter(|&w| w > 0.1)
            .map(|w| (((100.0 - 15.0) / w).floor() as i32).clamp(3, 130))
    });

    let quality = if all_points.is_empty() || manual.is_some_and(|m| m.base_lap_time_ms.is_some()) {
        DataQuality::ManualProfile
    } else if live_count > 0 {
        DataQuality::Live
    } else {
        DataQuality::Derived
    };

    let notes = if all_points.is_empty() {
        "Perfil estimado manualmente por el ingeniero.".to_string()
    } else if all_points.len() < 3 {
        format!(
            "Ritmo base medido ({} vtas); se requieren 3+ vueltas en stint para pendiente de degradación.",
            all_points.len()
        )
    } else if live_count > 0 {
        format!(
            "Calibrado con {} vtas históricas + {} en vivo.",
            hist_count, live_count
        )
    } else {
        format!("Aprendido de {} vueltas limpias en SQLite.", hist_count)
    };

    CompoundStintProfile {
        compound: compound.to_string(),
        quality,
        sample_laps: all_points.len(),
        live_sample_laps: live_count,
        base_lap_time_ms,
        pace_deg_ms_per_lap,
        wear_pct_per_lap,
        limiting_wheel,
        fuel_burn_l_per_lap,
        estimated_max_stint_laps,
        cliff_lap,
        notes,
    }
}

fn reject_time_outliers(points: &mut Vec<CleanStintPoint>) {
    if points.len() < 3 {
        return;
    }
    if let Some(med) = median_f64(points.iter().map(|p| p.fuel_norm_time_ms).collect()) {
        let max_allowed = med * 1.18;
        let min_allowed = med * 0.85;
        points.retain(|p| (min_allowed..=max_allowed).contains(&p.fuel_norm_time_ms));
    }
}

fn estimate_ols_pace_and_deg(points: &[CleanStintPoint]) -> (Option<f64>, Option<f64>) {
    if points.is_empty() {
        return (None, None);
    }
    let n = points.len() as f64;
    let mean_y = points.iter().map(|p| p.fuel_norm_time_ms).sum::<f64>() / n;
    if points.len() < 3 {
        return (Some(mean_y), Some(0.0));
    }

    // Weight live race points slightly higher (1.5x) so current track conditions dominate
    let mut sum_w = 0.0_f64;
    let mut sum_wx = 0.0_f64;
    let mut sum_wy = 0.0_f64;
    for p in points {
        let w = if p.is_live { 1.6 } else { 1.0 };
        let x = (p.stint_lap - 1).max(0) as f64;
        sum_w += w;
        sum_wx += w * x;
        sum_wy += w * p.fuel_norm_time_ms;
    }
    let mx = sum_wx / sum_w;
    let my = sum_wy / sum_w;

    let mut num = 0.0_f64;
    let mut den = 0.0_f64;
    for p in points {
        let w = if p.is_live { 1.6 } else { 1.0 };
        let dx = (p.stint_lap - 1).max(0) as f64 - mx;
        let dy = p.fuel_norm_time_ms - my;
        num += w * dx * dy;
        den += w * dx * dx;
    }

    if den < 1.5 {
        return (Some(my), Some(0.0));
    }
    // Clamp negative slope (driver warming up) to 0.0 so we never predict tyres getting magically faster forever
    let slope = (num / den).clamp(0.0, 2_800.0);
    let intercept = (my - slope * mx).max(15_000.0);
    (Some(intercept), Some(slope))
}

fn estimate_blended_wear_rate(
    all_points: &[CleanStintPoint],
    live_points: &[CleanStintPoint],
) -> Option<f32> {
    let hist_deltas: Vec<f32> = all_points
        .iter()
        .filter(|p| !p.is_live)
        .filter_map(|p| p.wear_delta_pct)
        .collect();
    let live_deltas: Vec<f32> = live_points
        .iter()
        .filter_map(|p| p.wear_delta_pct)
        .collect();

    let hist_avg = (!hist_deltas.is_empty())
        .then(|| hist_deltas.iter().sum::<f32>() / hist_deltas.len() as f32);
    let live_avg = (!live_deltas.is_empty())
        .then(|| live_deltas.iter().sum::<f32>() / live_deltas.len() as f32);

    let rate = match (hist_avg, live_avg) {
        (Some(h), Some(l)) => {
            let w_live = (live_deltas.len() as f32 / (live_deltas.len() as f32 + 1.5)).clamp(0.5, 0.88);
            h * (1.0 - w_live) + l * w_live
        }
        (None, Some(l)) => l,
        (Some(h), None) => h,
        (None, None) => {
            // Fallback from end-of-stint absolute wear level if deltas were unavailable
            all_points
                .iter()
                .filter_map(|p| {
                    let w = p.min_wear_pct?;
                    (p.stint_lap >= 2 && w < 99.5).then_some((100.0 - w) / p.stint_lap as f32)
                })
                .fold((0.0_f32, 0_usize), |(acc, c), v| (acc + v, c + 1))
                .pipe_avg()?
        }
    };
    (rate > 0.01).then_some(rate)
}

trait TupleAvgExt {
    fn pipe_avg(self) -> Option<f32>;
}

impl TupleAvgExt for (f32, usize) {
    fn pipe_avg(self) -> Option<f32> {
        if self.1 > 0 {
            Some(self.0 / self.1 as f32)
        } else {
            None
        }
    }
}

fn estimate_blended_fuel_burn(
    all_points: &[CleanStintPoint],
    live_points: &[CleanStintPoint],
) -> Option<f32> {
    let hist_fuel: Vec<f32> = all_points
        .iter()
        .filter(|p| !p.is_live)
        .filter_map(|p| p.fuel_used_l)
        .collect();
    let live_fuel: Vec<f32> = live_points.iter().filter_map(|p| p.fuel_used_l).collect();

    let h_avg =
        (!hist_fuel.is_empty()).then(|| hist_fuel.iter().sum::<f32>() / hist_fuel.len() as f32);
    let l_avg =
        (!live_fuel.is_empty()).then(|| live_fuel.iter().sum::<f32>() / live_fuel.len() as f32);

    match (h_avg, l_avg) {
        (Some(h), Some(l)) => {
            let w_live =
                (live_fuel.len() as f32 / (live_fuel.len() as f32 + 1.5)).clamp(0.5, 0.9);
            Some(h * (1.0 - w_live) + l * w_live)
        }
        (None, Some(l)) => Some(l),
        (Some(h), None) => Some(h),
        (None, None) => None,
    }
}

fn dominant_limiting_wheel(points: &[CleanStintPoint]) -> Option<String> {
    let mut counts: BTreeMap<String, usize> = BTreeMap::new();
    for p in points {
        if let Some(ref w) = p.limiting_wheel {
            if !w.is_empty() {
                *counts.entry(w.clone()).or_insert(0) += if p.is_live { 2 } else { 1 };
            }
        }
    }
    counts
        .into_iter()
        .max_by_key(|(_, c)| *c)
        .map(|(wheel, _)| wheel)
}

fn detect_empirical_cliff_lap(points: &[CleanStintPoint], linear_deg_ms: f64) -> Option<i32> {
    if points.len() < 6 {
        return None;
    }
    let mut by_lap: BTreeMap<i32, Vec<f64>> = BTreeMap::new();
    for p in points {
        by_lap
            .entry(p.stint_lap)
            .or_default()
            .push(p.fuel_norm_time_ms);
    }
    let averaged: Vec<(i32, f64)> = by_lap
        .into_iter()
        .map(|(lap, vals)| (lap, vals.iter().sum::<f64>() / vals.len() as f64))
        .collect();

    for window in averaged.windows(2) {
        let (l_prev, t_prev) = window[0];
        let (l_curr, t_curr) = window[1];
        let span = (l_curr - l_prev).max(1) as f64;
        let step_slope = (t_curr - t_prev) / span;
        if l_curr >= 5 && step_slope > (linear_deg_ms * 2.2).max(380.0) {
            return Some(l_curr);
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fits_fuel_corrected_ols_and_adapts_to_live_server_multiplier() {
        let mut hist = Vec::new();
        // 6 historical Soft laps: base 90_000 ms + 150 ms/lap deg + fuel weight (40L down by 2.5L/lap)
        let fuel_pen_ms = 0.74_f64 * 0.032_f64 * 1000.0_f64;
        for idx in 1..=6 {
            let fuel_start = 40.0 - (idx - 1) as f32 * 2.5;
            let true_ms =
                90_000.0 + (idx - 1) as f64 * 150.0 + fuel_start as f64 * fuel_pen_ms;
            hist.push(HistoricalCompoundLapRow {
                session_id: 1,
                lap_number: idx,
                lap_time_ms: true_ms.round() as i32,
                fuel_start_liters: fuel_start,
                fuel_used_liters: Some(2.5),
                is_valid_for_pace: true,
                is_valid_for_fuel: true,
                is_in_lap: false,
                is_out_lap: false,
                tyre_compound: "Soft".into(),
                avg_wear_pct: Some(100.0 - idx as f32 * 2.5),
                min_wear_pct: Some(100.0 - idx as f32 * 3.0),
                limiting_wheel: Some("FL".into()),
                wear_delta_pct: Some(3.0),
                stint_lap_index: idx,
                had_yellow_flag: false,
            });
        }

        let profiles = build_compound_profiles(&CompoundProfilerInput {
            known_compounds: &["Soft".into(), "Hard".into()],
            historical_rows: &hist,
            live_laps: &[],
            manual_overrides: &[],
            fuel_weight_penalty_s_per_kg_lap: 0.032,
            min_safe_tyre_life_pct: 20.0,
            fallback_fuel_burn_l_per_lap: None,
        });

        assert_eq!(profiles.len(), 2);
        let soft = &profiles[0];
        assert_eq!(soft.quality, DataQuality::Derived);
        assert!((soft.base_lap_time_ms.unwrap() - 90_000.0).abs() < 15.0);
        assert!((soft.pace_deg_ms_per_lap.unwrap() - 150.0).abs() < 5.0);
        assert_eq!(soft.wear_pct_per_lap, Some(3.0));
        assert_eq!(soft.limiting_wheel.as_deref(), Some("FL"));
        assert_eq!(soft.estimated_max_stint_laps, Some(26)); // (100 - 20) / 3.0 = 26

        // Hard has zero data -> never invents pace or wear!
        let hard = &profiles[1];
        assert_eq!(hard.quality, DataQuality::Unavailable);
        assert!(hard.base_lap_time_ms.is_none());
        assert!(hard.wear_pct_per_lap.is_none());

        // Live 2x wear server (6.0%/lap live) shifts wear rate up automatically
        let live = vec![
            LapSummary {
                lap_number: 2,
                lap_time_ms: 91_000,
                fuel_start_liters: 45.0,
                fuel_end_liters: 40.0,
                fuel_used_liters: Some(5.0),
                is_valid_for_fuel: true,
                is_valid_for_pace: true,
                tyre_compound: "Soft".into(),
                min_wear_pct: Some(88.0),
                limiting_wheel: Some("FL".into()),
                wear_delta_pct: Some(6.0),
                stint_lap_index: 2,
                ..Default::default()
            },
            LapSummary {
                lap_number: 3,
                lap_time_ms: 91_180,
                fuel_start_liters: 40.0,
                fuel_end_liters: 35.0,
                fuel_used_liters: Some(5.0),
                is_valid_for_fuel: true,
                is_valid_for_pace: true,
                tyre_compound: "Soft".into(),
                min_wear_pct: Some(82.0),
                limiting_wheel: Some("FL".into()),
                wear_delta_pct: Some(6.0),
                stint_lap_index: 3,
                ..Default::default()
            },
        ];
        let blended = build_compound_profiles(&CompoundProfilerInput {
            known_compounds: &["Soft".into()],
            historical_rows: &hist,
            live_laps: &live,
            manual_overrides: &[],
            fuel_weight_penalty_s_per_kg_lap: 0.032,
            min_safe_tyre_life_pct: 20.0,
            fallback_fuel_burn_l_per_lap: None,
        });
        assert!(blended[0].wear_pct_per_lap.unwrap() > 4.5);
        assert!(blended[0].fuel_burn_l_per_lap.unwrap() > 3.8);
    }
}
