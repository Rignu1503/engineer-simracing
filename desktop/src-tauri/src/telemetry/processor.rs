//! Stateful telemetry processor detecting session changes, lap crossings, fuel burn,
//! limiting wheel wear per stint, standing-start/yellow-flag contamination, and pit-lane transit loss.

use std::collections::VecDeque;

use crate::core::models::{
    FuelMetrics, LapSummary, PaceAnalysis, RaceFlag, SessionType, TelemetryFrame,
};

use super::fuel_tracker::FuelConsumptionTracker;
use super::lap_tracker::LapTracker;

const MAX_LIVE_STINT_LAPS: usize = 80;

pub struct ProcessedTick {
    pub completed_lap: Option<LapSummary>,
    pub session_changed: bool,
    pub pace: PaceAnalysis,
    pub fuel_metrics: FuelMetrics,
    pub reference_lap_ms: Option<i32>,
    pub measured_pit_transit_loss_s: Option<f32>,
}

pub fn current_limiting_wheel(frame: &TelemetryFrame) -> (Option<f32>, Option<String>) {
    let q = &frame.tyres.wear_pct;
    let candidates = [("FL", q.fl), ("FR", q.fr), ("RL", q.rl), ("RR", q.rr)];
    let mut min_val: Option<f32> = None;
    let mut min_label: Option<&'static str> = None;
    for (label, val_opt) in candidates {
        if let Some(v) = val_opt.filter(|v| v.is_finite() && (0.0..=105.0).contains(v)) {
            if min_val.is_none_or(|cur| v < cur) {
                min_val = Some(v);
                min_label = Some(label);
            }
        }
    }
    (
        min_val.map(|v| (v * 100.0).round() / 100.0),
        min_label.map(str::to_string),
    )
}

fn average_wear(frame: &TelemetryFrame) -> Option<f32> {
    let q = &frame.tyres.wear_pct;
    let vals: Vec<f32> = [q.fl, q.fr, q.rl, q.rr].into_iter().flatten().collect();
    if vals.is_empty() {
        return None;
    }
    let avg = vals.iter().sum::<f32>() / vals.len() as f32;
    Some((avg * 10.0).round() / 10.0)
}

#[derive(Default)]
struct PitTransitTracker {
    active: bool,
    entry_ts_ms: i64,
    stationary_start_ts_ms: Option<i64>,
    stationary_ms: i64,
    entry_spline: f32,
}

impl PitTransitTracker {
    fn reset(&mut self) {
        *self = Self::default();
    }

    fn update(&mut self, frame: &TelemetryFrame, reference_lap_ms: Option<i32>) -> Option<f32> {
        let in_lane = frame.is_in_pit_lane || frame.is_in_pit;
        let is_stationary = frame.speed_kmh < 2.0 || frame.is_in_pit;

        if in_lane && !self.active {
            self.active = true;
            self.entry_ts_ms = frame.timestamp_ms;
            self.stationary_start_ts_ms = is_stationary.then_some(frame.timestamp_ms);
            self.stationary_ms = 0;
            self.entry_spline = frame.normalized_spline_pos;
            return None;
        }
        if in_lane && self.active {
            match (self.stationary_start_ts_ms, is_stationary) {
                (None, true) => {
                    self.stationary_start_ts_ms = Some(frame.timestamp_ms);
                }
                (Some(start_ts), false) => {
                    self.stationary_ms += (frame.timestamp_ms - start_ts).max(0);
                    self.stationary_start_ts_ms = None;
                }
                _ => {}
            }
            return None;
        }
        if !in_lane && self.active {
            if let Some(start_ts) = self.stationary_start_ts_ms.take() {
                self.stationary_ms += (frame.timestamp_ms - start_ts).max(0);
            }
            self.active = false;
            let total_ms = (frame.timestamp_ms - self.entry_ts_ms).max(0);
            let moving_ms = (total_ms - self.stationary_ms).max(0);
            let mut span = frame.normalized_spline_pos - self.entry_spline;
            if span < 0.0 {
                span += 1.0;
            }
            let clamped_span = span.clamp(0.02, 0.25);
            let ref_ms = reference_lap_ms.filter(|&v| v > 20_000).unwrap_or(95_000) as f32;
            let normal_track_ms = ref_ms * clamped_span;
            let net_loss_s = (moving_ms as f32 - normal_track_ms) / 1000.0;
            if (5.0..=60.0).contains(&net_loss_s) {
                return Some((net_loss_s * 100.0).round() / 100.0);
            }
        }
        None
    }
}

