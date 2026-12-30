//! Calibrated 3D/2D track geometry engine:
//! - Parses Assetto Corsa `fast_lane.ai` + optional `side_l.csv`/`side_r.csv` track limits.
//! - Calibrates road width envelopes against driven laps (accounting for curb usage & GT3 chassis width).
//! - Synthesizes curvature-informed variable-width track ribbons from multi-lap envelopes when offline.
//! - Projects all 3D trace coordinates onto the exact rendered bilinear asphalt surface to eliminate
//!   Assetto Corsa's `+0.50 m` CoG elevation parallax and crest clipping.

use std::collections::VecDeque;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::UNIX_EPOCH;

use crate::analysis::theoretical_best::interpolate_trace_at;
use crate::core::models::{AlignedTraceBin, TraceSample, TrackRibbonPoint};

const MAX_RIBBON_POINTS: usize = 1200;
const DEFAULT_HALF_WIDTH_M: f32 = 6.5;
const MIN_SYNTHETIC_WIDTH_M: f32 = 12.2;
const CAR_HALF_WIDTH_MARGIN_M: f32 = 1.05;
const MAX_AI_CURB_EXPANSION_M: f32 = 4.2;
const MAX_PLAUSIBLE_OFFSET_M: f32 = 18.0;
const SPATIAL_MATCH_THRESHOLD_M: f32 = 38.0;
const MAX_CACHED_TRACK_RIBBONS: usize = 6;

#[derive(Clone, PartialEq, Eq)]
struct TrackRibbonCacheKey {
    path: PathBuf,
    file_len: u64,
    modified_ms: u128,
}

struct CachedTrackRibbon {
    key: TrackRibbonCacheKey,
    ribbon: Arc<[TrackRibbonPoint]>,
}

static RIBBON_CACHE: OnceLock<Mutex<VecDeque<CachedTrackRibbon>>> = OnceLock::new();

fn ribbon_cache() -> &'static Mutex<VecDeque<CachedTrackRibbon>> {
    RIBBON_CACHE.get_or_init(|| Mutex::new(VecDeque::with_capacity(MAX_CACHED_TRACK_RIBBONS)))
}

fn load_or_parse_cached_ai_ribbon(path: &Path) -> Option<Arc<[TrackRibbonPoint]>> {
    let meta = fs::metadata(path).ok()?;
    let modified_ms = meta
        .modified()
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map(|d| d.as_millis())
        .unwrap_or(0);
    let key = TrackRibbonCacheKey {
        path: path.to_path_buf(),
        file_len: meta.len(),
        modified_ms,
    };

    if let Ok(mut cache) = ribbon_cache().lock() {
        if let Some(pos) = cache.iter().position(|entry| entry.key == key) {
            let hit = cache.remove(pos)?;
            let ribbon = Arc::clone(&hit.ribbon);
            cache.push_back(hit);
            return Some(ribbon);
        }
    }

    let bytes = fs::read(path).ok()?;
    let mut nodes = parse_fast_lane_ai_bytes(&bytes)?;
    refine_nodes_with_side_csvs(path, &mut nodes);
    let parsed_vec = ribbon_from_ai_nodes(&nodes);
    if parsed_vec.is_empty() {
        return None;
    }
    let ribbon: Arc<[TrackRibbonPoint]> = Arc::from(parsed_vec);

    if let Ok(mut cache) = ribbon_cache().lock() {
        if let Some(pos) = cache.iter().position(|entry| entry.key == key) {
            cache.remove(pos);
        } else if cache.len() >= MAX_CACHED_TRACK_RIBBONS {
            cache.pop_front();
        }
        cache.push_back(CachedTrackRibbon {
            key,
            ribbon: Arc::clone(&ribbon),
        });
    }

    Some(ribbon)
}

#[derive(Clone, Copy)]
struct RawAiNode {
    pos: [f32; 3],
    distance_m: f32,
    side_left: f32,
    side_right: f32,
    normal: [f32; 3],
}

fn round_2(v: f32) -> f32 {
    (v * 100.0).round() / 100.0
}

fn read_f32_le(buf: &[u8], off: usize) -> f32 {
    f32::from_le_bytes([buf[off], buf[off + 1], buf[off + 2], buf[off + 3]])
}

fn read_i32_le(buf: &[u8], off: usize) -> i32 {
    i32::from_le_bytes([buf[off], buf[off + 1], buf[off + 2], buf[off + 3]])
}

