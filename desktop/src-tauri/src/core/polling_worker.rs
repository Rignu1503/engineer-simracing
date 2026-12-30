//! 50 Hz Assetto Corsa live telemetry polling worker, passive setup capture,
//! automatic benchmark persistence, compound discovery, and disconnect lifecycle.

use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

use crate::analysis::comparator::evaluate_live_corner;
use crate::analysis::corner_detector::detect_corners;
use crate::analysis::setup_validator::resolve_active_car_setup;
use crate::analysis::track_geometry::load_disk_track_ribbon;
use crate::core::models::{
    now_ms, ConnectionState, DataQuality, FuelStrategySnapshot, PaceAnalysis, SetupSourceKind,
    TelemetryFrame, TyreCompoundInfo,
};
use crate::core::runtime::EngineerRuntime;
use crate::core::shared_state::{ActiveReferenceTrace, SharedState};
use crate::simulators::assetto_corsa::adapter::AssettoCorsaAdapter;
use crate::simulators::assetto_corsa::car_data::discover_car_compound_entries;
use crate::simulators::base::SimulatorAdapter;
use crate::storage::session_store::{LapRecordContext, SessionStartContext};
use crate::strategy::calculator::{calculate_enriched_live_strategy, LiveStrategyContext};

const AC1_POLL_INTERVAL: Duration = Duration::from_millis(20); // 50 Hz
const UI_EMIT_MIN_INTERVAL: Duration = Duration::from_millis(100); // 10 Hz throttled

impl EngineerRuntime {
    pub fn start_polling(self: &Arc<Self>) {
        self.start_polling_with_adapter(Box::new(AssettoCorsaAdapter::new()));
    }

    pub fn start_polling_with_adapter(
        self: &Arc<Self>,
        adapter: Box<dyn SimulatorAdapter>,
    ) {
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
            .spawn(move || rt.poll_loop(adapter))
            .ok();
        *slot = handle;
    }

    pub(crate) fn poll_loop(&self, mut adapter: Box<dyn SimulatorAdapter>) {
        let mut last_emit = Instant::now() - UI_EMIT_MIN_INTERVAL;

        while !self.stop_flag.load(Ordering::Relaxed) {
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

            self.wake.wait_timeout(AC1_POLL_INTERVAL);
        }

        adapter.disconnect();
    }