#[derive(Default)]
pub struct TelemetryProcessor {
    lap_tracker: LapTracker,
    fuel_tracker: FuelConsumptionTracker,
    pit_transit: PitTransitTracker,
    session_signature: Option<(String, String, String, String, String)>,
    last_completed_laps: Option<i32>,
    lap_start_fuel: Option<f32>,
    lap_start_min_wear: Option<f32>,
    current_stint_lap: i32,
    current_stint_compound: String,
    entered_pit_this_lap: bool,
    started_from_pit: bool,
    started_from_standing_grid: bool,
    saw_yellow_flag_this_lap: bool,
    live_stint_laps: VecDeque<LapSummary>,
}

impl TelemetryProcessor {
    pub fn reset(&mut self) {
        self.lap_tracker.reset();
        self.fuel_tracker.reset();
        self.pit_transit.reset();
        self.session_signature = None;
        self.last_completed_laps = None;
        self.lap_start_fuel = None;
        self.lap_start_min_wear = None;
        self.current_stint_lap = 1;
        self.current_stint_compound.clear();
        self.entered_pit_this_lap = false;
        self.started_from_pit = false;
        self.started_from_standing_grid = false;
        self.saw_yellow_flag_this_lap = false;
        self.live_stint_laps.clear();
    }

    pub fn live_stint_laps(&self) -> &VecDeque<LapSummary> {
        &self.live_stint_laps
    }

    pub fn process_frame(
        &mut self,
        frame: &TelemetryFrame,
        baseline_fuel_per_lap: Option<f32>,
    ) -> ProcessedTick {
        let signature = (
            frame.simulator_name.clone(),
            frame.car_model.clone(),
            frame.track_name.clone(),
            frame.track_config.clone(),
            frame.session_type.as_str().to_string(),
        );

        let mut session_changed = false;
        let lap_regressed = self
            .last_completed_laps
            .is_some_and(|prev| frame.completed_laps < prev);

        if self.session_signature.as_ref() != Some(&signature) || lap_regressed {
            self.handle_session_change(frame, signature);
            session_changed = true;
        }

        if frame.is_in_pit || frame.is_in_pit_lane {
            self.entered_pit_this_lap = true;
        }
        if frame.flag == RaceFlag::Yellow {
            self.saw_yellow_flag_this_lap = true;
        }

        let pre_ref_ms = self.lap_tracker.get_reference_lap_ms();
        let measured_pit_transit_loss_s = self.pit_transit.update(frame, pre_ref_ms);

        let completed_lap = if self
            .last_completed_laps
            .is_some_and(|prev| frame.completed_laps > prev)
            && self.lap_start_fuel.is_some()
        {
            Some(self.finalize_lap(frame))
        } else {
            None
        };

        let fuel_metrics = self.fuel_tracker.compute_metrics(
            Some(frame.fuel_liters),
            Some(frame.max_fuel_liters),
            baseline_fuel_per_lap,
        );

        ProcessedTick {
            completed_lap,
            session_changed,
            pace: self.lap_tracker.analyze_pace(),
            fuel_metrics,
            reference_lap_ms: self.lap_tracker.get_reference_lap_ms(),
            measured_pit_transit_loss_s,
        }
    }

    fn handle_session_change(
        &mut self,
        frame: &TelemetryFrame,
        signature: (String, String, String, String, String),
    ) {
        self.lap_tracker.reset();
        self.fuel_tracker.reset();
        self.pit_transit.reset();
        self.live_stint_laps.clear();
        self.session_signature = Some(signature);
        self.last_completed_laps = Some(frame.completed_laps);
        self.lap_start_fuel = Some(frame.fuel_liters);
        self.lap_start_min_wear = current_limiting_wheel(frame).0;
        self.current_stint_lap = 1;
        self.current_stint_compound = frame.tyres.compound.clone();
        let in_pit = frame.is_in_pit || frame.is_in_pit_lane;
        self.entered_pit_this_lap = in_pit;
        self.started_from_pit = in_pit;
        self.started_from_standing_grid = !in_pit
            && frame.session_type == SessionType::Race
            && frame.completed_laps == 0
            && frame.speed_kmh < 5.0;
        self.saw_yellow_flag_this_lap = frame.flag == RaceFlag::Yellow;
    }

