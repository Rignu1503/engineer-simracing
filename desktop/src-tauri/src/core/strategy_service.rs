//! Pre-Race and Live Race Strategy Simulator service + 1-click Pit Stop synchronization.

use crate::core::errors::DomainError;
use crate::core::models::{
    FuelStrategySnapshot, LapSummary, OptimizedStrategyPlan, PitStopPlan, PitStopRequest,
    RaceRulesConfig, RaceRulesPresetRecord, SimulateStrategyRequest, StrategyWorkspacePayload,
};
use crate::core::runtime::EngineerRuntime;
use crate::simulators::assetto_corsa::car_data::discover_car_compound_entries;
use crate::strategy::compound_profiler::{build_compound_profiles, CompoundProfilerInput};
use crate::strategy::optimizer::{
    optimize_race_strategies, resolve_total_race_laps, LiveRacePosition, OptimizerInput,
};
use crate::strategy::tactical_live::{evaluate_tactical_live_advice, TacticalLiveInput};
use crate::telemetry::processor::current_limiting_wheel;

impl EngineerRuntime {
    pub fn get_strategy_workspace(
        &self,
        car_model: Option<&str>,
        track_name: Option<&str>,
        track_config: Option<&str>,
    ) -> StrategyWorkspacePayload {
        let (target_car, target_track, target_cfg, active_rules) = {
            let guard = self.shared.read().expect("shared state lock poisoned");
            let rules_clone = guard.active_race_rules.clone();
            let live_pair = guard.telemetry.as_ref().map(|t| {
                (
                    t.car_model.clone(),
                    t.track_name.clone(),
                    t.track_config.clone(),
                )
            });
            drop(guard);

            let req_car = car_model.map(str::trim).filter(|s| !s.is_empty());
            let req_track = track_name.map(str::trim).filter(|s| !s.is_empty());
            let req_cfg = track_config.map(str::trim).unwrap_or("");

            let (car, track, cfg) = if let (Some(c), Some(t)) = (req_car, req_track) {
                (c.to_string(), t.to_string(), req_cfg.to_string())
            } else if let Some((lc, lt, lcfg)) = live_pair {
                (lc, lt, lcfg)
            } else if let Some(g) = self.list_car_track_groups().into_iter().next() {
                (g.car_model, g.track_name, g.track_config)
            } else {
                (String::new(), String::new(), String::new())
            };
            (car, track, cfg, rules_clone)
        };

        self.build_strategy_workspace_internal(
            &target_car,
            &target_track,
            &target_cfg,
            active_rules,
            true,
        )
    }

    pub fn simulate_race_strategy(
        &self,
        req: SimulateStrategyRequest,
    ) -> Result<StrategyWorkspacePayload, DomainError> {
        if let Some(manual_loss) = req.rules.pit_transit_loss_override_s {
            self.session_store.set_manual_track_pit_loss(
                &req.track_name,
                &req.track_config,
                Some(manual_loss),
            );
        } else {
            self.session_store
                .set_manual_track_pit_loss(&req.track_name, &req.track_config, None);
        }

        if let Ok(mut guard) = self.shared.write() {
            guard.active_race_rules = req.rules.clone();
            if !req.track_name.trim().is_empty() {
                guard.cached_pit_profile = self
                    .session_store
                    .get_track_pit_profile(&req.track_name, &req.track_config);
            }
            self.recalculate_strategy_locked(&mut guard);
        }
        self.emit_snapshot();

        Ok(self.build_strategy_workspace_internal(
            &req.car_model,
            &req.track_name,
            &req.track_config,
            req.rules,
            req.use_live_state,
        ))
    }

    pub fn save_race_rules_preset(
        &self,
        name: &str,
        car_model: &str,
        track_name: &str,
        track_config: &str,
        rules: RaceRulesConfig,
    ) -> Result<RaceRulesPresetRecord, DomainError> {
        let saved = self.session_store.save_race_rules_preset(
            name,
            car_model,
            track_name,
            track_config,
            rules,
        )?;
        if let Ok(mut guard) = self.shared.write() {
            guard.active_race_rules = saved.rules.clone();
            self.recalculate_strategy_locked(&mut guard);
        }
        self.emit_snapshot();
        Ok(saved)
    }

    pub fn delete_race_rules_preset(&self, preset_id: &str) -> Result<(), DomainError> {
        self.session_store.delete_race_rules_preset(preset_id)
    }

    pub fn pin_active_strategy(&self, plan_id: Option<String>) -> FuelStrategySnapshot {
        let snap = if let Ok(mut guard) = self.shared.write() {
            guard.pinned_strategy_id = plan_id.filter(|s| !s.trim().is_empty());
            self.recalculate_strategy_locked(&mut guard);
            guard.strategy.clone()
        } else {
            FuelStrategySnapshot::default()
        };
        self.emit_snapshot();
        snap
    }

