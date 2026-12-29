//! Deterministic distance-aligned lap comparator, canonical segments & "Where am I losing time?" engine.

use crate::core::errors::DomainError;
use crate::core::models::{
    AlignedTraceBin, CompatibilityReport, CornerLossInsight, DetectedCorner, HandlingBalance,
    LapComparisonResult, LiveCornerFeedback, TelemetryFrame, TheoreticalBestSummary, TraceSample,
    TrackSegmentAnalysis,
};

use super::corner_detector::{detect_corners, find_brake_point_m, find_throttle_point_m};
use super::theoretical_best::{
    build_canonical_segments, compute_grid_steps, distance_to_grid_index, interpolate_trace_at,
    resample_trace_uniform,
};
use super::track_geometry::synthesize_ribbon_from_bins;

const MIN_HANDLING_SPEED_KMH: f32 = 50.0;
const MIN_HANDLING_STEER: f32 = 0.08;
const SLIP_DELTA_THRESHOLD: f32 = 0.08;

pub fn classify_handling(
    speed_kmh: f32,
    steer_angle: f32,
    slip_front: f32,
    slip_rear: f32,
) -> (HandlingBalance, u8) {
    if speed_kmh < MIN_HANDLING_SPEED_KMH || steer_angle.abs() < MIN_HANDLING_STEER {
        return (HandlingBalance::Neutral, 0);
    }
    let delta = slip_front - slip_rear;
    if delta > SLIP_DELTA_THRESHOLD {
        let severity = (((delta - SLIP_DELTA_THRESHOLD) / 0.35) * 100.0).clamp(5.0, 100.0) as u8;
        (HandlingBalance::Understeer, severity)
    } else if -delta > SLIP_DELTA_THRESHOLD {
        let severity = (((-delta - SLIP_DELTA_THRESHOLD) / 0.35) * 100.0).clamp(5.0, 100.0) as u8;
        (HandlingBalance::Oversteer, severity)
    } else {
        (HandlingBalance::Neutral, 0)
    }
}

fn round_1(v: f32) -> f32 {
    (v * 10.0).round() / 10.0
}

fn round_3(v: f32) -> f32 {
    (v * 1000.0).round() / 1000.0
}

fn build_corner_diagnosis(
    time_loss_ms: f32,
    brake_diff_m: Option<f32>,
    min_speed_diff_kmh: f32,
    throttle_diff_m: Option<f32>,
    handling: HandlingBalance,
) -> String {
    let mut parts: Vec<String> = Vec::new();
    if let Some(bd) = brake_diff_m {
        if bd >= 6.0 {
            parts.push(format!("Frenaste {:.0} m antes del vértice", bd));
        } else if bd <= -6.0 {
            parts.push(format!("Frenaste {:.0} m más tarde", bd.abs()));
        }
    }
    if min_speed_diff_kmh <= -3.0 {
        parts.push(format!(
            "velocidad mínima {:.1} km/h menor",
            min_speed_diff_kmh.abs()
        ));
    } else if min_speed_diff_kmh >= 3.0 {
        parts.push(format!(
            "paso por vértice {:.1} km/h más rápido",
            min_speed_diff_kmh
        ));
    }
    if let Some(td) = throttle_diff_m {
        if td >= 6.0 {
            parts.push(format!("acelerador {:.0} m más tarde", td));
        } else if td <= -6.0 {
            parts.push(format!("acelerador {:.0} m antes", td.abs()));
        }
    }
    match handling {
        HandlingBalance::Understeer => parts.push("subviraje detectado en apoyo".to_string()),
        HandlingBalance::Oversteer => parts.push("sobreviraje detectado en curva".to_string()),
        HandlingBalance::Neutral => {}
    }

    if parts.is_empty() {
        if time_loss_ms > 20.0 {
            "Ligera pérdida acumulada en el paso por curva respecto a la referencia.".to_string()
        } else {
            "Traza muy cercana a la referencia.".to_string()
        }
    } else {
        let mut sentence = parts.join(", ");
        sentence.push('.');
        sentence
    }
}

pub struct CompareLapMeta {
    pub label: String,
    pub lap_time_ms: i32,
    pub track_length_m: f32,
}

