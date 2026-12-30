//! Canonical non-overlapping track segmentation and Theoretical Best (Optimal Lap) compositor.
//!
//! Partitions `[0.0, track_length_m]` into contiguous segments `S_1 .. S_K` without overlap
//! so segment time deltas telescope cleanly to the total lap delta, and synthesizes an optimal
//! composite reference trace from the fastest clean segments across recorded laps.

use std::f32::consts::PI;

use crate::core::models::{
    DetectedCorner, StoredLapRecord, TheoreticalBestSummary, TraceSample,
};

use super::corner_detector::detect_corners;

pub const DEFAULT_GRID_STEP_M: f32 = 5.0;
const MAX_UNIFORM_GRID_STEPS: usize = 5000;
const MIN_UNIFORM_GRID_STEPS: usize = 20;
const MIN_SEGMENT_SPAN_M: f32 = 25.0;
const MAX_PLAUSIBLE_AVG_SPEED_KMH: f32 = 430.0;

#[derive(Debug, Clone)]
pub struct CanonicalSegmentDef {
    pub segment_index: usize,
    pub start_m: f32,
    pub end_m: f32,
    pub anchor_m: f32,
    pub corner_index: Option<usize>,
    pub corner_label: Option<String>,
    pub direction: Option<String>,
}

pub struct SynthesizedTheoreticalBest {
    pub theoretical_lap_ms: i32,
    pub personal_best_lap_ms: i32,
    pub track_length_m: f32,
    pub composite_trace: Vec<TraceSample>,
    pub segment_winner_laps: Vec<Option<i32>>,
    pub source_lap_count: usize,
}

fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

fn catmull_rom_1d(p0: f32, p1: f32, p2: f32, p3: f32, t: f32) -> f32 {
    let v0 = (p2 - p0) * 0.5;
    let v1 = (p3 - p1) * 0.5;
    let t2 = t * t;
    let t3 = t2 * t;
    (2.0 * p1 - 2.0 * p2 + v0 + v1) * t3 + (-3.0 * p1 + 3.0 * p2 - 2.0 * v0 - v1) * t2 + v0 * t + p1
}

/// Computes the number of intervals `N` for a uniform distance grid `0 ..= track_length_m`
/// (returning `N + 1` sample points from `0.0` through `track_length_m` inclusive).
pub fn compute_grid_steps(track_length_m: f32) -> usize {
    ((track_length_m / DEFAULT_GRID_STEP_M).round() as usize)
        .clamp(MIN_UNIFORM_GRID_STEPS, MAX_UNIFORM_GRID_STEPS)
}