    pub fn apply_strategy_to_pit_stop(
        &self,
        plan_id: Option<&str>,
        origin: &str,
    ) -> Result<PitStopPlan, DomainError> {
        let req = {
            let guard = self
                .shared
                .read()
                .map_err(|_| DomainError::PitStopValidation("Estado ocupado.".into()))?;

            let current_lap = guard
                .telemetry
                .as_ref()
                .map(|t| t.completed_laps)
                .unwrap_or(0);

            let selected_plan: Option<&OptimizedStrategyPlan> = plan_id
                .and_then(|pid| guard.strategy.optimized_plans.iter().find(|p| p.id == pid))
                .or_else(|| {
                    guard.pinned_strategy_id.as_deref().and_then(|pid| {
                        guard.strategy.optimized_plans.iter().find(|p| p.id == pid)
                    })
                })
                .or_else(|| {
                    guard
                        .strategy
                        .optimized_plans
                        .iter()
                        .find(|p| p.is_recommended && p.is_feasible)
                })
                .or_else(|| guard.strategy.optimized_plans.iter().find(|p| p.is_feasible));

            if let Some(plan) = selected_plan {
                if plan.stops == 0 || plan.pit_laps.is_empty() {
                    return Err(DomainError::PitStopValidation(
                        "La estrategia seleccionada es a 0 paradas (no requiere entrada a boxes)."
                            .into(),
                    ));
                }
                let stop_idx = plan
                    .pit_laps
                    .iter()
                    .position(|&l| l >= current_lap)
                    .unwrap_or(0);
                let target_lap = plan.pit_laps.get(stop_idx).copied();
                let fuel_add = plan
                    .fuel_to_add_per_stop_liters
                    .get(stop_idx)
                    .copied()
                    .unwrap_or(0.0);
                let next_compound = plan
                    .compounds_sequence
                    .get(stop_idx + 1)
                    .or_else(|| plan.compounds_sequence.last())
                    .cloned();

                PitStopRequest {
                    compound: next_compound,
                    fuel_to_add_liters: Some(fuel_add),
                    change_tyres: true,
                    refuel: fuel_add > 0.05,
                    target_lap,
                    repair_bodywork: false,
                    origin: origin.to_string(),
                }
            } else {
                let Some(target_lap) = guard.strategy.recommended_pit_lap else {
                    return Err(DomainError::PitStopValidation(
                        "Aún no hay una parada recomendada con datos suficientes.".into(),
                    ));
                };
                let fuel_add = guard
                    .strategy
                    .recommended_fuel_to_add_liters
                    .unwrap_or(0.0);
                let default_compound = guard.available_compounds.first().cloned();
                let change_tyres = default_compound.is_some();
                PitStopRequest {
                    compound: default_compound,
                    fuel_to_add_liters: Some(fuel_add),
                    change_tyres,
                    refuel: fuel_add > 0.05,
                    target_lap: Some(target_lap),
                    repair_bodywork: false,
                    origin: origin.to_string(),
                }
            }
        };

        self.prepare_pit_stop(&req)
    }

