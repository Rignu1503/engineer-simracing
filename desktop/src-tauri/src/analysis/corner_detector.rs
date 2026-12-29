//! Pure deterministic corner detection from real lateral G and steering traces.

use crate::core::models::{DetectedCorner, TraceSample};

const CORNER_G_LAT_THRESHOLD: f32 = 0.60;
const CORNER_STEER_THRESHOLD: f32 = 0.14;
const MIN_CORNER_SPEED_KMH: f32 = 35.0;
const MAX_GAP_MERGE_M: f32 = 45.0;
const MIN_CORNER_SPAN_M: f32 = 30.0;
const BRAKE_LOOKBACK_M: f32 = 220.0;
const THROTTLE_LOOKAHEAD_M: f32 = 140.0;
const BRAKE_ON_THRESHOLD: f32 = 0.15;
const THROTTLE_ON_THRESHOLD: f32 = 0.60;

fn is_cornering(sample: &TraceSample) -> bool {
    sample.speed_kmh >= MIN_CORNER_SPEED_KMH
        && (sample.acc_g_lat.abs() >= CORNER_G_LAT_THRESHOLD
            || sample.steer_angle.abs() >= CORNER_STEER_THRESHOLD)
}

pub fn find_brake_point_m(trace: &[TraceSample], apex_m: f32) -> Option<f32> {
    let window_start = (apex_m - BRAKE_LOOKBACK_M).max(0.0);
    trace
        .iter()
        .find(|s| s.distance_m >= window_start && s.distance_m <= apex_m && s.brake >= BRAKE_ON_THRESHOLD)
        .map(|s| s.distance_m)
}

pub fn find_throttle_point_m(trace: &[TraceSample], apex_m: f32) -> Option<f32> {
    let window_end = apex_m + THROTTLE_LOOKAHEAD_M;
    trace
        .iter()
        .find(|s| s.distance_m >= apex_m && s.distance_m <= window_end && s.gas >= THROTTLE_ON_THRESHOLD)
        .map(|s| s.distance_m)
}

pub fn detect_corners(trace: &[TraceSample]) -> Vec<DetectedCorner> {
    if trace.len() < 10 {
        return Vec::new();
    }

    let mut raw_ranges: Vec<(usize, usize)> = Vec::new();
    let mut active_start: Option<usize> = None;

    for (idx, sample) in trace.iter().enumerate() {
        if is_cornering(sample) {
            if active_start.is_none() {
                active_start = Some(idx);
            }
        } else if let Some(start) = active_start {
            raw_ranges.push((start, idx.saturating_sub(1)));
            active_start = None;
        }
    }
    if let Some(start) = active_start {
        raw_ranges.push((start, trace.len() - 1));
    }

    // Merge micro-gaps shorter than MAX_GAP_MERGE_M (e.g. curbs or brief weight transfer).
    let mut merged: Vec<(usize, usize)> = Vec::new();
    for (start, end) in raw_ranges {
        if let Some(last) = merged.last_mut() {
            let gap = trace[start].distance_m - trace[last.1].distance_m;
            if gap <= MAX_GAP_MERGE_M {
                last.1 = end;
                continue;
            }
        }
        merged.push((start, end));
    }

    let mut corners = Vec::new();
    for (start_idx, end_idx) in merged {
        let start_m = trace[start_idx].distance_m;
        let end_m = trace[end_idx].distance_m;
        if end_m - start_m < MIN_CORNER_SPAN_M {
            continue;
        }

        let slice = &trace[start_idx..=end_idx];
        let apex_sample = slice
            .iter()
            .min_by(|a, b| a.speed_kmh.total_cmp(&b.speed_kmh))
            .unwrap_or(&trace[start_idx]);
        let apex_m = apex_sample.distance_m;

        let steer_sum: f32 = slice.iter().map(|s| s.steer_angle).sum();
        let g_sum: f32 = slice.iter().map(|s| s.acc_g_lat).sum();
        let direction_sign = if steer_sum.abs() > 0.05 { steer_sum } else { g_sum };
        let direction = if direction_sign >= 0.0 {
            "Derecha"
        } else {
            "Izquierda"
        };

        let peak_g_lat = slice
            .iter()
            .map(|s| s.acc_g_lat.abs())
            .fold(0.0_f32, f32::max);

        let corner_index = corners.len() + 1;
        corners.push(DetectedCorner {
            corner_index,
            label: format!("Curva {corner_index}"),
            direction: direction.to_string(),
            start_m,
            apex_m,
            end_m,
            peak_g_lat: (peak_g_lat * 100.0).round() / 100.0,
            brake_point_m: find_brake_point_m(trace, apex_m),
            throttle_point_m: find_throttle_point_m(trace, apex_m),
        });
    }

    corners
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample(dist: f32, speed: f32, brake: f32, gas: f32, steer: f32, g_lat: f32) -> TraceSample {
        TraceSample {
            distance_m: dist,
            normalized_pos: dist / 1000.0,
            lap_time_ms: (dist * 18.0) as i32,
            speed_kmh: speed,
            gas,
            brake,
            steer_angle: steer,
            acc_g_lat: g_lat,
            acc_g_lon: 0.0,
            slip_front: 0.05,
            slip_rear: 0.05,
            pos_x: dist,
            pos_y: 0.0,
            pos_z: 0.0,
            gear: 3,
        }
    }

    #[test]
    fn detects_corner_apex_brake_and_throttle_points() {
        let mut trace = Vec::new();
        for i in 0..=100 {
            let d = (i * 10) as f32;
            if (250.0..=360.0).contains(&d) {
                trace.push(sample(d, 220.0 - (d - 250.0) * 0.8, 0.85, 0.0, 0.0, 0.1));
            } else if (370.0..=520.0).contains(&d) {
                let speed = if d == 440.0 { 95.0 } else { 115.0 };
                let gas = if d >= 480.0 { 0.8 } else { 0.2 };
                trace.push(sample(d, speed, 0.0, gas, 0.45, 1.35));
            } else {
                trace.push(sample(d, 240.0, 0.0, 1.0, 0.0, 0.05));
            }
        }

        let corners = detect_corners(&trace);
        assert_eq!(corners.len(), 1);
        let c = &corners[0];
        assert_eq!(c.label, "Curva 1");
        assert_eq!(c.direction, "Derecha");
        assert_eq!(c.apex_m, 440.0);
        assert_eq!(c.brake_point_m, Some(250.0));
        assert_eq!(c.throttle_point_m, Some(480.0));
    }
}