pub fn compare_traces(
    target_meta: &CompareLapMeta,
    target_trace: &[TraceSample],
    ref_meta: &CompareLapMeta,
    ref_trace: &[TraceSample],
    compatibility: CompatibilityReport,
) -> Result<LapComparisonResult, DomainError> {
    if target_trace.len() < 10 || ref_trace.len() < 10 {
        return Err(DomainError::Storage(
            "Se necesitan al menos 10 muestras en ambas vueltas para comparar trazadas.".into(),
        ));
    }

    let track_length_m = target_meta
        .track_length_m
        .max(ref_meta.track_length_m)
        .max(target_trace.last().map(|s| s.distance_m).unwrap_or(0.0))
        .max(ref_trace.last().map(|s| s.distance_m).unwrap_or(0.0));
    if track_length_m <= 10.0 {
        return Err(DomainError::Storage(
            "Longitud de circuito inválida para alinear vueltas.".into(),
        ));
    }

    let steps = compute_grid_steps(track_length_m);
    let target_resampled = resample_trace_uniform(
        target_trace,
        track_length_m,
        steps,
        Some(target_meta.lap_time_ms),
    );
    let ref_resampled = resample_trace_uniform(
        ref_trace,
        track_length_m,
        steps,
        Some(ref_meta.lap_time_ms),
    );

    let num_bins = target_resampled.len();
    let mut bins = Vec::with_capacity(num_bins);
    let mut understeer_count = 0usize;
    let mut oversteer_count = 0usize;
    let mut neutral_count = 0usize;

    for (ts, rs) in target_resampled.iter().zip(ref_resampled.iter()) {
        let (handling, _sev) =
            classify_handling(ts.speed_kmh, ts.steer_angle, ts.slip_front, ts.slip_rear);

        match handling {
            HandlingBalance::Understeer => understeer_count += 1,
            HandlingBalance::Oversteer => oversteer_count += 1,
            HandlingBalance::Neutral => neutral_count += 1,
        }

        let delta_ms = (ts.lap_time_ms - rs.lap_time_ms) as f32;
        bins.push(AlignedTraceBin {
            distance_m: round_1(ts.distance_m),
            delta_ms: round_1(delta_ms),
            target_lap_time_ms: ts.lap_time_ms,
            ref_lap_time_ms: rs.lap_time_ms,
            target_speed_kmh: round_1(ts.speed_kmh),
            ref_speed_kmh: round_1(rs.speed_kmh),
            target_gas: round_3(ts.gas),
            ref_gas: round_3(rs.gas),
            target_brake: round_3(ts.brake),
            ref_brake: round_3(rs.brake),
            target_steer: round_3(ts.steer_angle),
            ref_steer: round_3(rs.steer_angle),
            target_g_lat: round_3(ts.acc_g_lat),
            target_g_lon: round_3(ts.acc_g_lon),
            target_x: ts.pos_x,
            target_y: ts.pos_y,
            target_z: ts.pos_z,
            ref_x: rs.pos_x,
            ref_y: rs.pos_y,
            ref_z: rs.pos_z,
            handling,
        });
    }

    let ref_corners = detect_corners(&ref_resampled);
    let canonical_segments = build_canonical_segments(&ref_corners, track_length_m);

    // Build contiguous non-overlapping TrackSegmentAnalysis items (1..=K)
    let mut segments = Vec::with_capacity(canonical_segments.len());
    for (seg_pos, seg_def) in canonical_segments.iter().enumerate() {
        let start_i = if seg_pos == 0 {
            0
        } else {
            distance_to_grid_index(seg_def.start_m, track_length_m, steps)
        };
        let end_i = if seg_pos + 1 == canonical_segments.len() {
            steps
        } else {
            distance_to_grid_index(seg_def.end_m, track_length_m, steps).max(start_i + 1)
        };

        let target_time_ms =
            (bins[end_i].target_lap_time_ms - bins[start_i].target_lap_time_ms).max(0);
        let ref_time_ms = (bins[end_i].ref_lap_time_ms - bins[start_i].ref_lap_time_ms).max(0);
        let delta_ms = (target_time_ms - ref_time_ms) as f32;

        let slice = &bins[start_i..=end_i];
        let target_min_speed = slice
            .iter()
            .map(|b| b.target_speed_kmh)
            .fold(f32::INFINITY, f32::min);
        let ref_min_speed = slice
            .iter()
            .map(|b| b.ref_speed_kmh)
            .fold(f32::INFINITY, f32::min);

        segments.push(TrackSegmentAnalysis {
            segment_index: seg_def.segment_index,
            label: format!("Segmento {}", seg_def.segment_index),
            corner_index: seg_def.corner_index,
            corner_label: seg_def.corner_label.clone(),
            direction: seg_def.direction.clone(),
            start_m: round_1(seg_def.start_m),
            end_m: round_1(seg_def.end_m),
            anchor_m: round_1(seg_def.anchor_m),
            target_time_ms,
            ref_time_ms,
            delta_ms: round_1(delta_ms),
            target_entry_speed_kmh: bins[start_i].target_speed_kmh,
            ref_entry_speed_kmh: bins[start_i].ref_speed_kmh,
            target_min_speed_kmh: round_1(target_min_speed),
            ref_min_speed_kmh: round_1(ref_min_speed),
            target_exit_speed_kmh: bins[end_i].target_speed_kmh,
            ref_exit_speed_kmh: bins[end_i].ref_speed_kmh,
            best_lap_number: None,
        });
    }

    let mut corners = Vec::with_capacity(ref_corners.len());
    for corner in ref_corners {
        // Clamp each corner's delta window strictly inside its canonical segment so adjacent corners never double-count!
        let owning_seg = canonical_segments
            .iter()
            .find(|s| s.corner_index == Some(corner.corner_index))
            .or_else(|| {
                canonical_segments
                    .iter()
                    .find(|s| corner.apex_m >= s.start_m && corner.apex_m <= s.end_m)
            });

        let (seg_min_m, seg_max_m) = owning_seg
            .map(|s| (s.start_m, s.end_m))
            .unwrap_or((0.0, track_length_m));

        let eval_start = (corner.start_m - 120.0).max(seg_min_m);
        let eval_end = (corner.end_m + 60.0).min(seg_max_m).max(eval_start);
        let start_bin = distance_to_grid_index(eval_start, track_length_m, steps);
        let end_bin = distance_to_grid_index(eval_end, track_length_m, steps).max(start_bin);

        let time_loss_ms = bins[end_bin].delta_ms - bins[start_bin].delta_ms;

        let brake_target_m = find_brake_point_m(&target_resampled, corner.apex_m);
        let brake_ref_m = corner.brake_point_m;
        let brake_before_target = brake_target_m.map(|b| round_1((corner.apex_m - b).max(0.0)));
        let brake_before_ref = brake_ref_m.map(|b| round_1((corner.apex_m - b).max(0.0)));
        let brake_diff_m = match (brake_before_target, brake_before_ref) {
            (Some(t), Some(r)) => Some(round_1(t - r)),
            _ => None,
        };

        let c_start_bin = distance_to_grid_index(corner.start_m, track_length_m, steps);
        let c_end_bin =
            distance_to_grid_index(corner.end_m, track_length_m, steps).max(c_start_bin);

        let min_speed_target = bins[c_start_bin..=c_end_bin]
            .iter()
            .map(|b| b.target_speed_kmh)
            .fold(f32::INFINITY, f32::min);
        let min_speed_ref = bins[c_start_bin..=c_end_bin]
            .iter()
            .map(|b| b.ref_speed_kmh)
            .fold(f32::INFINITY, f32::min);
        let min_speed_diff = min_speed_target - min_speed_ref;

        let throttle_target_m = find_throttle_point_m(&target_resampled, corner.apex_m);
        let throttle_diff_m = match (throttle_target_m, corner.throttle_point_m) {
            (Some(t), Some(r)) => Some(round_1(t - r)),
            _ => None,
        };

        let mut u_hits = 0usize;
        let mut o_hits = 0usize;
        let mut max_sev = 0u8;
        for ts in &target_resampled[c_start_bin..=c_end_bin] {
            let (bal, sev) =
                classify_handling(ts.speed_kmh, ts.steer_angle, ts.slip_front, ts.slip_rear);
            match bal {
                HandlingBalance::Understeer => {
                    u_hits += 1;
                    max_sev = max_sev.max(sev);
                }
                HandlingBalance::Oversteer => {
                    o_hits += 1;
                    max_sev = max_sev.max(sev);
                }
                HandlingBalance::Neutral => {}
            }
        }
        let handling_issue = if u_hits > 0 && u_hits >= o_hits {
            HandlingBalance::Understeer
        } else if o_hits > 0 {
            HandlingBalance::Oversteer
        } else {
            HandlingBalance::Neutral
        };

        let diagnosis = build_corner_diagnosis(
            time_loss_ms,
            brake_diff_m,
            min_speed_diff,
            throttle_diff_m,
            handling_issue,
        );

        corners.push(CornerLossInsight {
            corner_index: corner.corner_index,
            label: corner.label,
            direction: corner.direction,
            start_m: round_1(corner.start_m),
            apex_m: round_1(corner.apex_m),
            end_m: round_1(corner.end_m),
            time_loss_ms: round_1(time_loss_ms),
            brake_before_apex_target_m: brake_before_target,
            brake_before_apex_ref_m: brake_before_ref,
            brake_diff_m,
            min_speed_target_kmh: round_1(min_speed_target),
            min_speed_ref_kmh: round_1(min_speed_ref),
            min_speed_diff_kmh: round_1(min_speed_diff),
            throttle_diff_m,
            handling_issue,
            handling_severity_pct: max_sev,
            diagnosis,
        });
    }

    corners.sort_by(|a, b| b.time_loss_ms.total_cmp(&a.time_loss_ms));

    let track_ribbon = synthesize_ribbon_from_bins(&bins);
    let total_bins = num_bins as f32;
    Ok(LapComparisonResult {
        target_label: target_meta.label.clone(),
        ref_label: ref_meta.label.clone(),
        target_lap_ms: target_meta.lap_time_ms,
        ref_lap_ms: ref_meta.lap_time_ms,
        total_delta_ms: target_meta.lap_time_ms - ref_meta.lap_time_ms,
        track_length_m: round_1(track_length_m),
        compatibility,
        bins,
        track_ribbon,
        corners,
        segments,
        theoretical_best: TheoreticalBestSummary::default(),
        understeer_pct: round_1((understeer_count as f32 / total_bins) * 100.0),
        oversteer_pct: round_1((oversteer_count as f32 / total_bins) * 100.0),
        neutral_pct: round_1((neutral_count as f32 / total_bins) * 100.0),
    })
}

