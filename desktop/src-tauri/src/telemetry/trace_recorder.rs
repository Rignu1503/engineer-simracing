//! Bounded 5-meter lap trace recorder capturing real spatial & dynamics samples per lap.

use crate::core::models::{TelemetryFrame, TraceSample};

pub const TRACE_SAMPLE_INTERVAL_M: f32 = 3.5;
pub const MAX_TRACE_SAMPLES_PER_LAP: usize = 4500;

fn mean_opt(a: Option<f32>, b: Option<f32>) -> f32 {
    match (a, b) {
        (Some(x), Some(y)) => (x + y) * 0.5,
        (Some(x), None) | (None, Some(x)) => x,
        (None, None) => 0.0,
    }
}

fn round_to(value: f32, decimals: i32) -> f32 {
    let factor = 10_f32.powi(decimals);
    (value * factor).round() / factor
}

pub struct FinalizedTrace {
    pub track_length_m: f32,
    pub samples: Vec<TraceSample>,
}

#[derive(Default)]
pub struct LapTraceRecorder {
    samples: Vec<TraceSample>,
    last_distance_m: f32,
    last_spline_pos: f32,
    last_timestamp_ms: Option<i64>,
    integrated_distance_m: f32,
    known_track_length_m: f32,
}

impl LapTraceRecorder {
    pub fn reset(&mut self) {
        self.samples.clear();
        self.last_distance_m = -TRACE_SAMPLE_INTERVAL_M;
        self.last_spline_pos = 0.0;
        self.last_timestamp_ms = None;
        self.integrated_distance_m = 0.0;
    }

    pub fn record_tick(&mut self, frame: &TelemetryFrame) {
        if frame.track_length_m > 100.0 {
            self.known_track_length_m = frame.track_length_m;
        }

        // Fallback distance integration for modded tracks missing track_spline_length.
        if let Some(prev_ts) = self.last_timestamp_ms {
            let dt_s = ((frame.timestamp_ms - prev_ts).max(0) as f32 / 1000.0).min(1.0);
            self.integrated_distance_m += (frame.speed_kmh / 3.6).max(0.0) * dt_s;
        }
        self.last_timestamp_ms = Some(frame.timestamp_ms);

        let distance_m = if self.known_track_length_m > 100.0 {
            (frame.normalized_spline_pos.clamp(0.0, 1.0)) * self.known_track_length_m
        } else {
            self.integrated_distance_m
        };

        // Guard 1: If spline wrapped from >0.90 back to <0.03 before `completed_laps` finalized the lap,
        // ignore this boundary tick so it doesn't pollute the finishing lap at d ~ 0m.
        if self.samples.len() > 20
            && self.last_spline_pos > 0.90
            && frame.normalized_spline_pos < 0.03
        {
            return;
        }

        // Guard 2: At the start of a new lap (d < 50m), AC1 `iCurrentTime` may hold the previous lap's
        // final time for 1-2 frames before resetting to ~0ms. Purge those pre-reset frames on reset detection.
        if self.samples.len() <= 4 && distance_m < 50.0 {
            if let Some(prev_sample) = self.samples.last() {
                if prev_sample.lap_time_ms - frame.current_lap_ms.max(0) > 2_000 {
                    self.samples.clear();
                }
            }
        }

        let is_first = self.samples.is_empty();
        let moved_enough = (distance_m - self.last_distance_m) >= TRACE_SAMPLE_INTERVAL_M
            || (frame.normalized_spline_pos - self.last_spline_pos).abs() >= 0.0025;

        if !is_first && !moved_enough {
            return;
        }
        if self.samples.len() >= MAX_TRACE_SAMPLES_PER_LAP {
            return;
        }

        let slip_front = mean_opt(frame.wheel_slip.fl, frame.wheel_slip.fr);
        let slip_rear = mean_opt(frame.wheel_slip.rl, frame.wheel_slip.rr);

        self.samples.push(TraceSample {
            distance_m: round_to(distance_m, 2),
            normalized_pos: round_to(frame.normalized_spline_pos, 6),
            lap_time_ms: frame.current_lap_ms.max(0),
            speed_kmh: round_to(frame.speed_kmh, 1),
            gas: round_to(frame.gas, 3),
            brake: round_to(frame.brake, 3),
            steer_angle: round_to(frame.steer_angle, 4),
            acc_g_lat: round_to(frame.acc_g_lat, 3),
            acc_g_lon: round_to(frame.acc_g_lon, 3),
            slip_front: round_to(slip_front, 3),
            slip_rear: round_to(slip_rear, 3),
            pos_x: round_to(frame.car_pos_x, 3),
            pos_y: round_to(frame.car_pos_y, 3),
            pos_z: round_to(frame.car_pos_z, 3),
            gear: frame.gear,
        });
        self.last_distance_m = distance_m;
        self.last_spline_pos = frame.normalized_spline_pos;
    }

