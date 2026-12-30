//! 50 Hz AC1 / 10 Hz Replay telemetry polling worker, compound discovery, and disconnect lifecycle.

use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

use crate::analysis::comparator::evaluate_live_corner;
use crate::analysis::corner_detector::detect_corners;
use crate::core::models::{
    ConnectionState, DataQuality, FuelStrategySnapshot, PaceAnalysis, SourceMode, TelemetryFrame,
    TyreCompoundInfo,
};
use crate::core::runtime::EngineerRuntime;
use crate::core::shared_state::{ActiveReferenceTrace, AdapterCommand, SharedState};
use crate::simulators::assetto_corsa::adapter::AssettoCorsaAdapter;
use crate::simulators::assetto_corsa::car_data::discover_car_compound_entries;
use crate::simulators::base::SimulatorAdapter;
use crate::simulators::replay::adapter::TelemetryReplayAdapter;
use crate::strategy::calculator::calculate_fuel_strategy;

const AC1_POLL_INTERVAL: Duration = Duration::from_millis(20); // 50 Hz
const REPLAY_POLL_INTERVAL: Duration = Duration::from_millis(100); // 10 Hz
const UI_EMIT_MIN_INTERVAL: Duration = Duration::from_millis(100); // 10 Hz throttled

impl EngineerRuntime {
    pub fn start_polling(self: &Arc<Self>) {
        let Ok(mut slot) = self.poll_handle.lock() else {
            return;
        };
        if slot.is_some() {
            return;
        }
        self.stop_flag.store(false, Ordering::SeqCst);
        let rt = Arc::clone(self);
        let handle = thread::Builder::new()
            .name("fda-sim-poller".into())
            .spawn(move || rt.poll_loop())
            .ok();
        *slot = handle;
    }

    pub(crate) fn poll_loop(&self) {
        let mut ac_adapter = AssettoCorsaAdapter::new();
        let mut replay_adapter = TelemetryReplayAdapter::default();
        let mut use_replay = self
            .shared
            .read()
            .is_ok_and(|g| g.active_source == "replay");
        let mut last_emit = Instant::now() - UI_EMIT_MIN_INTERVAL;

        while !self.stop_flag.load(Ordering::Relaxed) {
            if let Ok(mut cmd_slot) = self.pending_cmd.lock() {
                if let Some(AdapterCommand::Switch {
                    source,
                    reset_replay,
                }) = cmd_slot.take()
                {
                    ac_adapter.disconnect();
                    replay_adapter.disconnect();
                    use_replay = source == "replay";
                    if use_replay && reset_replay {
                        replay_adapter.reset();
                    }
                    self.diag.info(
                        "SIM_AC1",
                        format!("Fuente activa cambiada a {source}"),
                        None,
                    );
                }
            }

            ac_adapter.set_pitstop_auto_apply(self.pitstop_auto_apply.load(Ordering::Relaxed));

            let interval = if use_replay {
                REPLAY_POLL_INTERVAL
            } else {
                AC1_POLL_INTERVAL
            };
            let adapter: &mut dyn SimulatorAdapter = if use_replay {
                &mut replay_adapter
            } else {
                &mut ac_adapter
            };

            if !adapter.is_connected() && !adapter.connect() {
                if self.handle_disconnect() {
                    self.emit_snapshot();
                }
                self.wake.wait_timeout(Duration::from_secs(1));
                continue;
            }

            match adapter.read_frame() {
                Some(frame) => {
                    let completed_lap = self.process_frame(&frame);
                    if completed_lap || last_emit.elapsed() >= UI_EMIT_MIN_INTERVAL {
                        self.emit_snapshot();
                        last_emit = Instant::now();
                    }
                }
                None => {
                    if !adapter.is_connected() && self.handle_disconnect() {
                        self.emit_snapshot();
                    }
                }
            }

            self.wake.wait_timeout(interval);
        }

        ac_adapter.disconnect();
        replay_adapter.disconnect();
    }