pub fn evaluate_live_corner(
    frame: &TelemetryFrame,
    ref_trace: &[TraceSample],
    ref_corners: &[DetectedCorner],
    ref_label: &str,
) -> Option<LiveCornerFeedback> {
    if ref_corners.is_empty() || frame.track_length_m <= 100.0 {
        return None;
    }
    let current_d = frame.normalized_spline_pos.clamp(0.0, 1.0) * frame.track_length_m;
    let next_corner = ref_corners
        .iter()
        .find(|c| c.apex_m >= current_d)
        .unwrap_or(&ref_corners[0]);

    let meters_to_apex = if next_corner.apex_m >= current_d {
        next_corner.apex_m - current_d
    } else {
        (frame.track_length_m - current_d) + next_corner.apex_m
    };

    let delta_vs_ref_ms = if ref_trace.len() >= 2 && frame.current_lap_ms > 0 {
        let mut cursor = 0usize;
        let rs = interpolate_trace_at(ref_trace, current_d, &mut cursor);
        Some(frame.current_lap_ms - rs.lap_time_ms)
    } else {
        None
    };

    let slip_f = (frame.wheel_slip.fl.unwrap_or(0.0) + frame.wheel_slip.fr.unwrap_or(0.0)) * 0.5;
    let slip_r = (frame.wheel_slip.rl.unwrap_or(0.0) + frame.wheel_slip.rr.unwrap_or(0.0)) * 0.5;
    let (handling, severity_pct) =
        classify_handling(frame.speed_kmh, frame.steer_angle, slip_f, slip_r);

    Some(LiveCornerFeedback {
        next_corner_label: next_corner.label.clone(),
        meters_to_apex: round_1(meters_to_apex),
        delta_vs_ref_ms,
        handling,
        severity_pct,
        reference_label: ref_label.to_string(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::models::SetupCompatibility;

    fn make_trace(brake_start: f32, time_penalty_per_m: f32, slip_f: f32) -> Vec<TraceSample> {
        let mut out = Vec::new();
        for i in 0..=200 {
            let d = (i * 5) as f32;
            let in_brake = d >= brake_start && d <= 430.0;
            let in_corner = (420.0..=520.0).contains(&d);
            let extra = if d > brake_start {
                (d - brake_start).min(300.0) * time_penalty_per_m
            } else {
                0.0
            };
            out.push(TraceSample {
                distance_m: d,
                normalized_pos: d / 1000.0,
                lap_time_ms: (d * 18.0 + extra) as i32,
                speed_kmh: if in_corner {
                    if time_penalty_per_m > 0.0 { 102.0 } else { 112.0 }
                } else {
                    235.0
                },
                gas: if in_brake { 0.0 } else { 0.9 },
                brake: if in_brake { 0.8 } else { 0.0 },
                steer_angle: if in_corner { 0.48 } else { 0.0 },
                acc_g_lat: if in_corner { 1.4 } else { 0.05 },
                acc_g_lon: if in_brake { -1.2 } else { 0.1 },
                slip_front: if in_corner { slip_f } else { 0.03 },
                slip_rear: 0.05,
                pos_x: d,
                pos_y: 0.0,
                pos_z: if in_corner { 15.0 } else { 0.0 },
                gear: 3,
            });
        }
        out
    }

    #[test]
    fn compares_laps_and_reports_braking_meters_and_time_loss() {
        let ref_trace = make_trace(310.0, 0.0, 0.07);
        let target_trace = make_trace(280.0, 1.2, 0.25);

        let compat = CompatibilityReport {
            status: SetupCompatibility::ExactSetupMatch,
            headline: "Mismo coche, circuito y setup".into(),
            notices: Vec::new(),
        };
        let result = compare_traces(
            &CompareLapMeta {
                label: "Vuelta 2".into(),
                lap_time_ms: 18_360,
                track_length_m: 1000.0,
            },
            &target_trace,
            &CompareLapMeta {
                label: "Ref FDA".into(),
                lap_time_ms: 18_000,
                track_length_m: 1000.0,
            },
            &ref_trace,
            compat,
        )
        .unwrap();

        assert_eq!(result.corners.len(), 1);
        assert_eq!(result.segments.len(), 3);
        let seg_delta_sum: f32 = result.segments.iter().map(|s| s.delta_ms).sum();
        assert!((seg_delta_sum - (result.total_delta_ms as f32)).abs() < 2.0);

        let c = &result.corners[0];
        assert!(c.time_loss_ms > 200.0);
        assert_eq!(c.brake_diff_m, Some(30.0));
        assert_eq!(c.handling_issue, HandlingBalance::Understeer);
        assert!(result.understeer_pct > 0.0);
        assert!(c.diagnosis.contains("30 m antes"));
    }

    #[test]
    fn prevents_double_counting_large_stop_between_adjacent_corners() {
        // Two close corners at 260m and 440m; driver stops for +300s at 335m between them.
        let mut ref_trace = Vec::new();
        let mut target_trace = Vec::new();
        for i in 0..=200 {
            let d = (i * 5) as f32;
            let in_c1 = (220.0..=300.0).contains(&d);
            let in_c2 = (400.0..=480.0).contains(&d);
            let in_corner = in_c1 || in_c2;
            let base_t = (d * 18.0) as i32;
            let stop_penalty = if d >= 335.0 { 300_000 } else { 0 };

            let make = |t_ms: i32| TraceSample {
                distance_m: d,
                normalized_pos: d / 1000.0,
                lap_time_ms: t_ms,
                speed_kmh: if in_corner { 95.0 } else { 210.0 },
                gas: if in_corner { 0.3 } else { 1.0 },
                brake: 0.0,
                steer_angle: if in_corner { 0.45 } else { 0.0 },
                acc_g_lat: if in_corner { 1.3 } else { 0.02 },
                acc_g_lon: 0.0,
                slip_front: 0.04,
                slip_rear: 0.04,
                pos_x: d,
                pos_y: 0.0,
                pos_z: 0.0,
                gear: 3,
            };
            ref_trace.push(make(base_t));
            target_trace.push(make(base_t + stop_penalty));
        }

        let result = compare_traces(
            &CompareLapMeta {
                label: "Vta 4".into(),
                lap_time_ms: 318_000,
                track_length_m: 1000.0,
            },
            &target_trace,
            &CompareLapMeta {
                label: "Vta 3".into(),
                lap_time_ms: 18_000,
                track_length_m: 1000.0,
            },
            &ref_trace,
            CompatibilityReport {
                status: SetupCompatibility::ExactSetupMatch,
                headline: "Test".into(),
                notices: Vec::new(),
            },
        )
        .unwrap();

        assert_eq!(result.corners.len(), 2);
        let sum_corner_losses: f32 = result.corners.iter().map(|c| c.time_loss_ms).sum();
        assert!(
            sum_corner_losses <= 305_000.0,
            "300s stop must never be double-counted across both corners (got {sum_corner_losses})"
        );
    }
}