pub fn interpolate_trace_at(trace: &[TraceSample], target_d: f32, cursor: &mut usize) -> TraceSample {
    let n = trace.len();
    while *cursor + 1 < n && trace[*cursor + 1].distance_m < target_d {
        *cursor += 1;
    }
    let idx = *cursor;
    let a = &trace[idx];
    if idx + 1 >= n || target_d <= a.distance_m {
        let mut cloned = a.clone();
        cloned.distance_m = target_d;
        return cloned;
    }
    let b = &trace[idx + 1];
    let span = (b.distance_m - a.distance_m).max(1e-4);
    let t = ((target_d - a.distance_m) / span).clamp(0.0, 1.0);

    // Closed-loop aware Catmull-Rom cubic spatial interpolation eliminates chord-cutting sagitta in chicanes
    let is_closed = n >= 16
        && ((trace[0].pos_x - trace[n - 1].pos_x).powi(2)
            + (trace[0].pos_z - trace[n - 1].pos_z).powi(2))
            .sqrt()
            < 65.0;
    let p0 = if idx > 0 {
        &trace[idx - 1]
    } else if is_closed {
        &trace[n - 1]
    } else {
        a
    };
    let p3 = if idx + 2 < n {
        &trace[idx + 2]
    } else if is_closed {
        &trace[0]
    } else {
        b
    };

    let d01 = ((a.pos_x - p0.pos_x).powi(2) + (a.pos_z - p0.pos_z).powi(2)).sqrt();
    let d12 = ((b.pos_x - a.pos_x).powi(2) + (b.pos_z - a.pos_z).powi(2)).sqrt();
    let d23 = ((p3.pos_x - b.pos_x).powi(2) + (p3.pos_z - b.pos_z).powi(2)).sqrt();
    let use_spline = d12 < 32.0 && d01 < 32.0 && d23 < 32.0;

    let (pos_x, pos_y, pos_z) = if use_spline {
        (
            catmull_rom_1d(p0.pos_x, a.pos_x, b.pos_x, p3.pos_x, t),
            catmull_rom_1d(p0.pos_y, a.pos_y, b.pos_y, p3.pos_y, t),
            catmull_rom_1d(p0.pos_z, a.pos_z, b.pos_z, p3.pos_z, t),
        )
    } else {
        (
            lerp(a.pos_x, b.pos_x, t),
            lerp(a.pos_y, b.pos_y, t),
            lerp(a.pos_z, b.pos_z, t),
        )
    };

    TraceSample {
        distance_m: target_d,
        normalized_pos: lerp(a.normalized_pos, b.normalized_pos, t),
        lap_time_ms: lerp(a.lap_time_ms as f32, b.lap_time_ms as f32, t).round() as i32,
        speed_kmh: lerp(a.speed_kmh, b.speed_kmh, t),
        gas: lerp(a.gas, b.gas, t),
        brake: lerp(a.brake, b.brake, t),
        steer_angle: lerp(a.steer_angle, b.steer_angle, t),
        acc_g_lat: lerp(a.acc_g_lat, b.acc_g_lat, t),
        acc_g_lon: lerp(a.acc_g_lon, b.acc_g_lon, t),
        slip_front: lerp(a.slip_front, b.slip_front, t),
        slip_rear: lerp(a.slip_rear, b.slip_rear, t),
        pos_x,
        pos_y,
        pos_z,
        gear: if t < 0.5 { a.gear } else { b.gear },
    }
}

/// Cleans real Assetto Corsa Shared Memory wrap-around boundary stragglers:
/// - Leading samples at `d < 60m` that still carry the previous lap's `iCurrentTime` before AC1 resets to ~0ms.
/// - Trailing samples at `d > track_length_m - 60m` recorded from the pre-start out-lap before crossing the finish line.
pub fn sanitize_lap_trace_samples(
    trace: &[TraceSample],
    track_length_m: f32,
) -> Vec<TraceSample> {
    if trace.len() < 4 {
        return trace.to_vec();
    }

    // 1. Find the earliest interior reference timestamp (first sample in 5m..120m after any >2000ms timer reset drop)
    let head_limit_m = 80.0_f32.min(track_length_m * 0.2);
    let mut start_keep_idx = 0usize;
    for i in 1..trace.len() {
        if trace[i].distance_m > head_limit_m {
            break;
        }
        // Detect AC1 iCurrentTime reset (e.g. 121_037 ms -> 77 ms across start/finish)
        if trace[i - 1].lap_time_ms - trace[i].lap_time_ms > 2_000 {
            start_keep_idx = i;
        }
    }

    // Also drop any remaining leading samples before `start_keep_idx` or with stale clock >> early interior clock
    let early_anchor_ms = trace[start_keep_idx].lap_time_ms;
    let tail_start_m = (track_length_m - 80.0).max(track_length_m * 0.8);

    // Find valid late interior timestamp before the finish-line wrap zone
    let late_interior_ms = trace
        .iter()
        .rev()
        .find(|s| s.distance_m <= tail_start_m && s.distance_m > head_limit_m)
        .map(|s| s.lap_time_ms)
        .unwrap_or(early_anchor_ms);

    let mut cleaned = Vec::with_capacity(trace.len());
    for (idx, s) in trace.iter().enumerate() {
        if idx < start_keep_idx {
            continue;
        }
        if s.distance_m <= head_limit_m && s.lap_time_ms > early_anchor_ms + 15_000 {
            continue;
        }
        // Drop pre-start out-lap stragglers sorted into the tail (whose clock is way below late_interior_ms)
        if s.distance_m >= tail_start_m && s.lap_time_ms + 5_000 < late_interior_ms {
            continue;
        }
        cleaned.push(s.clone());
    }

    if cleaned.len() >= 4 {
        cleaned
    } else {
        trace.to_vec()
    }
}