    pub fn finalize_lap(&mut self) -> Option<FinalizedTrace> {
        if self.samples.len() < 10 {
            self.reset();
            return None;
        }

        let mut samples = std::mem::take(&mut self.samples);
        samples.sort_by(|a, b| a.distance_m.total_cmp(&b.distance_m));

        let inferred_len = samples
            .last()
            .map(|s| s.distance_m)
            .unwrap_or(0.0)
            .max(self.integrated_distance_m);
        let track_length_m = if self.known_track_length_m > 100.0 {
            self.known_track_length_m
        } else {
            inferred_len
        };

        self.reset();
        if track_length_m <= 100.0 {
            return None;
        }

        Some(FinalizedTrace {
            track_length_m: round_to(track_length_m, 1),
            samples,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::models::{
        EnvironmentTelemetry, RaceFlag, SessionType, SimStatus, SourceMode, TyreTelemetry,
        WheelQuad,
    };

    #[test]
    fn samples_every_five_meters_and_finalizes_lap() {
        let mut rec = LapTraceRecorder::default();
        for i in 0..100 {
            let norm = i as f32 / 100.0;
            let frame = TelemetryFrame {
                timestamp_ms: 1000 + i * 200,
                packet_id: i as i32,
                source_mode: SourceMode::Live,
                simulator_name: "AC1".into(),
                sim_status: SimStatus::Live,
                session_type: SessionType::Practice,
                car_model: "gt3".into(),
                track_name: "monza".into(),
                track_config: String::new(),
                driver_name: "FDA".into(),
                speed_kmh: 200.0,
                rpms: 7000,
                max_rpm: 8500,
                gear: 4,
                gas: 1.0,
                brake: 0.0,
                fuel_liters: 40.0,
                max_fuel_liters: 100.0,
                completed_laps: 0,
                total_laps: 10,
                is_timed_race: false,
                has_extra_lap: false,
                session_time_left_s: 0.0,
                position: 1,
                current_lap_ms: (i * 1000) as i32,
                last_lap_ms: 0,
                best_lap_ms: 0,
                normalized_spline_pos: norm,
                is_in_pit: false,
                is_in_pit_lane: false,
                pit_window_start: 0,
                pit_window_end: 0,
                mandatory_pit_done: false,
                flag: RaceFlag::None,
                tyres: TyreTelemetry::default(),
                environment: EnvironmentTelemetry::default(),
                steer_angle: 0.1,
                acc_g_lat: 0.8,
                acc_g_lon: 0.1,
                wheel_slip: WheelQuad {
                    fl: Some(0.12),
                    fr: Some(0.10),
                    rl: Some(0.05),
                    rr: Some(0.05),
                },
                car_pos_x: norm * 100.0,
                car_pos_y: norm * 10.0,
                car_pos_z: norm * 50.0,
                track_length_m: 1000.0,
            };
            rec.record_tick(&frame);
        }

        let finalized = rec.finalize_lap().expect("expected valid trace");
        assert_eq!(finalized.track_length_m, 1000.0);
        assert!(finalized.samples.len() >= 90);
        assert!((finalized.samples[0].slip_front - 0.11).abs() < 0.01);
        assert!(rec.finalize_lap().is_none());
    }
}