fn cross3(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

fn normalize3(v: [f32; 3], fallback: [f32; 3]) -> [f32; 3] {
    let len = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
    if len > 1e-5 && len.is_finite() {
        [v[0] / len, v[1] / len, v[2] / len]
    } else {
        fallback
    }
}

/// Parses an Assetto Corsa `fast_lane.ai` binary buffer into raw 3D AI spline nodes.
fn parse_fast_lane_ai_bytes(bytes: &[u8]) -> Option<Vec<RawAiNode>> {
    if bytes.len() < 24 {
        return None;
    }
    let header_version = read_i32_le(bytes, 0);
    let count_i32 = read_i32_le(bytes, 4);
    if header_version < 5 || !(16..=150_000).contains(&count_i32) {
        return None;
    }
    let n = count_i32 as usize;
    let points_bytes = n.checked_mul(20)?;
    let extra_header_off = 16usize.checked_add(points_bytes)?;
    if extra_header_off + 4 > bytes.len() {
        return None;
    }

    let extra_count = read_i32_le(bytes, extra_header_off);
    let extra_off = extra_header_off + 4;
    let has_extra = extra_count == count_i32
        && extra_off
            .checked_add(n.checked_mul(72)?)
            .is_some_and(|end| end <= bytes.len());

    let mut nodes = Vec::with_capacity(n);
    for i in 0..n {
        let p_off = 16 + i * 20;
        let x = read_f32_le(bytes, p_off);
        let y = read_f32_le(bytes, p_off + 4);
        let z = read_f32_le(bytes, p_off + 8);
        let dist = read_f32_le(bytes, p_off + 12);
        if !x.is_finite() || !y.is_finite() || !z.is_finite() || !dist.is_finite() {
            continue;
        }

        let (side_left, side_right, normal) = if has_extra {
            let e_off = extra_off + i * 72;
            let sl = read_f32_le(bytes, e_off + 5 * 4);
            let sr = read_f32_le(bytes, e_off + 6 * 4);
            let nx = read_f32_le(bytes, e_off + 9 * 4);
            let ny = read_f32_le(bytes, e_off + 10 * 4);
            let nz = read_f32_le(bytes, e_off + 11 * 4);
            let clean_sl = if sl.is_finite() && sl > 0.5 {
                sl.clamp(1.8, 24.0)
            } else {
                DEFAULT_HALF_WIDTH_M
            };
            let clean_sr = if sr.is_finite() && sr > 0.5 {
                sr.clamp(1.8, 24.0)
            } else {
                DEFAULT_HALF_WIDTH_M
            };
            (
                clean_sl,
                clean_sr,
                normalize3([nx, ny, nz], [0.0, 1.0, 0.0]),
            )
        } else {
            (DEFAULT_HALF_WIDTH_M, DEFAULT_HALF_WIDTH_M, [0.0, 1.0, 0.0])
        };

        nodes.push(RawAiNode {
            pos: [x, y, z],
            distance_m: dist.max(0.0),
            side_left,
            side_right,
            normal,
        });
    }

    (nodes.len() >= 16).then_some(nodes)
}

fn parse_side_csv_points(path: &Path) -> Option<Vec<[f32; 2]>> {
    let text = fs::read_to_string(path).ok()?;
    let mut pts = Vec::new();
    for line in text.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        let mut it = trimmed.split(',').map(str::trim);
        let Some(x) = it.next().and_then(|v| v.parse::<f32>().ok()) else {
            continue;
        };
        let Some(_y) = it.next().and_then(|v| v.parse::<f32>().ok()) else {
            continue;
        };
        let Some(z) = it.next().and_then(|v| v.parse::<f32>().ok()) else {
            continue;
        };
        if x.is_finite() && z.is_finite() {
            pts.push([x, z]);
        }
    }
    (pts.len() >= 16).then_some(pts)
}

/// If the track includes `data/side_l.csv` & `data/side_r.csv`, ensures `side_left`/`side_right`
/// reach the actual physical asphalt boundaries when modder AI corridors were pinched inward.
fn refine_nodes_with_side_csvs(ai_path: &Path, nodes: &mut [RawAiNode]) {
    let Some(layout_dir) = ai_path.parent().and_then(Path::parent) else {
        return;
    };
    let data_dir = layout_dir.join("data");
    let side_l = parse_side_csv_points(&data_dir.join("side_l.csv"));
    let side_r = parse_side_csv_points(&data_dir.join("side_r.csv"));
    if side_l.is_none() && side_r.is_none() {
        return;
    }

    let n = nodes.len();
    for i in 0..n {
        let prev = nodes[(i + n - 2.min(n - 1)) % n].pos;
        let next = nodes[(i + 2) % n].pos;
        let cur = nodes[i];
        let fwd = normalize3(
            [next[0] - prev[0], next[1] - prev[1], next[2] - prev[2]],
            [0.0, 0.0, 1.0],
        );
        let right = normalize3(cross3(fwd, cur.normal), [1.0, 0.0, 0.0]);

        if let Some(ref l_pts) = side_l {
            let approx = (i * l_pts.len()) / n;
            let mut best_lat = None;
            let mut best_d2 = 900.0_f32;
            for off in 0..=28 {
                let idx = (approx + l_pts.len() + off - 14.min(approx + l_pts.len())) % l_pts.len();
                let dx = l_pts[idx][0] - cur.pos[0];
                let dz = l_pts[idx][1] - cur.pos[2];
                let d2 = dx * dx + dz * dz;
                if d2 < best_d2 {
                    best_d2 = d2;
                    best_lat = Some(-(dx * right[0] + dz * right[2]));
                }
            }
            if let Some(lat) = best_lat.filter(|&v| (1.8..=24.0).contains(&v)) {
                nodes[i].side_left = nodes[i].side_left.max(lat);
            }
        }

        if let Some(ref r_pts) = side_r {
            let approx = (i * r_pts.len()) / n;
            let mut best_lat = None;
            let mut best_d2 = 900.0_f32;
            for off in 0..=28 {
                let idx = (approx + r_pts.len() + off - 14.min(approx + r_pts.len())) % r_pts.len();
                let dx = r_pts[idx][0] - cur.pos[0];
                let dz = r_pts[idx][1] - cur.pos[2];
                let d2 = dx * dx + dz * dz;
                if d2 < best_d2 {
                    best_d2 = d2;
                    best_lat = Some(dx * right[0] + dz * right[2]);
                }
            }
            if let Some(lat) = best_lat.filter(|&v| (1.8..=24.0).contains(&v)) {
                nodes[i].side_right = nodes[i].side_right.max(lat);
            }
        }
    }
}