/// Resamples `trace` onto `steps + 1` uniform points covering `0.0 ..= track_length_m`.
/// When `official_lap_ms > 0`, normalizes elapsed timestamps so `out[0].lap_time_ms == 0`
/// and `out[steps].lap_time_ms == official_lap_ms`, guaranteeing telescoping segment sums.
pub fn resample_trace_uniform(
    raw_trace: &[TraceSample],
    track_length_m: f32,
    steps: usize,
    official_lap_ms: Option<i32>,
) -> Vec<TraceSample> {
    if raw_trace.is_empty() || steps == 0 {
        return Vec::new();
    }
    let cleaned = sanitize_lap_trace_samples(raw_trace, track_length_m);
    let trace = cleaned.as_slice();
    let step_m = track_length_m / (steps as f32);
    let mut cursor = 0usize;
    let mut out = Vec::with_capacity(steps + 1);

    for i in 0..=steps {
        let d = if i == steps {
            track_length_m
        } else {
            (i as f32) * step_m
        };
        let mut s = interpolate_trace_at(trace, d, &mut cursor);
        s.normalized_pos = (d / track_length_m.max(1.0)).clamp(0.0, 1.0);
        out.push(s);
    }

    // Back-extrapolate tiny lead-in [0 .. trace[0].distance_m] using entry speed so d=0 starts near 0 ms
    let first_recorded = &trace[0];
    if first_recorded.distance_m > 0.5 && first_recorded.distance_m < 80.0 {
        let entry_speed_mps = (first_recorded.speed_kmh / 3.6).max(10.0);
        let lead_ms = ((first_recorded.distance_m / entry_speed_mps) * 1000.0).round() as i32;
        let est_t0 = (first_recorded.lap_time_ms - lead_ms).max(0);
        for sample in &mut out {
            if sample.distance_m < first_recorded.distance_m {
                let frac = (sample.distance_m / first_recorded.distance_m).clamp(0.0, 1.0);
                sample.lap_time_ms =
                    est_t0 + ((first_recorded.lap_time_ms - est_t0) as f32 * frac).round() as i32;
            } else {
                break;
            }
        }
    }

    // Extrapolate any tiny tail after the last recorded sample using terminal speed
    if let Some(last_recorded) = trace.last() {
        if last_recorded.distance_m + 1.0 < track_length_m {
            let last_time = last_recorded.lap_time_ms;
            let speed_mps = (last_recorded.speed_kmh / 3.6).max(8.0);
            for sample in &mut out {
                if sample.distance_m > last_recorded.distance_m {
                    let extra_m = sample.distance_m - last_recorded.distance_m;
                    sample.lap_time_ms =
                        last_time + ((extra_m / speed_mps) * 1000.0).round() as i32;
                }
            }
        }
    }

    // Enforce non-decreasing timestamps starting from 0 ms at d = 0.0 m
    let t0 = out[0].lap_time_ms.max(0);
    let first_d = trace[0].distance_m.max(0.0);
    let base_offset = if first_d < 40.0 { t0 } else { 0 };
    let mut prev_t = 0i32;
    for sample in &mut out {
        let shifted = (sample.lap_time_ms - base_offset).max(prev_t);
        sample.lap_time_ms = shifted;
        prev_t = shifted;
    }

    // Only scale to official_lap_ms when the trace's own elapsed duration agrees within 10%
    // (protects against AC1 Hotlap stale `iLastTime` duplicating previous lap's time)
    if let Some(target_total_ms) = official_lap_ms.filter(|&ms| ms > 0) {
        let raw_total = out[steps].lap_time_ms;
        if raw_total > 0 && (raw_total - target_total_ms).abs() <= (target_total_ms / 10).max(1200)
        {
            let scale = (target_total_ms as f64) / (raw_total as f64);
            let mut monotonic_prev = 0i32;
            for (idx, sample) in out.iter_mut().enumerate() {
                let scaled = if idx == steps {
                    target_total_ms
                } else {
                    ((sample.lap_time_ms as f64) * scale).round() as i32
                };
                sample.lap_time_ms = scaled.max(monotonic_prev);
                monotonic_prev = sample.lap_time_ms;
            }
        }
    }

    out
}