    pub(crate) fn process_frame(&self, frame: &TelemetryFrame) -> bool {
        let mut completed = false;
        let Ok(mut guard) = self.shared.write() else {
            return false;
        };

        let target_state = if frame.source_mode == SourceMode::Replay {
            ConnectionState::Replay
        } else {
            ConnectionState::Connected
        };
        if guard.connection_state != target_state {
            self.diag.info(
                "SIM_AC1",
                format!(
                    "Conectado a {} ({} en {})",
                    frame.simulator_name, frame.car_model, frame.track_name
                ),
                None,
            );
        }
        guard.connection_state = target_state;

        let baseline = self
            .config_store
            .get_car_profile(&frame.car_model)
            .and_then(|p| p.baseline_fuel_per_lap_liters);

        let processed = guard.processor.process_frame(frame, baseline);

        if processed.session_changed {
            let source_mode_str = if frame.source_mode == SourceMode::Replay {
                "REPLAY"
            } else {
                "LIVE"
            };
            self.session_store.start_session(
                &frame.simulator_name,
                source_mode_str,
                &frame.car_model,
                &frame.track_name,
                &frame.track_config,
                frame.session_type.as_str(),
            );
            guard.trace_recorder.reset();
            guard.last_completed_lap_id = None;

            if let Some(ref active) = guard.active_reference {
                let same_scope = active.car_model.eq_ignore_ascii_case(&frame.car_model)
                    && active.track_name.eq_ignore_ascii_case(&frame.track_name)
                    && active.track_config.eq_ignore_ascii_case(&frame.track_config);
                if !same_scope {
                    guard.active_reference = None;
                    guard.explicit_reference_id = None;
                }
            }

            self.refresh_compounds_locked(&mut guard, frame);
            if guard.active_reference.is_none() {
                if let Some((best_rec, best_trace)) =
                    self.session_store.get_best_lap_for_car_track_in_mode(
                        &frame.car_model,
                        &frame.track_name,
                        &frame.track_config,
                        Some(source_mode_str),
                        &guard.settings.driver_name,
                    )
                {
                    let corners = detect_corners(&best_trace);
                    guard.active_reference = Some(ActiveReferenceTrace {
                        label: format!("Mejor propia (Vta {})", best_rec.lap_number),
                        car_model: best_rec.car_model,
                        track_name: best_rec.track_name,
                        track_config: best_rec.track_config,
                        samples: best_trace,
                        corners,
                    });
                }
            }
        }

        if let Some(ref lap) = processed.completed_lap {
            let finalized_trace = guard.trace_recorder.finalize_lap();
            if let Some(lap_id) = self.session_store.record_lap(lap) {
                if let (Some(trace), Some(session_id)) =
                    (finalized_trace, self.session_store.active_session_id())
                {
                    if !trace.samples.is_empty() {
                        self.session_store.record_lap_trace(
                            lap_id,
                            session_id,
                            trace.track_length_m,
                            &trace.samples,
                        );
                        if lap.is_valid_for_pace {
                            guard.last_completed_lap_id = Some(lap_id);
                        }
                        let replace_auto = guard.active_reference.is_none()
                            || (guard.active_reference.as_ref().is_some_and(|r| {
                                r.label.starts_with("Mejor propia")
                                    && r.car_model.eq_ignore_ascii_case(&frame.car_model)
                                    && r.track_name.eq_ignore_ascii_case(&frame.track_name)
                            }) && lap.is_valid_for_pace
                                && Some(lap.lap_time_ms) == processed.pace.best_lap_ms);
                        if replace_auto && lap.is_valid_for_pace {
                            let corners = detect_corners(&trace.samples);
                            guard.active_reference = Some(ActiveReferenceTrace {
                                label: format!("Mejor propia (Vta {})", lap.lap_number),
                                car_model: frame.car_model.clone(),
                                track_name: frame.track_name.clone(),
                                track_config: frame.track_config.clone(),
                                samples: trace.samples,
                                corners,
                            });
                        }
                    }
                }
            }
            completed = true;
        }

        if !frame.is_in_pit {
            guard.trace_recorder.record_tick(frame);
        }

        guard.live_corner_feedback = guard.active_reference.as_ref().and_then(|active_ref| {
            if !active_ref.car_model.eq_ignore_ascii_case(&frame.car_model)
                || !active_ref.track_name.eq_ignore_ascii_case(&frame.track_name)
            {
                return None;
            }
            evaluate_live_corner(frame, &active_ref.samples, &active_ref.corners, &active_ref.label)
        });

        guard.pace = processed.pace;
        let margin = guard.settings.safety_margin_laps;
        guard.strategy = calculate_fuel_strategy(
            Some(frame),
            &processed.fuel_metrics,
            processed.reference_lap_ms,
            margin,
        );
        guard.telemetry = Some(frame.clone());
        completed
    }

