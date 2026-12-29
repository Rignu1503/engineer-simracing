//! Stateful telemetry processor detecting session changes, lap crossings, and fuel burn.

use crate::core::models::{FuelMetrics, LapSummary, PaceAnalysis, TelemetryFrame};

use super::fuel_tracker::FuelConsumptionTracker;
use super::lap_tracker::LapTracker;

pub struct ProcessedTick {
    pub completed_lap: Option<LapSummary>,
    pub session_changed: bool,
    pub pace: PaceAnalysis,
    pub fuel_metrics: FuelMetrics,
    pub reference_lap_ms: Option<i32>,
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
pub struct TelemetryProcessor {
    lap_tracker: LapTracker,
    fuel_tracker: FuelConsumptionTracker,
    session_signature: Option<(String, String, String, String)>,
    last_completed_laps: Option<i32>,
    lap_start_fuel: Option<f32>,
    entered_pit_this_lap: bool,
    started_from_pit: bool,
}

impl TelemetryProcessor {
    pub fn reset(&mut self) {
        self.lap_tracker.reset();
        self.fuel_tracker.reset();
        self.session_signature = None;
        self.last_completed_laps = None;
        self.lap_start_fuel = None;
        self.entered_pit_this_lap = false;
        self.started_from_pit = false;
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
        }
    }

    fn handle_session_change(
        &mut self,
        frame: &TelemetryFrame,
        signature: (String, String, String, String),
    ) {
        self.lap_tracker.reset();
        self.fuel_tracker.reset();
        self.session_signature = Some(signature);
        self.last_completed_laps = Some(frame.completed_laps);
        self.lap_start_fuel = Some(frame.fuel_liters);
        let in_pit = frame.is_in_pit || frame.is_in_pit_lane;
        self.entered_pit_this_lap = in_pit;
        self.started_from_pit = in_pit;
    }

    fn finalize_lap(&mut self, frame: &TelemetryFrame) -> LapSummary {
        let lap_start_fuel = self.lap_start_fuel.unwrap_or(frame.fuel_liters);
        let is_in_lap = self.entered_pit_this_lap;
        let is_out_lap = self.started_from_pit;
        let is_valid_for_pace = !is_in_lap && !is_out_lap && frame.last_lap_ms > 0;
        let is_valid_for_fuel = !is_in_lap && !is_out_lap;

        let fuel_used =
            self.fuel_tracker
                .record_lap_burn(lap_start_fuel, frame.fuel_liters, is_valid_for_fuel);

        let summary = LapSummary {
            lap_number: frame.completed_laps,
            lap_time_ms: frame.last_lap_ms,
            fuel_start_liters: (lap_start_fuel * 1000.0).round() / 1000.0,
            fuel_end_liters: (frame.fuel_liters * 1000.0).round() / 1000.0,
            fuel_used_liters: fuel_used,
            is_valid_for_fuel: fuel_used.is_some(),
            is_valid_for_pace,
            is_in_lap,
            is_out_lap,
            tyre_compound: frame.tyres.compound.clone(),
            avg_wear_pct: average_wear(frame),
            recorded_at_ms: frame.timestamp_ms,
        };
        self.lap_tracker.record_lap(summary.clone());

        self.last_completed_laps = Some(frame.completed_laps);
        self.lap_start_fuel = Some(frame.fuel_liters);
        let in_pit = frame.is_in_pit || frame.is_in_pit_lane;
        self.started_from_pit = in_pit;
        self.entered_pit_this_lap = in_pit;
        summary
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::models::{
        DataQuality, EnvironmentTelemetry, PaceTrend, RaceFlag, SessionType, SimStatus,
        SourceMode, TyreTelemetry,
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
            source_mode: SourceMode::Replay,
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
            wheel_slip: crate::core::models::WheelQuad::default(),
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
    fn resets_when_car_changes() {
        let mut p = TelemetryProcessor::default();
        p.process_frame(&make_frame(1, 0, 40.0, 0, false, "car_a"), None);
        p.process_frame(&make_frame(2, 1, 37.0, 108_000, false, "car_a"), None);
        let switched = p.process_frame(&make_frame(3, 0, 60.0, 0, false, "car_b"), None);

        assert!(switched.session_changed);
        assert_eq!(switched.fuel_metrics.quality, DataQuality::Unavailable);
        assert_eq!(switched.fuel_metrics.sample_laps_count, 0);
    }
}