/// Partitions `[0.0, track_length_m]` into contiguous, strictly non-overlapping segments.
pub fn build_canonical_segments(
    corners: &[DetectedCorner],
    track_length_m: f32,
) -> Vec<CanonicalSegmentDef> {
    let total_len = track_length_m.max(100.0);
    let mut sorted: Vec<&DetectedCorner> = corners.iter().collect();
    sorted.sort_by(|a, b| a.apex_m.total_cmp(&b.apex_m));

    if sorted.len() >= 2 && total_len >= (sorted.len() as f32 + 1.0) * MIN_SEGMENT_SPAN_M {
        let k = sorted.len();
        let mut bounds = Vec::with_capacity(k + 1);
        bounds.push(0.0_f32);

        for i in 1..k {
            let prev = sorted[i - 1];
            let cur = sorted[i];
            let prev_exit = prev.end_m.clamp(prev.apex_m, cur.apex_m);
            let cur_brake_start = cur
                .brake_point_m
                .map(|b| (b - 30.0).max(0.0))
                .unwrap_or_else(|| (cur.start_m - 40.0).max(0.0));

            let raw_split = if cur_brake_start >= prev_exit {
                // Split in the straight before the next braking point so 100% of braking stays in `cur`
                prev_exit + (cur_brake_start - prev_exit) * 0.65
            } else {
                (prev.apex_m + cur.apex_m) * 0.5
            };

            let min_allowed = bounds[i - 1] + MIN_SEGMENT_SPAN_M;
            let max_allowed = total_len - ((k - i) as f32) * MIN_SEGMENT_SPAN_M;
            bounds.push(raw_split.clamp(min_allowed, max_allowed.max(min_allowed)));
        }
        bounds.push(total_len);

        return (0..k)
            .map(|i| {
                let c = sorted[i];
                let start_m = bounds[i];
                let end_m = bounds[i + 1];
                CanonicalSegmentDef {
                    segment_index: i + 1,
                    start_m,
                    end_m,
                    anchor_m: c.apex_m.clamp(start_m, end_m),
                    corner_index: Some(c.corner_index),
                    corner_label: Some(c.label.clone()),
                    direction: Some(c.direction.clone()),
                }
            })
            .collect();
    }

    if sorted.len() == 1 && total_len >= 300.0 {
        let c = sorted[0];
        let entry_split = c
            .brake_point_m
            .map(|b| b - 40.0)
            .unwrap_or(c.start_m - 60.0)
            .clamp(MIN_SEGMENT_SPAN_M, total_len - 2.0 * MIN_SEGMENT_SPAN_M);
        let exit_split = (c.end_m + 70.0)
            .clamp(entry_split + MIN_SEGMENT_SPAN_M, total_len - MIN_SEGMENT_SPAN_M);

        let mut defs = Vec::with_capacity(3);
        let mut next_idx = 1usize;

        if entry_split >= 60.0 {
            defs.push(CanonicalSegmentDef {
                segment_index: next_idx,
                start_m: 0.0,
                end_m: entry_split,
                anchor_m: entry_split * 0.5,
                corner_index: None,
                corner_label: None,
                direction: None,
            });
            next_idx += 1;
        }

        let c_start = if defs.is_empty() { 0.0 } else { entry_split };
        let has_tail = total_len - exit_split >= 60.0;
        let c_end = if has_tail { exit_split } else { total_len };

        defs.push(CanonicalSegmentDef {
            segment_index: next_idx,
            start_m: c_start,
            end_m: c_end,
            anchor_m: c.apex_m.clamp(c_start, c_end),
            corner_index: Some(c.corner_index),
            corner_label: Some(c.label.clone()),
            direction: Some(c.direction.clone()),
        });
        next_idx += 1;

        if has_tail {
            defs.push(CanonicalSegmentDef {
                segment_index: next_idx,
                start_m: exit_split,
                end_m: total_len,
                anchor_m: (exit_split + total_len) * 0.5,
                corner_index: None,
                corner_label: None,
                direction: None,
            });
        }
        return defs;
    }

    let sector_count = if total_len < 600.0 { 4 } else { 8 };
    let step = total_len / (sector_count as f32);
    (0..sector_count)
        .map(|i| {
            let start_m = (i as f32) * step;
            let end_m = if i + 1 == sector_count {
                total_len
            } else {
                ((i + 1) as f32) * step
            };
            let matched = sorted
                .iter()
                .find(|c| c.apex_m >= start_m && c.apex_m <= end_m)
                .copied();
            CanonicalSegmentDef {
                segment_index: i + 1,
                start_m,
                end_m,
                anchor_m: matched.map(|c| c.apex_m).unwrap_or((start_m + end_m) * 0.5),
                corner_index: matched.map(|c| c.corner_index),
                corner_label: matched.map(|c| c.label.clone()),
                direction: matched.map(|c| c.direction.clone()),
            }
        })
        .collect()
}

