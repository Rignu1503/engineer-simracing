//! Real Assetto Corsa `fast_lane.ai` 3D track surface ribbon parser & elevation backfill.
//!
//! When AC1's `content/tracks/<track>[/<config>]/ai/fast_lane.ai` is present and spatially
//! matches the recorded lap coordinates, we extract true 3D asphalt edges (`side_left`,
//! `side_right`, banking `normal`, and elevation `y`). When unavailable (e.g. Replay mode
//! or uninstalled mod track), we synthesize a clean 13 m road ribbon around the reference line.

use std::collections::VecDeque;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::UNIX_EPOCH;

use crate::core::models::{AlignedTraceBin, TrackRibbonPoint};

const MAX_RIBBON_POINTS: usize = 1100;
const DEFAULT_HALF_WIDTH_M: f32 = 6.5;
const SPATIAL_MATCH_THRESHOLD_M: f32 = 38.0;
const MAX_CACHED_TRACK_RIBBONS: usize = 4;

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
    let nodes = parse_fast_lane_ai_bytes(&bytes)?;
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

fn ribbon_spatially_matches_bins(ribbon: &[TrackRibbonPoint], bins: &[AlignedTraceBin]) -> bool {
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

/// Synthesizes a smooth 13 m asphalt ribbon around `bins` when `fast_lane.ai` is unavailable.
pub fn synthesize_ribbon_from_bins(bins: &[AlignedTraceBin]) -> Vec<TrackRibbonPoint> {
    let n = bins.len();
    if n < 4 {
        return Vec::new();
    }
    let is_closed = {
        let first = &bins[0];
        let last = &bins[n - 1];
        ((first.ref_x - last.ref_x).powi(2) + (first.ref_z - last.ref_z).powi(2)).sqrt() < 80.0
    };

    let mut out = Vec::with_capacity(n);
    for i in 0..n {
        let prev_i = if i >= 2 {
            i - 2
        } else if is_closed {
            (n + i - 2) % n
        } else {
            0
        };
        let next_i = if i + 2 < n {
            i + 2
        } else if is_closed {
            (i + 2) % n
        } else {
            n - 1
        };

        let prev = &bins[prev_i];
        let next = &bins[next_i];
        let cur = &bins[i];

        let fwd = normalize3(
            [
                next.ref_x - prev.ref_x,
                next.ref_y - prev.ref_y,
                next.ref_z - prev.ref_z,
            ],
            [0.0, 0.0, 1.0],
        );
        let right = normalize3(cross3(fwd, [0.0, 1.0, 0.0]), [1.0, 0.0, 0.0]);

        let lx = cur.ref_x - right[0] * DEFAULT_HALF_WIDTH_M;
        let ly = cur.ref_y;
        let lz = cur.ref_z - right[2] * DEFAULT_HALF_WIDTH_M;

        let rx = cur.ref_x + right[0] * DEFAULT_HALF_WIDTH_M;
        let ry = cur.ref_y;
        let rz = cur.ref_z + right[2] * DEFAULT_HALF_WIDTH_M;

        out.push(TrackRibbonPoint {
            distance_m: cur.distance_m,
            left_x: round_2(lx),
            left_y: round_2(ly),
            left_z: round_2(lz),
            right_x: round_2(rx),
            right_y: round_2(ry),
            right_z: round_2(rz),
            center_x: round_2(cur.ref_x),
            center_y: round_2(cur.ref_y),
            center_z: round_2(cur.ref_z),
        });
    }
    out
}

fn project_y_onto_ribbon(x: f32, z: f32, approx_idx: usize, ribbon: &[TrackRibbonPoint]) -> f32 {
    let n = ribbon.len();
    let window = 18usize;
    let mut best_i = approx_idx.min(n - 1);
    let mut best_d2 = f32::INFINITY;

    for offset in 0..=(window * 2) {
        let candidate = (approx_idx + n + offset - window.min(approx_idx + n)) % n;
        let r = &ribbon[candidate];
        let dx = r.center_x - x;
        let dz = r.center_z - z;
        let d2 = dx * dx + dz * dz;
        if d2 < best_d2 {
            best_d2 = d2;
            best_i = candidate;
        }
    }

    // Fallback global scan only if local window was far away (e.g. pit lane / different start offset)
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

    let r = &ribbon[best_i];
    let edge_dx = r.right_x - r.left_x;
    let edge_dz = r.right_z - r.left_z;
    let edge_len2 = edge_dx * edge_dx + edge_dz * edge_dz;
    if edge_len2 > 1e-3 {
        let t = (((x - r.left_x) * edge_dx + (z - r.left_z) * edge_dz) / edge_len2).clamp(0.0, 1.0);
        round_2(r.left_y + (r.right_y - r.left_y) * t)
    } else {
        r.center_y
    }
}

/// Resolves the best 3D track ribbon for `bins` (preferring AC1's `fast_lane.ai` when present
/// and spatially aligned) and backfills 3D `target_y`/`ref_y` for legacy flat 2D traces.
pub fn resolve_track_ribbon_and_backfill_elevation(
    ac_install_dir: &str,
    track_name: &str,
    track_config: &str,
    bins: &mut [AlignedTraceBin],
) -> Vec<TrackRibbonPoint> {
    if bins.is_empty() {
        return Vec::new();
    }

    let ai_ribbon = locate_fast_lane_ai(ac_install_dir, track_name, track_config)
        .and_then(|path| load_or_parse_cached_ai_ribbon(&path))
        .filter(|ribbon| ribbon_spatially_matches_bins(ribbon, bins));

    let Some(ribbon) = ai_ribbon else {
        return synthesize_ribbon_from_bins(bins);
    };

    let target_flat = bins.iter().all(|b| b.target_y.abs() < 0.05);
    let ref_flat = bins.iter().all(|b| b.ref_y.abs() < 0.05);
    if (target_flat || ref_flat) && !ribbon.is_empty() {
        let r_len = ribbon.len();
        let b_len = bins.len().max(1);
        for (i, bin) in bins.iter_mut().enumerate() {
            let approx_idx = (i * r_len) / b_len;
            if target_flat {
                bin.target_y = project_y_onto_ribbon(bin.target_x, bin.target_z, approx_idx, &ribbon);
            }
            if ref_flat {
                bin.ref_y = project_y_onto_ribbon(bin.ref_x, bin.ref_z, approx_idx, &ribbon);
            }
        }
    }

    ribbon.to_vec()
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
        let ribbon = resolve_track_ribbon_and_backfill_elevation(
            tmp.to_str().unwrap(),
            "test_ring",
            "gp",
            &mut bins,
        );

        assert_eq!(ribbon.len(), 24);
        let width = (ribbon[5].right_z - ribbon[5].left_z).abs();
        assert!((width - 12.0).abs() < 0.2, "expected 12m width, got {width}");
        // Elevation must be backfilled from 0.0 onto ~15..20m climb
        assert!(bins[10].target_y > 16.0, "got target_y={}", bins[10].target_y);
        assert!(bins[10].ref_y > 16.0, "got ref_y={}", bins[10].ref_y);

        // Spatially mismatched bins (like Replay mode coordinates) must reject fast_lane.ai and synthesize fallback
        let mut replay_bins: Vec<AlignedTraceBin> = (0..24).map(|i| make_bin(i, 5000.0)).collect();
        let fallback = resolve_track_ribbon_and_backfill_elevation(
            tmp.to_str().unwrap(),
            "test_ring",
            "gp",
            &mut replay_bins,
        );
        assert_eq!(fallback.len(), 24);
        assert!((fallback[0].center_x - 5000.0).abs() < 1.0);

        let _ = fs::remove_dir_all(tmp);
    }

    #[test]
    fn caches_parsed_fast_lane_ribbon_with_bounded_lru_eviction() {
        let tmp = std::env::temp_dir().join(format!("fda_ai_cache_{}", std::process::id()));
        let payload = build_synthetic_fast_lane(20);

        for idx in 0..6 {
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
        // Nürburgring GP spans >45m of real elevation
        let min_y = ribbon.iter().map(|r| r.center_y).fold(f32::INFINITY, f32::min);
        let max_y = ribbon.iter().map(|r| r.center_y).fold(f32::NEG_INFINITY, f32::max);
        assert!(max_y - min_y > 40.0, "expected >40m elevation span, got {}", max_y - min_y);
    }
}