    pub(crate) fn refresh_compounds_locked(&self, guard: &mut SharedState, frame: &TelemetryFrame) {
        if !guard.last_discovered_car.is_empty() && guard.last_discovered_car == frame.car_model {
            return;
        }
        guard.last_discovered_car = frame.car_model.clone();

        if !frame.tyres.available_compounds.is_empty() {
            guard.available_compounds = frame.tyres.available_compounds.clone();
            guard.available_compound_entries = frame
                .tyres
                .available_compounds
                .iter()
                .enumerate()
                .map(|(index, name)| TyreCompoundInfo {
                    index,
                    name: name.clone(),
                    short_name: String::new(),
                })
                .collect();
            guard.compounds_source = frame.tyres.available_compounds_quality;
            return;
        }

        let discovered =
            discover_car_compound_entries(&guard.settings.ac_install_dir, &frame.car_model);
        if !discovered.compounds.is_empty() {
            self.diag.info(
                "SIM_AC1",
                format!(
                    "Compuestos detectados para {}: {}",
                    frame.car_model,
                    discovered.compounds.join(", ")
                ),
                None,
            );
            guard.available_compounds = discovered.compounds;
            guard.available_compound_entries = discovered.entries;
            guard.compounds_source = discovered.quality;
            return;
        }

        if let Some(profile) = self.config_store.get_car_profile(&frame.car_model) {
            if !profile.available_compounds.is_empty() {
                guard.available_compound_entries = profile
                    .available_compounds
                    .iter()
                    .enumerate()
                    .map(|(index, name)| TyreCompoundInfo {
                        index,
                        name: name.clone(),
                        short_name: String::new(),
                    })
                    .collect();
                guard.available_compounds = profile.available_compounds;
                guard.compounds_source = DataQuality::ManualProfile;
                return;
            }
        }

        guard.available_compounds.clear();
        guard.available_compound_entries.clear();
        guard.compounds_source = DataQuality::Unavailable;
    }

    pub(crate) fn recalculate_strategy_locked(&self, guard: &mut SharedState) {
        let Some(frame) = guard.telemetry.clone() else {
            return;
        };
        let baseline = self
            .config_store
            .get_car_profile(&frame.car_model)
            .and_then(|p| p.baseline_fuel_per_lap_liters);
        let processed = guard.processor.process_frame(&frame, baseline);
        guard.pace = processed.pace;
        guard.strategy = calculate_fuel_strategy(
            Some(&frame),
            &processed.fuel_metrics,
            processed.reference_lap_ms,
            guard.settings.safety_margin_laps,
        );
    }

    pub(crate) fn handle_disconnect(&self) -> bool {
        if let Ok(mut guard) = self.shared.write() {
            return self.handle_disconnect_locked(&mut guard);
        }
        false
    }

    pub(crate) fn handle_disconnect_locked(&self, guard: &mut SharedState) -> bool {
        if guard.connection_state == ConnectionState::Disconnected {
            return false;
        }
        self.diag
            .info("SIM_AC1", "Simulador desconectado; estado reiniciado.", None);
        guard.connection_state = ConnectionState::Disconnected;
        guard.telemetry = None;
        guard.live_corner_feedback = None;
        guard.last_completed_lap_id = None;
        guard.pace = PaceAnalysis::default();
        guard.strategy = FuelStrategySnapshot::default();
        guard.processor.reset();
        guard.trace_recorder.reset();
        guard.available_compounds.clear();
        guard.available_compound_entries.clear();
        guard.compounds_source = DataQuality::Unavailable;
        guard.last_discovered_car.clear();
        true
    }
}