pub fn distance_to_grid_index(distance_m: f32, track_length_m: f32, steps: usize) -> usize {
    if track_length_m <= 0.0 || steps == 0 {
        return 0;
    }
    let ratio = (distance_m / track_length_m).clamp(0.0, 1.0);
    ((ratio * (steps as f32)).round() as usize).min(steps)
}

/// Synthesizes the Theoretical Best (Optimal Lap) from clean candidate laps of the same car/track.
pub fn synthesize_theoretical_best(
    candidates: &[(StoredLapRecord, Vec<TraceSample>)],
) -> Option<SynthesizedTheoreticalBest> {
    let valid: Vec<&(StoredLapRecord, Vec<TraceSample>)> = candidates
        .iter()
        .filter(|(rec, trace)| rec.is_valid_for_pace && rec.lap_time_ms > 0 && trace.len() >= 10)
        .collect();
    if valid.is_empty() {
        return None;
    }

    let skeleton = valid
        .iter()
        .min_by_key(|(rec, _)| rec.lap_time_ms)
        .copied()?;
    let pb_lap_ms = skeleton.0.lap_time_ms;
    let track_length_m = skeleton
        .0
        .track_length_m
        .max(
            skeleton
                .1
                .last()
                .map(|s| s.distance_m)
                .unwrap_or(0.0),
        );
    if track_length_m <= 50.0 {
        return None;
    }

    let steps = compute_grid_steps(track_length_m);
    let skeleton_grid =
        resample_trace_uniform(&skeleton.1, track_length_m, steps, Some(skeleton.0.lap_time_ms));
    let corners = detect_corners(&skeleton_grid);
    let segments = build_canonical_segments(&corners, track_length_m);

    // Filter candidate laps that completed at least 88% of track length so incomplete traces never skew sectors
    let resampled_candidates: Vec<(i32, Vec<TraceSample>)> = valid
        .iter()
        .filter(|(_, trace)| {
            trace
                .last()
                .is_some_and(|last| last.distance_m >= track_length_m * 0.88)
        })
        .map(|(rec, trace)| {
            (
                rec.lap_number,
                resample_trace_uniform(trace, track_length_m, steps, Some(rec.lap_time_ms)),
            )
        })
        .collect();

    if resampled_candidates.is_empty() {
        return Some(SynthesizedTheoreticalBest {
            theoretical_lap_ms: pb_lap_ms,
            personal_best_lap_ms: pb_lap_ms,
            track_length_m,
            composite_trace: skeleton_grid,
            segment_winner_laps: vec![Some(skeleton.0.lap_number); segments.len()],
            source_lap_count: 1,
        });
    }

    let mut composite = skeleton_grid.clone();
    let mut winner_laps = Vec::with_capacity(segments.len());
    let mut seg_boundaries = Vec::with_capacity(segments.len());
    let mut running_time_ms = 0i32;

    for (seg_idx, seg) in segments.iter().enumerate() {
        let start_i = if seg_idx == 0 {
            0
        } else {
            distance_to_grid_index(seg.start_m, track_length_m, steps)
        };
        let end_i = if seg_idx + 1 == segments.len() {
            steps
        } else {
            distance_to_grid_index(seg.end_m, track_length_m, steps).max(start_i + 1)
        };
        let span_m = (composite[end_i].distance_m - composite[start_i].distance_m).max(1.0);
        let min_plausible_ms =
            ((span_m / (MAX_PLAUSIBLE_AVG_SPEED_KMH / 3.6)) * 1000.0).floor() as i32;

        let mut best_cand_idx = 0usize;
        let mut best_seg_ms = i32::MAX;

        for (c_idx, (_lap_num, grid)) in resampled_candidates.iter().enumerate() {
            let dt = grid[end_i].lap_time_ms - grid[start_i].lap_time_ms;
            if dt >= min_plausible_ms.max(1) && dt < best_seg_ms {
                best_seg_ms = dt;
                best_cand_idx = c_idx;
            }
        }

        let (win_lap_num, win_grid) = &resampled_candidates[best_cand_idx];
        let win_start_t = win_grid[start_i].lap_time_ms;
        let seg_start_running = running_time_ms;

        for i in start_i..=end_i {
            if i == start_i && seg_idx > 0 {
                // Keep exact continuity with previous segment's endpoint timestamp
                continue;
            }
            let mut sample = win_grid[i].clone();
            let local_dt = (win_grid[i].lap_time_ms - win_start_t).max(0);
            sample.lap_time_ms = seg_start_running + local_dt;
            composite[i] = sample;
        }

        let actual_dt = if best_seg_ms < i32::MAX {
            best_seg_ms
        } else {
            (win_grid[end_i].lap_time_ms - win_start_t).max(1)
        };
        running_time_ms = seg_start_running + actual_dt;
        composite[end_i].lap_time_ms = running_time_ms;
        winner_laps.push(Some(*win_lap_num));
        seg_boundaries.push((start_i, end_i, best_cand_idx));
    }

    // Smooth 3-bin (~15 m) cosine blend on 3D coordinates across segment seams from different laps
    for w in 1..seg_boundaries.len() {
        let (_prev_s, seam_i, prev_winner) = seg_boundaries[w - 1];
        let (_cur_s, cur_e, cur_winner) = seg_boundaries[w];
        if prev_winner == cur_winner {
            continue;
        }
        let prev_grid = &resampled_candidates[prev_winner].1;
        let cur_grid = &resampled_candidates[cur_winner].1;
        let blend_bins = 3usize.min(cur_e.saturating_sub(seam_i));
        for offset in 0..=blend_bins {
            let idx = seam_i + offset;
            let phase = (offset as f32) / ((blend_bins + 1) as f32);
            let alpha = 0.5 - 0.5 * (phase * PI).cos();
            composite[idx].pos_x = lerp(prev_grid[idx].pos_x, cur_grid[idx].pos_x, alpha);
            composite[idx].pos_y = lerp(prev_grid[idx].pos_y, cur_grid[idx].pos_y, alpha);
            composite[idx].pos_z = lerp(prev_grid[idx].pos_z, cur_grid[idx].pos_z, alpha);
        }
    }

    Some(SynthesizedTheoreticalBest {
        theoretical_lap_ms: running_time_ms.min(pb_lap_ms),
        personal_best_lap_ms: pb_lap_ms,
        track_length_m,
        composite_trace: composite,
        segment_winner_laps: winner_laps,
        source_lap_count: resampled_candidates.len(),
    })
}