    fn finalize_lap(&mut self, frame: &TelemetryFrame) -> LapSummary {
        let lap_start_fuel = self.lap_start_fuel.unwrap_or(frame.fuel_liters);
        let is_in_lap = self.entered_pit_this_lap;
        let is_out_lap = self.started_from_pit;
        let is_standing_lap1 = self.started_from_standing_grid && frame.completed_laps == 1;
        let had_yellow = self.saw_yellow_flag_this_lap;

        let (end_min_wear, limiting_wheel) = current_limiting_wheel(frame);
        let fresh_tyres_fitted = match (self.lap_start_min_wear, end_min_wear) {
            (Some(start_w), Some(end_w)) => end_w > start_w + 3.0,
            _ => false,
        };
        let compound_changed = !self.current_stint_compound.is_empty()
            && !self
                .current_stint_compound
                .eq_ignore_ascii_case(&frame.tyres.compound);

        if is_out_lap || fresh_tyres_fitted || compound_changed {
            self.current_stint_lap = 1;
            self.current_stint_compound = frame.tyres.compound.clone();
        }

        let wear_delta_pct = match (self.lap_start_min_wear, end_min_wear) {
            (Some(start_w), Some(end_w)) if !fresh_tyres_fitted && !is_in_lap && !is_out_lap => {
                let d = start_w - end_w;
                (0.01..=25.0)
                    .contains(&d)
                    .then_some((d * 1000.0).round() / 1000.0)
            }
            _ => None,
        };

        // Outlier lap-time guard against spins/off-track excursions
        let is_time_outlier = self
            .lap_tracker
            .get_reference_lap_ms()
            .filter(|&r| r > 15_000 && frame.last_lap_ms > 0)
            .is_some_and(|ref_ms| frame.last_lap_ms as f32 > ref_ms as f32 * 1.32);

        let is_clean_flying =
            !is_in_lap && !is_out_lap && !is_standing_lap1 && !had_yellow && !is_time_outlier;
        let is_valid_for_pace = is_clean_flying && frame.last_lap_ms > 0;

        let fuel_used =
            self.fuel_tracker
                .record_lap_burn(lap_start_fuel, frame.fuel_liters, is_clean_flying);

        let actual_burn = {
            let delta = lap_start_fuel - frame.fuel_liters;
            (!is_in_lap && !is_out_lap && (0.05..=25.0).contains(&delta))
                .then_some((delta * 10000.0).round() / 10000.0)
        };

        let summary = LapSummary {
            lap_number: frame.completed_laps,
            lap_time_ms: frame.last_lap_ms,
            fuel_start_liters: (lap_start_fuel * 1000.0).round() / 1000.0,
            fuel_end_liters: (frame.fuel_liters * 1000.0).round() / 1000.0,
            fuel_used_liters: fuel_used.or(actual_burn),
            is_valid_for_fuel: fuel_used.is_some(),
            is_valid_for_pace,
            is_in_lap,
            is_out_lap,
            tyre_compound: frame.tyres.compound.clone(),
            avg_wear_pct: average_wear(frame),
            min_wear_pct: end_min_wear,
            limiting_wheel,
            wear_delta_pct,
            stint_lap_index: self.current_stint_lap,
            had_yellow_flag: had_yellow,
            recorded_at_ms: frame.timestamp_ms,
        };
        self.lap_tracker.record_lap(summary.clone());

        if self.live_stint_laps.len() >= MAX_LIVE_STINT_LAPS {
            self.live_stint_laps.pop_front();
        }
        self.live_stint_laps.push_back(summary.clone());

        self.current_stint_lap += 1;
        self.current_stint_compound = frame.tyres.compound.clone();
        self.last_completed_laps = Some(frame.completed_laps);
        self.lap_start_fuel = Some(frame.fuel_liters);
        self.lap_start_min_wear = end_min_wear;
        let in_pit = frame.is_in_pit || frame.is_in_pit_lane;
        self.started_from_pit = in_pit;
        self.entered_pit_this_lap = in_pit;
        self.started_from_standing_grid = false;
        self.saw_yellow_flag_this_lap = frame.flag == RaceFlag::Yellow;
        summary
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::models::{
        DataQuality, EnvironmentTelemetry, PaceTrend, RaceFlag, SessionType, SimStatus,
        SourceMode, TyreTelemetry, WheelQuad,
    };

    fn make_frame(
        packet_id: i32,
        completed_laps: i32,
        fuel: f32,
        last_lap_ms: i32,
        in_pit_lane: bool,
        car_model: &str,
    ) -> TelemetryFrame {
        TelemetryFrame {
            timestamp_ms: i64::from(packet_id) * 1000,
            packet_id,
            source_mode: SourceMode::Live,
            simulator_name: "TestSim".into(),
            sim_status: SimStatus::Live,
            session_type: SessionType::Race,
            car_model: car_model.into(),
            track_name: "monza".into(),
            track_config: String::new(),
            driver_name: String::new(),
            speed_kmh: 210.0,
            rpms: 7200,
            max_rpm: 8500,
            gear: 4,
            gas: 1.0,
            brake: 0.0,
            fuel_liters: fuel,
            max_fuel_liters: 100.0,
            completed_laps,
            total_laps: 20,
            is_timed_race: false,
            has_extra_lap: false,
            session_time_left_s: 0.0,
            position: 1,
            current_lap_ms: 0,
            last_lap_ms,
            best_lap_ms: 0,
            normalized_spline_pos: 0.0,
            is_in_pit: false,
            is_in_pit_lane: in_pit_lane,
            pit_window_start: 0,
            pit_window_end: 0,
            mandatory_pit_done: false,
            flag: RaceFlag::None,
            tyres: TyreTelemetry::default(),
            environment: EnvironmentTelemetry::default(),
            steer_angle: 0.0,
            acc_g_lat: 0.0,
            acc_g_lon: 0.0,
            wheel_slip: WheelQuad::default(),
            car_pos_x: 0.0,
            car_pos_y: 0.0,
            car_pos_z: 0.0,
            track_length_m: 5000.0,
        }
    }

    #[test]
    fn clean_laps_compute_fuel_and_pace_trend() {
        let mut p = TelemetryProcessor::default();
        p.process_frame(&make_frame(1, 0, 50.0, 0, false, "gt3"), None);
        let t1 = p.process_frame(&make_frame(2, 1, 47.4, 108_500, false, "gt3"), None);
        p.process_frame(&make_frame(3, 2, 44.6, 108_200, false, "gt3"), None);
        let t3 = p.process_frame(&make_frame(4, 3, 41.8, 107_600, false, "gt3"), None);

        assert_eq!(t1.completed_lap.unwrap().fuel_used_liters, Some(2.6));
        assert_eq!(t3.fuel_metrics.quality, DataQuality::Derived);
        assert_eq!(t3.fuel_metrics.sample_laps_count, 3);
        assert_eq!(t3.fuel_metrics.avg_per_lap_liters, Some(2.733));
        assert_eq!(t3.pace.best_lap_ms, Some(107_600));
        assert_eq!(t3.pace.trend, PaceTrend::Improving);
    }

    #[test]
    fn excludes_pit_laps_and_refueling_spikes() {
        let mut p = TelemetryProcessor::default();
        p.process_frame(&make_frame(1, 0, 40.0, 0, false, "gt3"), None);
        p.process_frame(&make_frame(2, 1, 37.5, 108_000, false, "gt3"), None);
        p.process_frame(&make_frame(3, 1, 36.0, 108_000, true, "gt3"), None);
        let pit = p.process_frame(&make_frame(4, 2, 70.0, 125_000, true, "gt3"), None);

        let lap = pit.completed_lap.unwrap();
        assert!(!lap.is_valid_for_fuel);
        assert!(!lap.is_valid_for_pace);
        assert_eq!(pit.fuel_metrics.sample_laps_count, 1);
        assert_eq!(pit.fuel_metrics.avg_per_lap_liters, Some(2.5));
    }

    #[test]
    fn excludes_standing_start_and_yellow_flag_and_tracks_limiting_wheel_and_pit_transit() {
        let mut p = TelemetryProcessor::default();
        let mut f0 = make_frame(1, 0, 50.0, 0, false, "gt3");
        f0.speed_kmh = 0.0; // Standing grid start!
        f0.tyres.compound = "Soft".into();
        f0.tyres.wear_pct = WheelQuad {
            fl: Some(99.0),
            fr: Some(99.5),
            rl: Some(99.4),
            rr: Some(99.6),
        };
        p.process_frame(&f0, None);

        // Lap 1 completes from standing grid -> excluded from clean pace/fuel averages
        let mut f1 = make_frame(2, 1, 46.8, 114_000, false, "gt3");
        f1.tyres.compound = "Soft".into();
        f1.tyres.wear_pct = WheelQuad {
            fl: Some(96.0),
            fr: Some(97.5),
            rl: Some(97.8),
            rr: Some(98.0),
        };
        let t1 = p.process_frame(&f1, None);
        let l1 = t1.completed_lap.unwrap();
        assert!(!l1.is_valid_for_pace);
        assert!(!l1.is_valid_for_fuel);
        assert_eq!(l1.limiting_wheel.as_deref(), Some("FL"));

        // Lap 2 clean flying lap -> FL wears from 96.0% to 92.8% (delta 3.2%)
        let mut f2 = make_frame(3, 2, 44.3, 108_000, false, "gt3");
        f2.tyres.compound = "Soft".into();
        f2.tyres.wear_pct = WheelQuad {
            fl: Some(92.8),
            fr: Some(95.4),
            rl: Some(96.0),
            rr: Some(96.2),
        };
        let t2 = p.process_frame(&f2, None);
        let l2 = t2.completed_lap.unwrap();
        assert!(l2.is_valid_for_pace);
        assert!(l2.is_valid_for_fuel);
        assert_eq!(l2.stint_lap_index, 2);
        assert_eq!(l2.wear_delta_pct, Some(3.2));

        // Pit lane transit measurement: enter at t=10s spline=0.95, stop 10s in box, exit at t=45s spline=0.05
        let mut p_in = make_frame(10, 2, 43.0, 108_000, true, "gt3");
        p_in.timestamp_ms = 10_000;
        p_in.normalized_spline_pos = 0.95;
        p_in.speed_kmh = 80.0;
        p.process_frame(&p_in, None);

        let mut p_box = make_frame(11, 2, 70.0, 108_000, true, "gt3");
        p_box.timestamp_ms = 20_000;
        p_box.is_in_pit = true;
        p_box.speed_kmh = 0.0;
        p.process_frame(&p_box, None);

        let mut p_box_done = make_frame(12, 2, 70.0, 108_000, true, "gt3");
        p_box_done.timestamp_ms = 30_000;
        p_box_done.is_in_pit = false;
        p_box_done.speed_kmh = 80.0;
        p.process_frame(&p_box_done, None);

        let mut p_out = make_frame(13, 3, 69.8, 130_000, false, "gt3");
        p_out.timestamp_ms = 45_000;
        p_out.normalized_spline_pos = 0.05;
        p_out.speed_kmh = 160.0;
        let tout = p.process_frame(&p_out, None);
        // Total in pit lane = 35s, stationary in box = 10s => moving = 25s; normal track 10% of 108s = 10.8s => ~14.2s net loss
        let loss = tout.measured_pit_transit_loss_s.expect("pit transit loss");
        assert!((loss - 14.2).abs() < 1.0);
    }

    #[test]
    fn resets_when_car_changes() {
        let mut p = TelemetryProcessor::default();
        p.process_frame(&make_frame(1, 0, 40.0, 0, false, "car_a"), None);
        p.process_frame(&make_frame(2, 1, 37.0, 108_000, false, "car_a"), None);
        let switched = p.process_frame(&make_frame(3, 0, 60.0, 0, false, "car_b"), None);

        assert!(switched.session_changed);
        assert_eq!(switched.fuel_metrics.sample_laps_count, 0);
        assert_eq!(switched.fuel_metrics.quality, DataQuality::Unavailable);
    }
}