fn locate_fast_lane_ai(ac_install_dir: &str, track_name: &str, track_config: &str) -> Option<PathBuf> {
    let base_str = ac_install_dir.trim();
    let track_clean = track_name.trim();
    if base_str.is_empty()
        || track_clean.is_empty()
        || track_clean.contains("..")
        || track_clean.contains('/')
        || track_clean.contains('\\')
    {
        return None;
    }

    let track_dir = Path::new(base_str)
        .join("content")
        .join("tracks")
        .join(track_clean);
    if !track_dir.is_dir() {
        return None;
    }

    let cfg_clean = track_config.trim();
    if !cfg_clean.is_empty()
        && !cfg_clean.contains("..")
        && !cfg_clean.contains('/')
        && !cfg_clean.contains('\\')
    {
        let configured = track_dir.join(cfg_clean).join("ai").join("fast_lane.ai");
        if configured.is_file() {
            return Some(configured);
        }
    }

    let direct = track_dir.join("ai").join("fast_lane.ai");
    if direct.is_file() {
        return Some(direct);
    }

    let entries = fs::read_dir(&track_dir).ok()?;
    for entry in entries.flatten() {
        let candidate = entry.path().join("ai").join("fast_lane.ai");
        if candidate.is_file() {
            return Some(candidate);
        }
    }
    None
}

pub fn load_disk_track_ribbon(
    ac_install_dir: &str,
    track_name: &str,
    track_config: &str,
) -> Option<Vec<TrackRibbonPoint>> {
    let path = locate_fast_lane_ai(ac_install_dir, track_name, track_config)?;
    let arc = load_or_parse_cached_ai_ribbon(&path)?;
    Some(arc.to_vec())
}

fn ribbon_from_ai_nodes(nodes: &[RawAiNode]) -> Vec<TrackRibbonPoint> {
    let total = nodes.len();
    if total < 4 {
        return Vec::new();
    }

    let stride = (total / MAX_RIBBON_POINTS).max(1);
    let mut out = Vec::with_capacity((total / stride) + 2);

    for idx in (0..total).step_by(stride) {
        let prev = &nodes[(idx + total - 2.min(total - 1)) % total];
        let next = &nodes[(idx + 2) % total];
        let cur = &nodes[idx];

        let fwd = normalize3(
            [
                next.pos[0] - prev.pos[0],
                next.pos[1] - prev.pos[1],
                next.pos[2] - prev.pos[2],
            ],
            [0.0, 0.0, 1.0],
        );
        // Right-handed Y-up: right = normalize(forward x normal)
        let right = normalize3(cross3(fwd, cur.normal), [1.0, 0.0, 0.0]);

        let lx = cur.pos[0] - right[0] * cur.side_left;
        let ly = cur.pos[1] - right[1] * cur.side_left;
        let lz = cur.pos[2] - right[2] * cur.side_left;

        let rx = cur.pos[0] + right[0] * cur.side_right;
        let ry = cur.pos[1] + right[1] * cur.side_right;
        let rz = cur.pos[2] + right[2] * cur.side_right;

        out.push(TrackRibbonPoint {
            distance_m: round_2(cur.distance_m),
            left_x: round_2(lx),
            left_y: round_2(ly),
            left_z: round_2(lz),
            right_x: round_2(rx),
            right_y: round_2(ry),
            right_z: round_2(rz),
            center_x: round_2((lx + rx) * 0.5),
            center_y: round_2((ly + ry) * 0.5),
            center_z: round_2((lz + rz) * 0.5),
        });
    }

    out
}

pub fn ribbon_spatially_matches_bins(ribbon: &[TrackRibbonPoint], bins: &[AlignedTraceBin]) -> bool {
    if ribbon.len() < 8 || bins.len() < 8 {
        return false;
    }
    let probes = 16.min(bins.len());
    let step = (bins.len() / probes).max(1);
    let mut dists = Vec::with_capacity(probes);

    for b in bins.iter().step_by(step).take(probes) {
        let mut min_d2 = f32::INFINITY;
        for r in ribbon {
            let dx = r.center_x - b.ref_x;
            let dz = r.center_z - b.ref_z;
            let d2 = dx * dx + dz * dz;
            if d2 < min_d2 {
                min_d2 = d2;
                if min_d2 <= 4.0 {
                    break;
                }
            }
        }
        dists.push(min_d2.sqrt());
    }

    dists.sort_by(|a, b| a.total_cmp(b));
    let median = dists[dists.len() / 2];
    median <= SPATIAL_MATCH_THRESHOLD_M
}

fn smooth_scalar_ring(values: &[f32], is_closed: bool, radius: usize) -> Vec<f32> {
    let n = values.len();
    if n < 3 || radius == 0 {
        return values.to_vec();
    }
    let mut out = Vec::with_capacity(n);
    for i in 0..n {
        let eff_r = if is_closed {
            radius
        } else {
            radius.min(i).min(n - 1 - i)
        };
        if eff_r == 0 {
            out.push(values[i]);
            continue;
        }
        let mut sum = 0.0_f32;
        let mut w_sum = 0.0_f32;
        for k in -(eff_r as isize)..=(eff_r as isize) {
            let idx = if is_closed {
                (((i as isize + k) % (n as isize) + (n as isize)) % (n as isize)) as usize
            } else {
                (i as isize + k) as usize
            };
            let weight = (eff_r + 1 - k.unsigned_abs()) as f32;
            sum += values[idx] * weight;
            w_sum += weight;
        }
        out.push(sum / w_sum.max(1.0));
    }
    out
}