pub fn build_theoretical_summary(
    synthesized: Option<&SynthesizedTheoreticalBest>,
    target_lap_ms: i32,
    scope_label: &str,
) -> TheoreticalBestSummary {
    let Some(theo) = synthesized else {
        return TheoreticalBestSummary::default();
    };
    TheoreticalBestSummary {
        available: true,
        theoretical_lap_ms: Some(theo.theoretical_lap_ms),
        personal_best_lap_ms: Some(theo.personal_best_lap_ms),
        potential_gain_vs_target_ms: Some((target_lap_ms - theo.theoretical_lap_ms).max(0)),
        potential_gain_vs_pb_ms: Some((theo.personal_best_lap_ms - theo.theoretical_lap_ms).max(0)),
        source_lap_count: theo.source_lap_count,
        scope_label: scope_label.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn make_candidate_lap(
        id: i64,
        lap_number: i32,
        seg_rates_ms_per_m: [f32; 3],
    ) -> (StoredLapRecord, Vec<TraceSample>) {
        let track_len = 1500.0_f32;
        let mut samples = Vec::new();
        let mut elapsed = 0.0_f32;

        for i in 0..=300 {
            let d = (i * 5) as f32;
            if i > 0 {
                let rate = if d <= 500.0 {
                    seg_rates_ms_per_m[0]
                } else if d <= 1000.0 {
                    seg_rates_ms_per_m[1]
                } else {
                    seg_rates_ms_per_m[2]
                };
                elapsed += 5.0 * rate;
            }
            // Place 3 distinct corners at 250m, 750m, 1250m so canonical segmentation finds 3 segments
            let in_c1 = (200.0..=300.0).contains(&d);
            let in_c2 = (700.0..=800.0).contains(&d);
            let in_c3 = (1200.0..=1300.0).contains(&d);
            let in_corner = in_c1 || in_c2 || in_c3;

            samples.push(TraceSample {
                distance_m: d,
                normalized_pos: d / track_len,
                lap_time_ms: elapsed.round() as i32,
                speed_kmh: if in_corner { 105.0 } else { 220.0 },
                gas: if in_corner { 0.4 } else { 1.0 },
                brake: if (150.0..200.0).contains(&d)
                    || (650.0..700.0).contains(&d)
                    || (1150.0..1200.0).contains(&d)
                {
                    0.85
                } else {
                    0.0
                },
                steer_angle: if in_corner { 0.42 } else { 0.0 },
                acc_g_lat: if in_corner { 1.35 } else { 0.02 },
                acc_g_lon: 0.0,
                slip_front: 0.05,
                slip_rear: 0.05,
                pos_x: d,
                pos_y: 12.0,
                pos_z: (lap_number as f32) * 0.8,
                gear: 4,
            });
        }

        let total_ms = samples.last().unwrap().lap_time_ms;
        let rec = StoredLapRecord {
            id,
            session_id: 1,
            lap_number,
            lap_time_ms: total_ms,
            tyre_compound: "Medium".into(),
            is_valid_for_pace: true,
            fuel_used_liters: Some(2.4),
            track_length_m: track_len,
            has_trace: true,
            recorded_at_ms: id * 1000,
            driver_name: "Piloto FDA".into(),
            car_model: "gt3".into(),
            track_name: "nurburgring".into(),
            track_config: "gp".into(),
            session_type: "PRACTICE".into(),
            road_temp_c: Some(26.0),
            setup_name: Some("base".into()),
            setup_chassis_hash: Some("chassis_1".into()),
            setup_trim_hash: Some("trim_1".into()),
        };
        (rec, samples)
    }

    #[test]
    fn canonical_segments_partition_full_track_without_overlap() {
        let (_rec, trace) = make_candidate_lap(1, 1, [16.0, 16.0, 16.0]);
        let corners = detect_corners(&trace);
        assert_eq!(corners.len(), 3);

        let segments = build_canonical_segments(&corners, 1500.0);
        assert_eq!(segments.len(), 3);
        assert_eq!(segments[0].start_m, 0.0);
        assert_eq!(segments[2].end_m, 1500.0);
        for pair in segments.windows(2) {
            assert!(
                (pair[0].end_m - pair[1].start_m).abs() < 1e-4,
                "segments must meet contiguously without overlap"
            );
            assert!(pair[0].end_m > pair[0].start_m);
        }
    }

    #[test]
    fn synthesizes_theoretical_best_stitching_fastest_lap_per_segment() {
        // Lap 1 fastest in Seg 1 (14 ms/m), Lap 2 fastest in Seg 2 (14 ms/m), Lap 3 fastest in Seg 3 (14 ms/m)
        let lap1 = make_candidate_lap(1, 1, [14.0, 18.0, 18.0]);
        let lap2 = make_candidate_lap(2, 2, [18.0, 14.0, 18.0]);
        let lap3 = make_candidate_lap(3, 3, [18.0, 18.0, 14.0]);

        let pb_ms = lap1.0.lap_time_ms.min(lap2.0.lap_time_ms).min(lap3.0.lap_time_ms);
        let synth = synthesize_theoretical_best(&[lap1, lap2, lap3]).expect("synthesized");

        assert!(
            synth.theoretical_lap_ms < pb_ms - 2500,
            "expected theoretical {} << pb {}",
            synth.theoretical_lap_ms,
            pb_ms
        );
        assert_eq!(synth.segment_winner_laps, vec![Some(1), Some(2), Some(3)]);
        assert_eq!(
            synth.composite_trace.last().unwrap().lap_time_ms,
            synth.theoretical_lap_ms
        );

        // Verify monotonic timestamps & smooth spatial blending (no >1.5m jump between adjacent 5m bins)
        for pair in synth.composite_trace.windows(2) {
            assert!(pair[1].lap_time_ms >= pair[0].lap_time_ms);
            assert!((pair[1].pos_z - pair[0].pos_z).abs() < 1.5);
        }
    }

    #[test]
    fn sanitizes_ac1_finish_line_stale_clock_and_outlap_tail_stragglers() {
        let (rec, mut trace) = make_candidate_lap(10, 3, [16.0, 16.0, 16.0]);
        let true_lap_ms = rec.lap_time_ms;
        // Inject real AC1 Shared Memory artifacts observed on Nürburgring Hotlap:
        // 1) Stale previous-lap iCurrentTime at d=0.0m and d=1.5m before timer resets to 80ms at d=5.0m
        trace[0].lap_time_ms = 121_037;
        trace.insert(
            1,
            TraceSample {
                distance_m: 1.5,
                lap_time_ms: 123_684,
                ..trace[0].clone()
            },
        );
        // 2) Pre-start out-lap sample sorted near the finish line (d=1497m with old clock 68_853ms -> 5_000ms)
        trace.insert(
            trace.len() - 1,
            TraceSample {
                distance_m: 1497.5,
                lap_time_ms: 4_200,
                ..trace[0].clone()
            },
        );

        let grid = resample_trace_uniform(&trace, 1500.0, 300, Some(true_lap_ms));
        assert_eq!(grid[0].lap_time_ms, 0);
        assert!(
            (grid.last().unwrap().lap_time_ms - true_lap_ms).abs() <= 50,
            "expected full ~{true_lap_ms}ms lap duration after sanitizing stale boundary clocks, got {}",
            grid.last().unwrap().lap_time_ms
        );
        assert!(grid[150].lap_time_ms > true_lap_ms / 3);
    }
}