    pub(crate) fn process_frame(&self, frame: &TelemetryFrame) -> bool {
        let mut completed = false;
        let mut refresh_benchmarks_target: Option<(String, String, String, String)> = None;

        {
            let Ok(mut guard) = self.shared.write() else {
                return false;
            };

            if guard.connection_state != ConnectionState::Connected {
                self.diag.info(
                    "SIM_AC1",
                    format!(
                        "Conectado a {} ({} en {})",
                        frame.simulator_name, frame.car_model, frame.track_name
                    ),
                    None,
                );
            }
            guard.connection_state = ConnectionState::Connected;

            let baseline = self
                .config_store
                .get_car_profile(&frame.car_model)
                .and_then(|p| p.baseline_fuel_per_lap_liters);

            let processed = guard.processor.process_frame(frame, baseline);

            if processed.session_changed {
                let detected_setup =
                    resolve_active_car_setup(&frame.car_model, &frame.track_name, now_ms());
                if let Some(ref s) = detected_setup {
                    self.diag.info(
                        "SIM_AC1",
                        format!(
                            "Setup detectado para {}: «{}» ({})",
                            frame.car_model,
                            s.setup_name,
                            s.source.as_str()
                        ),
                        None,
                    );
                }
                let driver_name = if !frame.driver_name.trim().is_empty() {
                    frame.driver_name.as_str()
                } else {
                    guard.settings.driver_name.as_str()
                };
                self.session_store
                    .start_session_with_context(&SessionStartContext {
                        simulator_name: &frame.simulator_name,
                        car_model: &frame.car_model,
                        track_name: &frame.track_name,
                        track_config: &frame.track_config,
                        session_type: frame.session_type.as_str(),
                        driver_name,
                        air_temp_c: frame.environment.air_temp_c,
                        road_temp_c: frame.environment.road_temp_c,
                        surface_grip: frame.environment.surface_grip,
                        setup: detected_setup.as_ref(),
                    });
                guard.active_setup = detected_setup;
                guard.trace_recorder.reset();
                guard.last_completed_lap_id = None;
                guard.conversation_memory.reset_for_new_session();

                if let Some(ribbon) = load_disk_track_ribbon(
                    &guard.settings.ac_install_dir,
                    &frame.track_name,
                    &frame.track_config,
                ) {
                    self.session_store.save_cached_track_ribbon(
                        &frame.track_name,
                        &frame.track_config,
                        "FAST_LANE_AI",
                        &ribbon,
                    );
                }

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
                guard.cached_compound_rows = self.session_store.load_compound_laps_for_car_track(
                    &frame.car_model,
                    &frame.track_name,
                    &frame.track_config,
                );
                guard.cached_pit_profile = self
                    .session_store
                    .get_track_pit_profile(&frame.track_name, &frame.track_config);
                guard.pinned_strategy_id = None;
                if guard.active_reference.is_none() {
                    if let Some((best_rec, best_trace)) = self.session_store.get_best_lap_for_car_track(
                        &frame.car_model,
                        &frame.track_name,
                        &frame.track_config,
                        &guard.settings.driver_name,
                    ) {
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
                let _ = guard.conversation_memory.on_lap_completed(frame.completed_laps);
                // Re-probe passive CSP setup if not manually pinned during this session
                let allow_reprobe = guard
                    .active_setup
                    .as_ref()
                    .is_none_or(|s| s.source != SetupSourceKind::ManualOverride);
                if allow_reprobe {
                    if let Some(fresh) =
                        resolve_active_car_setup(&frame.car_model, &frame.track_name, 0)
                    {
                        guard.active_setup = Some(fresh);
                    }
                }

                let finalized_trace = guard.trace_recorder.finalize_lap();
                let lap_ctx = LapRecordContext {
                    air_temp_c: frame.environment.air_temp_c,
                    road_temp_c: frame.environment.road_temp_c,
                    surface_grip: frame.environment.surface_grip,
                    setup: guard.active_setup.as_ref(),
                };
                if let Some(lap_id) = self.session_store.record_lap_with_context(lap, &lap_ctx) {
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
                                refresh_benchmarks_target = Some((
                                    frame.car_model.clone(),
                                    frame.track_name.clone(),
                                    frame.track_config.clone(),
                                    guard.settings.driver_name.clone(),
                                ));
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
                evaluate_live_corner(
                    frame,
                    &active_ref.samples,
                    &active_ref.corners,
                    &active_ref.label,
                )
            });

            if let Some(pit_loss_s) = processed.measured_pit_transit_loss_s {
                self.session_store.record_pit_transit_sample(
                    &frame.track_name,
                    &frame.track_config,
                    pit_loss_s,
                );
                guard.cached_pit_profile = self
                    .session_store
                    .get_track_pit_profile(&frame.track_name, &frame.track_config);
                self.diag.info(
                    "STRATEGY",
                    format!(
                        "Tiempo de tránsito en pit lane medido para {}: {:.1} s",
                        frame.track_name, pit_loss_s
                    ),
                    None,
                );
            }

            guard.pace = processed.pace;
            guard.strategy = Self::compute_live_strategy_from_guard(
                &guard,
                frame,
                &processed.fuel_metrics,
                processed.reference_lap_ms,
            );
            guard.telemetry = Some(frame.clone());
        }

        // Update persisted Car + Track benchmarks outside the SharedState write lock
        if let Some((car, track, cfg, driver)) = refresh_benchmarks_target {
            self.session_store
                .refresh_car_track_benchmarks(&car, &track, &cfg, &driver);
        }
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

    pub(crate) fn compute_live_strategy_from_guard(
        guard: &SharedState,
        frame: &TelemetryFrame,
        fuel_metrics: &crate::core::models::FuelMetrics,
        reference_lap_ms: Option<i32>,
    ) -> FuelStrategySnapshot {
        let live_laps: Vec<_> = guard.processor.live_stint_laps().iter().cloned().collect();
        let pit_loss_s = guard
            .active_race_rules
            .pit_transit_loss_override_s
            .filter(|&v| v > 0.0)
            .unwrap_or(guard.cached_pit_profile.effective_transit_loss_s);
        calculate_enriched_live_strategy(&LiveStrategyContext {
            frame: Some(frame),
            fuel_metrics,
            reference_lap_ms,
            safety_margin_laps: guard.settings.safety_margin_laps,
            rules: &guard.active_race_rules,
            pit_transit_loss_s: pit_loss_s,
            known_compounds: &guard.available_compounds,
            historical_rows: &guard.cached_compound_rows,
            live_laps: &live_laps,
            pinned_plan_id: guard.pinned_strategy_id.as_deref(),
        })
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
        guard.strategy = Self::compute_live_strategy_from_guard(
            guard,
            &frame,
            &processed.fuel_metrics,
            processed.reference_lap_ms,
        );
    }

    pub(crate) fn handle_disconnect(&self) -> bool {
        let was_connected = if let Ok(mut guard) = self.shared.write() {
            self.handle_disconnect_locked(&mut guard)
        } else {
            false
        };
        if was_connected {
            self.session_store.close_active_session();
        }
        was_connected
    }

    pub(crate) fn handle_disconnect_locked(&self, guard: &mut SharedState) -> bool {
        if guard.connection_state == ConnectionState::Disconnected {
            return false;
        }
        self.diag
            .info("SIM_AC1", "Simulador desconectado; sesión cerrada.", None);
        guard.connection_state = ConnectionState::Disconnected;
        guard.telemetry = None;
        guard.live_corner_feedback = None;
        guard.last_completed_lap_id = None;
        guard.active_setup = None;
        guard.pace = PaceAnalysis::default();
        guard.strategy = FuelStrategySnapshot::default();
        guard.processor.reset();
        guard.trace_recorder.reset();
        guard.available_compounds.clear();
        guard.available_compound_entries.clear();
        guard.compounds_source = DataQuality::Unavailable;
        guard.last_discovered_car.clear();
        guard.cached_compound_rows.clear();
        guard.pinned_strategy_id = None;
        true
    }
}