/// Smoothly expands an AI ribbon's left/right edges wherever real clean laps drove over apex curbs
/// or exit runoff beyond the AI's conservative corridor (within physical curb limits).
fn calibrate_ai_ribbon_with_driven_laps(
    ribbon: &[TrackRibbonPoint],
    bins: &[AlignedTraceBin],
    extra_traces: &[Vec<TraceSample>],
) -> Vec<TrackRibbonPoint> {
    let n = ribbon.len();
    if n < 4 || bins.is_empty() {
        return ribbon.to_vec();
    }

    let is_closed = ((ribbon[0].center_x - ribbon[n - 1].center_x).powi(2)
        + (ribbon[0].center_z - ribbon[n - 1].center_z).powi(2))
        .sqrt()
        < 95.0;

    let mut extra_left = vec![0.0_f32; n];
    let mut extra_right = vec![0.0_f32; n];
    let mut extra_cursors = vec![0usize; extra_traces.len()];
    let mut bin_cursor = 0usize;

    for (i, r) in ribbon.iter().enumerate() {
        let vx = r.right_x - r.left_x;
        let vy = r.right_y - r.left_y;
        let vz = r.right_z - r.left_z;
        let width_xz = (vx * vx + vz * vz).sqrt();
        if width_xz < 1.0 {
            continue;
        }
        let ux = vx / width_xz;
        let uz = vz / width_xz;
        let half_w = width_xz * 0.5;

        while bin_cursor + 1 < bins.len() && bins[bin_cursor + 1].distance_m < r.distance_m {
            bin_cursor += 1;
        }
        let b = &bins[bin_cursor];

        let mut check_pt = |px: f32, pz: f32| {
            let dx = px - r.center_x;
            let dz = pz - r.center_z;
            // Ignore points longitudinally unrelated to this cross-section
            if dx * dx + dz * dz > (half_w + 14.0).powi(2) {
                return;
            }
            let lat = dx * ux + dz * uz;
            let needed_right = (lat + CAR_HALF_WIDTH_MARGIN_M) - half_w;
            if needed_right > 0.0 && needed_right <= MAX_AI_CURB_EXPANSION_M {
                extra_right[i] = extra_right[i].max(needed_right);
            }
            let needed_left = (-lat + CAR_HALF_WIDTH_MARGIN_M) - half_w;
            if needed_left > 0.0 && needed_left <= MAX_AI_CURB_EXPANSION_M {
                extra_left[i] = extra_left[i].max(needed_left);
            }
        };

        check_pt(b.target_x, b.target_z);
        check_pt(b.ref_x, b.ref_z);

        for (trace, cur) in extra_traces.iter().zip(extra_cursors.iter_mut()) {
            let sample = interpolate_trace_at(trace, r.distance_m, cur);
            check_pt(sample.pos_x, sample.pos_z);
        }

        // Unused warning prevention on vy
        let _ = vy;
    }

    let smooth_left = smooth_scalar_ring(&extra_left, is_closed, 4);
    let smooth_right = smooth_scalar_ring(&extra_right, is_closed, 4);

    let mut calibrated = Vec::with_capacity(n);
    for i in 0..n {
        let r = &ribbon[i];
        let el = smooth_left[i];
        let er = smooth_right[i];
        if el < 0.03 && er < 0.03 {
            calibrated.push(r.clone());
            continue;
        }
        let vx = r.right_x - r.left_x;
        let vy = r.right_y - r.left_y;
        let vz = r.right_z - r.left_z;
        let len = (vx * vx + vy * vy + vz * vz).sqrt().max(1.0);
        let ux = vx / len;
        let uy = vy / len;
        let uz = vz / len;

        let lx = r.left_x - ux * el;
        let ly = r.left_y - uy * el;
        let lz = r.left_z - uz * el;
        let rx = r.right_x + ux * er;
        let ry = r.right_y + uy * er;
        let rz = r.right_z + uz * er;

        calibrated.push(TrackRibbonPoint {
            distance_m: r.distance_m,
            left_x: round_2(lx),
            left_y: round_2(ly),
            left_z: round_2(lz),
            right_x: round_2(rx),
            right_y: round_2(ry),
            right_z: round_2(rz),
            center_x: round_2((lx + rx) * 0.5),
            center_y: round_2((ly + ry) * 0.5),
            center_z: round_2((lz + rz) * 0.5),
        });
    }

    calibrated
}