    fn build_strategy_workspace_internal(
        &self,
        car_model: &str,
        track_name: &str,
        track_config: &str,
        mut rules: RaceRulesConfig,
        use_live_if_matching: bool,
    ) -> StrategyWorkspacePayload {
        let historical_rows = self.session_store.load_compound_laps_for_car_track(
            car_model,
            track_name,
            track_config,
        );
        let mut pit_profile = self
            .session_store
            .get_track_pit_profile(track_name, track_config);
        if let Some(ov) = rules.pit_transit_loss_override_s.filter(|&v| v > 0.0) {
            pit_profile.manual_transit_loss_s = Some(ov);
            pit_profile.effective_transit_loss_s = ov;
        }
        let presets =
            self.session_store
                .list_race_rules_presets(car_model, track_name, track_config);

        let (
            ac_install_dir,
            live_frame,
            live_laps,
            live_compounds,
            live_fuel_metrics,
            live_ref_ms,
            pinned_id,
            safety_margin,
        ) = {
            let guard = self.shared.read().expect("shared state lock poisoned");
            let matching_frame = guard.telemetry.clone().filter(|t| {
                !car_model.is_empty()
                    && t.car_model.eq_ignore_ascii_case(car_model)
                    && t.track_name.eq_ignore_ascii_case(track_name)
                    && t.track_config.eq_ignore_ascii_case(track_config)
            });
            let laps: Vec<LapSummary> = if matching_frame.is_some() {
                guard.processor.live_stint_laps().iter().cloned().collect()
            } else {
                Vec::new()
            };
            let comps = if matching_frame.is_some() {
                guard.available_compounds.clone()
            } else {
                Vec::new()
            };
            (
                guard.settings.ac_install_dir.clone(),
                matching_frame,
                laps,
                comps,
                guard.strategy.fuel_metrics.clone(),
                guard.pace.rolling_avg_ms.map(|v| v.round() as i32).or(guard.pace.best_lap_ms),
                guard.pinned_strategy_id.clone(),
                guard.settings.safety_margin_laps,
            )
        };

        if rules.safety_margin_laps <= 0.0 {
            rules.safety_margin_laps = safety_margin;
        }

        let mut known_compounds = live_compounds;
        if known_compounds.is_empty() && !car_model.is_empty() {
            let discovered = discover_car_compound_entries(&ac_install_dir, car_model);
            known_compounds = discovered.compounds;
        }
        if let Some(profile) = self.config_store.get_car_profile(car_model) {
            for c in profile.available_compounds {
                if !known_compounds.iter().any(|k| k.eq_ignore_ascii_case(&c)) {
                    known_compounds.push(c);
                }
            }
        }
        for c in self.session_store.list_distinct_compounds_for_car_track(
            car_model,
            track_name,
            track_config,
        ) {
            if !known_compounds.iter().any(|k| k.eq_ignore_ascii_case(&c)) {
                known_compounds.push(c);
            }
        }

        let baseline_burn = live_fuel_metrics
            .conservative_per_lap_liters
            .or_else(|| {
                self.config_store
                    .get_car_profile(car_model)
                    .and_then(|p| p.baseline_fuel_per_lap_liters)
            });

        let compound_profiles = build_compound_profiles(&CompoundProfilerInput {
            known_compounds: &known_compounds,
            historical_rows: &historical_rows,
            live_laps: if use_live_if_matching { &live_laps } else { &[] },
            manual_overrides: &rules.manual_compound_overrides,
            fuel_weight_penalty_s_per_kg_lap: rules.fuel_weight_penalty_s_per_kg_lap,
            min_safe_tyre_life_pct: rules.min_safe_tyre_life_pct,
            fallback_fuel_burn_l_per_lap: baseline_burn,
        });

        let max_fuel_liters = rules
            .max_fuel_override_liters
            .filter(|&v| v > 5.0)
            .or_else(|| live_frame.as_ref().map(|f| f.max_fuel_liters).filter(|&v| v > 5.0))
            .unwrap_or(100.0);

        let is_live_matching = use_live_if_matching && live_frame.is_some();
        let estimated_total_laps =
            resolve_total_race_laps(&rules, &compound_profiles, live_ref_ms);

        let live_pos = if is_live_matching {
            live_frame.as_ref().map(|f| {
                let rem = if f.total_laps > 0 && !f.is_timed_race {
                    Some((f.total_laps - f.completed_laps).max(1) as f32)
                } else {
                    None
                };
                LiveRacePosition {
                    current_lap: f.completed_laps,
                    remaining_laps_override: rem,
                    current_fuel_liters: f.fuel_liters,
                    current_compound: &f.tyres.compound,
                    current_stint_laps_done: live_laps
                        .last()
                        .map(|l| l.stint_lap_index)
                        .unwrap_or(1),
                    current_min_wear_pct: current_limiting_wheel(f).0,
                    mandatory_pit_done: f.mandatory_pit_done,
                }
            })
        } else {
            None
        };

        let plans = if car_model.trim().is_empty() && compound_profiles.is_empty() {
            Vec::new()
        } else {
            optimize_race_strategies(&OptimizerInput {
                rules: &rules,
                pit_transit_loss_s: pit_profile.effective_transit_loss_s,
                max_fuel_liters,
                compound_profiles: &compound_profiles,
                fallback_burn_l_per_lap: baseline_burn,
                fallback_lap_time_ms: live_ref_ms,
                pinned_plan_id: pinned_id.as_deref(),
                live_state: live_pos,
            })
        };

        let tactical_advice = live_frame.as_ref().map(|f| {
            let rem = (estimated_total_laps - f.completed_laps).max(0) as f32;
            evaluate_tactical_live_advice(&TacticalLiveInput {
                frame: f,
                rules: &rules,
                pit_transit_loss_s: pit_profile.effective_transit_loss_s,
                remaining_laps: Some(rem),
                burn_per_lap_liters: baseline_burn
                    .or_else(|| compound_profiles.iter().find_map(|p| p.fuel_burn_l_per_lap)),
                historical_wear_for_current: None,
                live_laps: &live_laps,
                compound_profiles: &compound_profiles,
                optimized_plans: &plans,
                pinned_plan_id: pinned_id.as_deref(),
            })
        });

        let status_note = if car_model.trim().is_empty() {
            "Selecciona o rueda una sesión en Assetto Corsa para generar perfiles reales por compuesto."
                .to_string()
        } else if compound_profiles.iter().all(|p| p.base_lap_time_ms.is_none()) {
            "Aún no hay vueltas limpias en SQLite para este coche y circuito; puedes rodar en práctica o introducir una estimación manual."
                .to_string()
        } else if is_live_matching {
            "Optimizando en vivo con telemetría actual + histórico SQLite.".to_string()
        } else {
            "Simulación Pre-Carrera basada en vueltas reales guardadas en SQLite.".to_string()
        };

        StrategyWorkspacePayload {
            car_model: car_model.to_string(),
            track_name: track_name.to_string(),
            track_config: track_config.to_string(),
            is_live_session_matching: is_live_matching,
            estimated_total_race_laps: estimated_total_laps,
            max_fuel_liters,
            rules,
            presets,
            pit_profile,
            compound_profiles,
            plans,
            pinned_plan_id: pinned_id,
            tactical_advice,
            status_note,
        }
    }
}