/// Synthesizes a calibrated variable-width track ribbon from `bins` + historical clean laps,
/// using curvature-informed apex/exit placement so neither `target` nor `ref` ever floats off-track
/// and corner apex proximity is faithfully preserved even without `fast_lane.ai`.
pub fn synthesize_calibrated_ribbon_from_laps(
    bins: &[AlignedTraceBin],
    extra_traces: &[Vec<TraceSample>],
    _track_length_m: f32,
) -> Vec<TrackRibbonPoint> {
    let n = bins.len();
    if n < 4 {
        return Vec::new();
    }
    let is_closed = {
        let first = &bins[0];
        let last = &bins[n - 1];
        ((first.ref_x - last.ref_x).powi(2) + (first.ref_z - last.ref_z).powi(2)).sqrt() < 85.0
    };

    // 1. Build a smooth neutral spine from the midpoint of target & ref (smoothed over ~25m)
    let raw_x: Vec<f32> = bins.iter().map(|b| (b.ref_x + b.target_x) * 0.5).collect();
    let raw_y: Vec<f32> = bins.iter().map(|b| (b.ref_y + b.target_y) * 0.5).collect();
    let raw_z: Vec<f32> = bins.iter().map(|b| (b.ref_z + b.target_z) * 0.5).collect();

    let spine_x = smooth_scalar_ring(&raw_x, is_closed, 3);
    let spine_y = smooth_scalar_ring(&raw_y, is_closed, 3);
    let spine_z = smooth_scalar_ring(&raw_z, is_closed, 3);

    let idx_at = |idx: isize| -> usize {
        if is_closed {
            (((idx % (n as isize)) + (n as isize)) % (n as isize)) as usize
        } else {
            idx.clamp(0, (n - 1) as isize) as usize
        }
    };

    let mut right_vecs = Vec::with_capacity(n);
    let mut curvatures = Vec::with_capacity(n);

    for i in 0..n {
        let p_prev = idx_at(i as isize - 3);
        let p_next = idx_at(i as isize + 3);
        let fwd = normalize3(
            [
                spine_x[p_next] - spine_x[p_prev],
                spine_y[p_next] - spine_y[p_prev],
                spine_z[p_next] - spine_z[p_prev],
            ],
            [0.0, 0.0, 1.0],
        );
        let right = normalize3(cross3(fwd, [0.0, 1.0, 0.0]), [1.0, 0.0, 0.0]);
        right_vecs.push(right);

        // Signed 2D turning direction (+ = turning right, - = turning left)
        let p_back = idx_at(i as isize - 5);
        let p_ahead = idx_at(i as isize + 5);
        let f1 = normalize3(
            [spine_x[i] - spine_x[p_back], 0.0, spine_z[i] - spine_z[p_back]],
            [0.0, 0.0, 1.0],
        );
        let f2 = normalize3(
            [spine_x[p_ahead] - spine_x[i], 0.0, spine_z[p_ahead] - spine_z[i]],
            [0.0, 0.0, 1.0],
        );
        let turn_right = (f2[0] - f1[0]) * right[0] + (f2[2] - f1[2]) * right[2];
        curvatures.push(turn_right);
    }

    // 2. Measure true driven lateral envelope [min_lat (left), max_lat (right)] across all laps
    let mut left_extents = vec![0.0_f32; n];
    let mut right_extents = vec![0.0_f32; n];
    let mut cursors = vec![0usize; extra_traces.len()];

    for i in 0..n {
        let sx = spine_x[i];
        let sz = spine_z[i];
        let right = right_vecs[i];
        let b = &bins[i];

        let mut min_lat = 0.0_f32;
        let mut max_lat = 0.0_f32;

        let mut observe = |px: f32, pz: f32| {
            let dx = px - sx;
            let dz = pz - sz;
            let lat = dx * right[0] + dz * right[2];
            if lat.abs() <= MAX_PLAUSIBLE_OFFSET_M {
                min_lat = min_lat.min(lat);
                max_lat = max_lat.max(lat);
            }
        };

        observe(b.ref_x, b.ref_z);
        observe(b.target_x, b.target_z);
        for (trace, cur) in extra_traces.iter().zip(cursors.iter_mut()) {
            let s = interpolate_trace_at(trace, b.distance_m, cur);
            observe(s.pos_x, s.pos_z);
        }

        // Add car half-width + curb clearance around extreme driven wheels
        let mut req_left = (-min_lat) + CAR_HALF_WIDTH_MARGIN_M + 0.35;
        let mut req_right = max_lat + CAR_HALF_WIDTH_MARGIN_M + 0.35;

        // Curvature-aware track balance: in a right turn (curv > 0), the innermost car is near
        // the right apex curb, so extra unused asphalt lies predominantly to the LEFT (outside);
        // in a left turn (curv < 0), extra unused asphalt lies predominantly to the RIGHT (outside).
        let span = req_left + req_right;
        if span < MIN_SYNTHETIC_WIDTH_M {
            let deficit = MIN_SYNTHETIC_WIDTH_M - span;
            let bias = (curvatures[i] * 3.2).clamp(-0.72, 0.72);
            // bias > 0 (right turn) -> 0.5 + 0.5*bias goes to left (outside), remainder to right (inside apex)
            let left_share = 0.5 + 0.5 * bias;
            req_left += deficit * left_share;
            req_right += deficit * (1.0 - left_share);
        }

        left_extents[i] = req_left;
        right_extents[i] = req_right;
    }

    let smooth_left = smooth_scalar_ring(&left_extents, is_closed, 6);
    let smooth_right = smooth_scalar_ring(&right_extents, is_closed, 6);

    let mut out = Vec::with_capacity(n);
    for i in 0..n {
        let right = right_vecs[i];
        // Guarantee strict inclusion of current target & ref even after smoothing
        let b = &bins[i];
        let lat_ref = (b.ref_x - spine_x[i]) * right[0] + (b.ref_z - spine_z[i]) * right[2];
        let lat_tgt = (b.target_x - spine_x[i]) * right[0] + (b.target_z - spine_z[i]) * right[2];
        let min_lat = lat_ref.min(lat_tgt).max(-MAX_PLAUSIBLE_OFFSET_M);
        let max_lat = lat_ref.max(lat_tgt).min(MAX_PLAUSIBLE_OFFSET_M);

        let dl = smooth_left[i].max(-min_lat + CAR_HALF_WIDTH_MARGIN_M);
        let dr = smooth_right[i].max(max_lat + CAR_HALF_WIDTH_MARGIN_M);

        let lx = spine_x[i] - right[0] * dl;
        let ly = spine_y[i];
        let lz = spine_z[i] - right[2] * dl;

        let rx = spine_x[i] + right[0] * dr;
        let ry = spine_y[i];
        let rz = spine_z[i] + right[2] * dr;

        out.push(TrackRibbonPoint {
            distance_m: b.distance_m,
            left_x: round_2(lx),
            left_y: round_2(ly),
            left_z: round_2(lz),
            right_x: round_2(rx),
            right_y: round_2(ry),
            right_z: round_2(rz),
            center_x: round_2((lx + rx) * 0.5),
            center_y: round_2(spine_y[i]),
            center_z: round_2((lz + rz) * 0.5),
        });
    }

    out
}

/// Legacy single-arg entrypoint preserved for callers without historical trace context.
pub fn synthesize_ribbon_from_bins(bins: &[AlignedTraceBin]) -> Vec<TrackRibbonPoint> {
    let len = bins.last().map(|b| b.distance_m).unwrap_or(1000.0);
    synthesize_calibrated_ribbon_from_laps(bins, &[], len)
}

/// Projects `(x, z)` onto the exact continuous 3D road quad `[ribbon[k], ribbon[k+1]]`
/// (interpolating longitudinally along the segment and laterally across left-to-right banking)
/// so 3D cars and racing lines sit flush on the rendered asphalt triangles (`< 1 cm` error).
fn project_y_onto_ribbon_surface(
    x: f32,
    z: f32,
    approx_idx: usize,
    ribbon: &[TrackRibbonPoint],
    is_closed: bool,
) -> f32 {
    let n = ribbon.len();
    if n == 0 {
        return 0.0;
    }
    if n == 1 {
        return ribbon[0].center_y;
    }

    let window = 22usize;
    let mut best_i = approx_idx.min(n - 1);
    let mut best_d2 = f32::INFINITY;

    for offset in 0..=(window * 2) {
        let candidate = if is_closed {
            (approx_idx + n + offset - window.min(approx_idx + n)) % n
        } else {
            (approx_idx as isize + offset as isize - window as isize).clamp(0, (n - 1) as isize)
                as usize
        };
        let r = &ribbon[candidate];
        let dx = r.center_x - x;
        let dz = r.center_z - z;
        let d2 = dx * dx + dz * dz;
        if d2 < best_d2 {
            best_d2 = d2;
            best_i = candidate;
        }
    }

    if best_d2 > 1600.0 {
        for (idx, r) in ribbon.iter().enumerate() {
            let dx = r.center_x - x;
            let dz = r.center_z - z;
            let d2 = dx * dx + dz * dz;
            if d2 < best_d2 {
                best_d2 = d2;
                best_i = idx;
            }
        }
    }

    // Evaluate both adjacent road quads `[prev -> best_i]` and `[best_i -> next]` and pick closest projection
    let prev_i = if best_i > 0 {
        best_i - 1
    } else if is_closed {
        n - 1
    } else {
        0
    };
    let next_i = if best_i + 1 < n {
        best_i + 1
    } else if is_closed {
        0
    } else {
        n - 1
    };

    let eval_quad = |i0: usize, i1: usize| -> (f32, f32) {
        let r0 = &ribbon[i0];
        let r1 = &ribbon[i1];
        let sx = r1.center_x - r0.center_x;
        let sz = r1.center_z - r0.center_z;
        let seg_len2 = sx * sx + sz * sz;
        let u = if seg_len2 > 1e-4 {
            (((x - r0.center_x) * sx + (z - r0.center_z) * sz) / seg_len2).clamp(0.0, 1.0)
        } else {
            0.0
        };

        let lx = r0.left_x + (r1.left_x - r0.left_x) * u;
        let ly = r0.left_y + (r1.left_y - r0.left_y) * u;
        let lz = r0.left_z + (r1.left_z - r0.left_z) * u;

        let rx = r0.right_x + (r1.right_x - r0.right_x) * u;
        let ry = r0.right_y + (r1.right_y - r0.right_y) * u;
        let rz = r0.right_z + (r1.right_z - r0.right_z) * u;

        let ex = rx - lx;
        let ez = rz - lz;
        let edge_len2 = ex * ex + ez * ez;
        let v = if edge_len2 > 1e-3 {
            (((x - lx) * ex + (z - lz) * ez) / edge_len2).clamp(0.0, 1.0)
        } else {
            0.5
        };

        let proj_x = lx + ex * v;
        let proj_z = lz + ez * v;
        let err2 = (proj_x - x).powi(2) + (proj_z - z).powi(2);
        let y = ly + (ry - ly) * v;
        (err2, y)
    };

    let (err_a, y_a) = eval_quad(prev_i, best_i);
    let (err_b, y_b) = eval_quad(best_i, next_i);
    round_2(if err_a <= err_b { y_a } else { y_b })
}

pub fn project_bins_onto_ribbon_surface(bins: &mut [AlignedTraceBin], ribbon: &[TrackRibbonPoint]) {
    if bins.is_empty() || ribbon.is_empty() {
        return;
    }
    let r_len = ribbon.len();
    let b_len = bins.len().max(1);
    let is_closed = r_len >= 8
        && ((ribbon[0].center_x - ribbon[r_len - 1].center_x).powi(2)
            + (ribbon[0].center_z - ribbon[r_len - 1].center_z).powi(2))
            .sqrt()
            < 95.0;

    for (i, bin) in bins.iter_mut().enumerate() {
        let approx_idx = (i * r_len) / b_len;
        bin.target_y = project_y_onto_ribbon_surface(
            bin.target_x,
            bin.target_z,
            approx_idx,
            ribbon,
            is_closed,
        );
        bin.ref_y = project_y_onto_ribbon_surface(
            bin.ref_x,
            bin.ref_z,
            approx_idx,
            ribbon,
            is_closed,
        );
    }
}

/// Calibrates a disk/cached `fast_lane.ai` ribbon (or synthesizes a multi-lap envelope ribbon)
/// and snaps all 3D trace `y` coordinates flush onto the rendered asphalt triangles.
pub fn calibrate_and_project_track_ribbon(
    candidate_ai_ribbon: Option<&[TrackRibbonPoint]>,
    bins: &mut [AlignedTraceBin],
    extra_traces: &[Vec<TraceSample>],
    track_length_m: f32,
) -> Vec<TrackRibbonPoint> {
    if bins.is_empty() {
        return Vec::new();
    }

    let matched_ai = candidate_ai_ribbon.filter(|r| ribbon_spatially_matches_bins(r, bins));
    let calibrated = if let Some(ai_ribbon) = matched_ai {
        calibrate_ai_ribbon_with_driven_laps(ai_ribbon, bins, extra_traces)
    } else {
        synthesize_calibrated_ribbon_from_laps(bins, extra_traces, track_length_m)
    };

    project_bins_onto_ribbon_surface(bins, &calibrated);
    calibrated
}

/// Resolves the best 3D track ribbon for `bins` (preferring AC1's `fast_lane.ai` when present
/// and spatially aligned) and projects 3D `target_y`/`ref_y` flush onto the road surface.
pub fn resolve_track_ribbon_and_backfill_elevation(
    ac_install_dir: &str,
    track_name: &str,
    track_config: &str,
    bins: &mut [AlignedTraceBin],
) -> Vec<TrackRibbonPoint> {
    if bins.is_empty() {
        return Vec::new();
    }
    let disk_ribbon = load_disk_track_ribbon(ac_install_dir, track_name, track_config);
    let track_len = bins.last().map(|b| b.distance_m).unwrap_or(1000.0);
    calibrate_and_project_track_ribbon(disk_ribbon.as_deref(), bins, &[], track_len)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::models::HandlingBalance;

    fn build_synthetic_fast_lane(count: usize) -> Vec<u8> {
        let mut buf = Vec::new();
        buf.extend_from_slice(&7_i32.to_le_bytes());
        buf.extend_from_slice(&(count as i32).to_le_bytes());
        buf.extend_from_slice(&0_i32.to_le_bytes());
        buf.extend_from_slice(&0_i32.to_le_bytes());

        for i in 0..count {
            let d = i as f32 * 5.0;
            let x = d;
            let y = 15.0 + (i as f32 * 0.25); // climbing uphill
            let z = 0.0_f32;
            buf.extend_from_slice(&x.to_le_bytes());
            buf.extend_from_slice(&y.to_le_bytes());
            buf.extend_from_slice(&z.to_le_bytes());
            buf.extend_from_slice(&d.to_le_bytes());
            buf.extend_from_slice(&(i as i32).to_le_bytes());
        }

        buf.extend_from_slice(&(count as i32).to_le_bytes());
        for _ in 0..count {
            let mut ex = [0.0_f32; 18];
            ex[5] = 5.5; // side_left
            ex[6] = 6.5; // side_right
            ex[9] = 0.0;
            ex[10] = 1.0; // normal Y
            ex[11] = 0.0;
            for val in ex {
                buf.extend_from_slice(&val.to_le_bytes());
            }
        }
        buf
    }

    fn make_bin(i: usize, x_offset: f32) -> AlignedTraceBin {
        let d = i as f32 * 5.0;
        AlignedTraceBin {
            distance_m: d,
            delta_ms: 0.0,
            target_lap_time_ms: (i * 100) as i32,
            ref_lap_time_ms: (i * 100) as i32,
            target_speed_kmh: 180.0,
            ref_speed_kmh: 180.0,
            target_gas: 1.0,
            ref_gas: 1.0,
            target_brake: 0.0,
            ref_brake: 0.0,
            target_steer: 0.0,
            ref_steer: 0.0,
            target_g_lat: 0.0,
            target_g_lon: 0.0,
            target_x: d + x_offset,
            target_y: 0.0,
            target_z: 1.0,
            ref_x: d + x_offset,
            ref_y: 0.0,
            ref_z: -0.5,
            handling: HandlingBalance::Neutral,
        }
    }

    #[test]
    fn parses_fast_lane_ai_and_backfills_3d_elevation_on_matching_bins() {
        let tmp = std::env::temp_dir().join(format!("fda_ai_track_{}", std::process::id()));
        let ai_dir = tmp
            .join("content")
            .join("tracks")
            .join("test_ring")
            .join("gp")
            .join("ai");
        fs::create_dir_all(&ai_dir).unwrap();
        fs::write(ai_dir.join("fast_lane.ai"), build_synthetic_fast_lane(24)).unwrap();

        let mut bins: Vec<AlignedTraceBin> = (0..24).map(|i| make_bin(i, 0.0)).collect();
        // Even if AC1 recorded CoG +0.55m above asphalt, surface projection must snap flush to road y
        for (i, b) in bins.iter_mut().enumerate() {
            b.target_y = 15.0 + (i as f32 * 0.25) + 0.55;
        }

        let ribbon = resolve_track_ribbon_and_backfill_elevation(
            tmp.to_str().unwrap(),
            "test_ring",
            "gp",
            &mut bins,
        );

        assert_eq!(ribbon.len(), 24);
        let width = (ribbon[5].right_z - ribbon[5].left_z).abs();
        assert!((width - 12.0).abs() < 0.2, "expected 12m width, got {width}");
        // Elevation must match asphalt road surface (~17.50m at i=10), stripping the +0.55m CoG float
        assert!(
            (bins[10].target_y - 17.50).abs() < 0.08,
            "expected flush road y=17.50, got target_y={}",
            bins[10].target_y
        );
        assert!(
            (bins[10].ref_y - 17.50).abs() < 0.08,
            "expected flush road y=17.50, got ref_y={}",
            bins[10].ref_y
        );

        // Spatially mismatched bins reject fast_lane.ai and synthesize calibrated multi-lap envelope
        let mut far_bins: Vec<AlignedTraceBin> = (0..24).map(|i| make_bin(i, 5000.0)).collect();
        let fallback = resolve_track_ribbon_and_backfill_elevation(
            tmp.to_str().unwrap(),
            "test_ring",
            "gp",
            &mut far_bins,
        );
        assert_eq!(fallback.len(), 24);
        assert!((fallback[0].center_x - 5000.0).abs() < 1.5);

        let _ = fs::remove_dir_all(tmp);
    }

    #[test]
    fn calibrated_synthesis_encloses_wide_diverging_lines_within_track_borders() {
        let mut bins: Vec<AlignedTraceBin> = (0..30).map(|i| make_bin(i, 0.0)).collect();
        // Simulate a 10.5 m lateral racing-line divergence in a wide corner/chicane
        for b in &mut bins[10..20] {
            b.ref_z = -4.5;
            b.target_z = 6.0;
        }
        let ribbon = synthesize_calibrated_ribbon_from_laps(&bins, &[], 150.0);
        assert_eq!(ribbon.len(), 30);
        for (b, r) in bins.iter().zip(ribbon.iter()) {
            let min_z = r.left_z.min(r.right_z);
            let max_z = r.left_z.max(r.right_z);
            assert!(
                b.ref_z >= min_z + 0.8 && b.ref_z <= max_z - 0.8,
                "ref_z={} outside [{min_z}, {max_z}]",
                b.ref_z
            );
            assert!(
                b.target_z >= min_z + 0.8 && b.target_z <= max_z - 0.8,
                "target_z={} outside [{min_z}, {max_z}]",
                b.target_z
            );
        }
    }

    #[test]
    fn caches_parsed_fast_lane_ribbon_with_bounded_lru_eviction() {
        let tmp = std::env::temp_dir().join(format!("fda_ai_cache_{}", std::process::id()));
        let payload = build_synthetic_fast_lane(20);

        for idx in 0..8 {
            let ai_dir = tmp
                .join("content")
                .join("tracks")
                .join(format!("circuit_{idx}"))
                .join("ai");
            fs::create_dir_all(&ai_dir).unwrap();
            let ai_file = ai_dir.join("fast_lane.ai");
            fs::write(&ai_file, &payload).unwrap();

            let first = load_or_parse_cached_ai_ribbon(&ai_file).expect("cached ribbon");
            let second = load_or_parse_cached_ai_ribbon(&ai_file).expect("cached hit");
            assert!(Arc::ptr_eq(&first, &second), "second lookup must hit in-memory Arc");
        }

        let cache_len = ribbon_cache().lock().unwrap().len();
        assert!(
            cache_len <= MAX_CACHED_TRACK_RIBBONS,
            "expected bounded cache <= {MAX_CACHED_TRACK_RIBBONS}, got {cache_len}"
        );

        let _ = fs::remove_dir_all(tmp);
    }

    #[test]
    fn parses_real_ac1_nurburgring_fast_lane_ai_if_installed() {
        let ac_dir = r"E:\SteamLibrary\steamapps\common\assettocorsa";
        let ai_path = Path::new(ac_dir)
            .join("content")
            .join("tracks")
            .join("ks_nurburgring")
            .join("layout_gp_a")
            .join("ai")
            .join("fast_lane.ai");
        if !ai_path.is_file() {
            return;
        }
        let bytes = fs::read(&ai_path).unwrap();
        let nodes = parse_fast_lane_ai_bytes(&bytes).expect("expected valid fast_lane.ai nodes");
        assert!(nodes.len() > 2000, "got {} nodes", nodes.len());
        let ribbon = ribbon_from_ai_nodes(&nodes);
        assert!((200..=MAX_RIBBON_POINTS + 4).contains(&ribbon.len()));
        let min_y = ribbon.iter().map(|r| r.center_y).fold(f32::INFINITY, f32::min);
        let max_y = ribbon.iter().map(|r| r.center_y).fold(f32::NEG_INFINITY, f32::max);
        assert!(max_y - min_y > 40.0, "expected >40m elevation span, got {}", max_y - min_y);
    }
}
