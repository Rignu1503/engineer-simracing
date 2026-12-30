//! Telemetry analysis & historical Car/Track hub service: grouped records, setup validation & value diff,
//! `.fdalap` export/import, active references, and Theoretical Best comparison.

use std::collections::BTreeMap;

use uuid::Uuid;

use crate::analysis::comparator::{compare_traces, CompareLapMeta};
use crate::analysis::corner_detector::detect_corners;
use crate::analysis::reference_io::{
    check_compatibility, list_ac_setup_files, parse_fdalap, serialize_fdalap,
    ReferenceLapCompatibility, TargetLapCompatibility, FDALAP_FORMAT_VERSION,
};
use crate::analysis::setup_validator::{
    compare_setup_parameters, discover_ac_setup_catalog_in_docs, resolve_active_car_setup,
};
use crate::analysis::theoretical_best::{
    build_theoretical_summary, synthesize_theoretical_best,
};
use crate::analysis::track_geometry::{
    calibrate_and_project_track_ribbon, load_disk_track_ribbon,
};
use crate::core::errors::DomainError;
use crate::core::models::{
    now_ms, AcSetupFileInfo, CarTrackGroupSummary, CarTrackOverview, CompatibilityReport,
    FdaLapFile, LapComparisonResult, ReferenceLapRecord, ResolvedActiveSetup, SessionRecord,
    SetupCompatibility, SetupDiffReport, SetupSourceKind, StoredLapRecord,
};
use crate::core::runtime::EngineerRuntime;
use crate::core::shared_state::ActiveReferenceTrace;
use crate::simulators::assetto_corsa::car_data::resolve_ac_documents_dir;

impl EngineerRuntime {
    pub fn list_sessions(&self, limit: usize) -> Vec<SessionRecord> {
        self.session_store.list_sessions(limit.clamp(1, 200))
    }

    pub fn list_car_track_groups(&self) -> Vec<CarTrackGroupSummary> {
        let driver = self.get_settings().driver_name;
        self.session_store.list_car_track_groups(&driver)
    }

    pub fn get_car_track_overview(
        &self,
        car_model: &str,
        track_name: &str,
        track_config: &str,
        session_kind_filter: &str,
    ) -> Result<CarTrackOverview, DomainError> {
        let driver = self.get_settings().driver_name;
        let detected_info =
            resolve_active_car_setup(car_model, track_name, 0).map(|res| AcSetupFileInfo {
                name: res.setup_name,
                path: res.matched_file_path.unwrap_or_default(),
                sha256_hash: res.chassis_hash.clone(),
                scope: res.source.as_str().to_lowercase(),
                chassis_hash: res.chassis_hash,
                trim_hash: res.trim_hash,
                parameter_count: res.parameters.len(),
                modified_at_ms: now_ms(),
            });
        self.session_store.get_car_track_overview(
            car_model,
            track_name,
            track_config,
            session_kind_filter,
            &driver,
            detected_info,
        )
    }

    pub fn pin_car_track_base_setup(
        &self,
        car_model: &str,
        track_name: &str,
        track_config: &str,
        chassis_hash: Option<&str>,
    ) -> Result<(), DomainError> {
        self.session_store
            .set_pinned_base_setup(car_model, track_name, track_config, chassis_hash)
    }

    pub fn assign_session_setup(
        &self,
        session_id: i64,
        car_model: &str,
        track_name: &str,
        setup_hash: Option<&str>,
        custom_name: Option<&str>,
    ) -> Result<(), DomainError> {
        let resolved = self.resolve_setup_by_hash_or_label(
            car_model,
            track_name,
            setup_hash,
            custom_name,
        )?;
        self.session_store
            .assign_session_setup_override(session_id, &resolved)?;
        if self.session_store.active_session_id() == Some(session_id) {
            if let Ok(mut guard) = self.shared.write() {
                guard.active_setup = Some(resolved);
            }
        }
        Ok(())
    }

    pub fn compare_setups_diff(
        &self,
        car_model: &str,
        track_name: &str,
        left_chassis_hash: &str,
        right_chassis_hash: &str,
    ) -> Result<SetupDiffReport, DomainError> {
        let (left_name, left_params) =
            self.lookup_setup_params(car_model, track_name, left_chassis_hash)?;
        let (right_name, right_params) =
            self.lookup_setup_params(car_model, track_name, right_chassis_hash)?;
        let ac_dir = self.get_settings().ac_install_dir;
        Ok(compare_setup_parameters(
            &ac_dir,
            car_model,
            &left_name,
            &left_params,
            &right_name,
            &right_params,
        ))
    }

    fn lookup_setup_params(
        &self,
        car_model: &str,
        track_name: &str,
        chassis_hash: &str,
    ) -> Result<(String, BTreeMap<String, String>), DomainError> {
        if let Some(found) = self.session_store.get_setup_snapshot_params(chassis_hash) {
            return Ok(found);
        }
        if let Some(ac_docs) = resolve_ac_documents_dir() {
            let catalog = discover_ac_setup_catalog_in_docs(&ac_docs, car_model, track_name);
            if let Some((info, parsed)) = catalog
                .into_iter()
                .find(|(i, _)| i.chassis_hash == chassis_hash || i.sha256_hash == chassis_hash)
            {
                return Ok((info.name, parsed.parameters));
            }
        }
        Err(DomainError::Storage(
            "No se encontraron los parámetros .ini detallados para uno de los setups seleccionados."
                .into(),
        ))
    }

    fn resolve_setup_by_hash_or_label(
        &self,
        car_model: &str,
        track_name: &str,
        setup_hash: Option<&str>,
        custom_name: Option<&str>,
    ) -> Result<ResolvedActiveSetup, DomainError> {
        if let Some(hash) = setup_hash.map(str::trim).filter(|s| !s.is_empty()) {
            if let Some(ac_docs) = resolve_ac_documents_dir() {
                let catalog = discover_ac_setup_catalog_in_docs(&ac_docs, car_model, track_name);
                if let Some((info, parsed)) = catalog
                    .into_iter()
                    .find(|(i, _)| i.chassis_hash == hash || i.sha256_hash == hash)
                {
                    let label = custom_name
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                        .unwrap_or(&info.name)
                        .to_string();
                    return Ok(ResolvedActiveSetup {
                        setup_name: label,
                        source: SetupSourceKind::ManualOverride,
                        chassis_hash: parsed.chassis_hash,
                        trim_hash: parsed.trim_hash,
                        matched_file_path: Some(info.path),
                        parameters: parsed.parameters,
                    });
                }
            }
            if let Some((stored_name, params)) = self.session_store.get_setup_snapshot_params(hash)
            {
                let label = custom_name
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .unwrap_or(&stored_name)
                    .to_string();
                return Ok(ResolvedActiveSetup {
                    setup_name: label,
                    source: SetupSourceKind::ManualOverride,
                    chassis_hash: hash.to_string(),
                    trim_hash: hash.to_string(),
                    matched_file_path: None,
                    parameters: params,
                });
            }
        }

        let label = custom_name
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .ok_or_else(|| DomainError::Configuration("Selecciona un setup o escribe una etiqueta.".into()))?;
        let synthetic_hash = format!(
            "manual_{}",
            &crate::analysis::reference_io::sha256_hex(label.to_lowercase().as_bytes())[..20]
        );
        Ok(ResolvedActiveSetup {
            setup_name: label.to_string(),
            source: SetupSourceKind::ManualOverride,
            chassis_hash: synthetic_hash.clone(),
            trim_hash: synthetic_hash,
            matched_file_path: None,
            parameters: BTreeMap::new(),
        })
    }

    pub fn list_session_laps(&self, session_id: i64) -> Vec<StoredLapRecord> {
        let driver = self.get_settings().driver_name;
        self.session_store.list_session_laps(session_id, &driver)
    }

    pub fn list_reference_laps(&self) -> Vec<ReferenceLapRecord> {
        self.session_store.list_reference_laps()
    }

    pub fn list_ac_setups(&self, car_model: &str, track_name: &str) -> Vec<AcSetupFileInfo> {
        list_ac_setup_files(car_model, track_name)
    }

    pub fn export_lap_fdalap(
        &self,
        lap_id: i64,
        setup_name: &str,
        setup_hash: Option<String>,
    ) -> Result<String, DomainError> {
        let driver = self.get_settings().driver_name;
        let (record, trace) = self.session_store.get_lap_with_trace(lap_id, &driver)?;
        let live_env = self
            .shared
            .read()
            .ok()
            .and_then(|g| {
                g.telemetry
                    .as_ref()
                    .map(|t| (t.environment.road_temp_c, t.environment.surface_grip))
            })
            .unwrap_or((None, None));
        let road_temp_c = record.road_temp_c.or(live_env.0);
        let surface_grip = live_env.1;

        let effective_hash = setup_hash
            .filter(|s| !s.trim().is_empty())
            .or_else(|| record.setup_chassis_hash.clone());
        let effective_trim = record.setup_trim_hash.clone();
        let setup_parameters = effective_hash
            .as_deref()
            .and_then(|h| {
                self.lookup_setup_params(&record.car_model, &record.track_name, h)
                    .ok()
                    .map(|(_, p)| p)
            })
            .unwrap_or_default();

        let clean_setup_name = if !setup_name.trim().is_empty() {
            setup_name.trim().to_string()
        } else {
            record
                .setup_name
                .unwrap_or_else(|| "Setup sin etiqueta".to_string())
        };

        let file = FdaLapFile {
            format_version: FDALAP_FORMAT_VERSION,
            driver_name: driver,
            car_model: record.car_model,
            track_name: record.track_name,
            track_config: record.track_config,
            lap_time_ms: record.lap_time_ms,
            tyre_compound: record.tyre_compound,
            road_temp_c,
            surface_grip,
            setup_name: clean_setup_name,
            setup_hash: effective_hash,
            setup_trim_hash: effective_trim,
            setup_parameters,
            track_length_m: record.track_length_m,
            exported_at_ms: now_ms(),
            trace,
        };
        serialize_fdalap(&file)
    }

    pub fn import_reference_fdalap(
        &self,
        json_text: &str,
    ) -> Result<ReferenceLapRecord, DomainError> {
        let parsed = parse_fdalap(json_text)?;
        let record = ReferenceLapRecord {
            id: Uuid::new_v4().to_string()[..12].to_string(),
            driver_name: parsed.driver_name,
            car_model: parsed.car_model,
            track_name: parsed.track_name,
            track_config: parsed.track_config,
            lap_time_ms: parsed.lap_time_ms,
            tyre_compound: parsed.tyre_compound,
            road_temp_c: parsed.road_temp_c,
            surface_grip: parsed.surface_grip,
            setup_name: parsed.setup_name,
            setup_hash: parsed.setup_hash,
            setup_trim_hash: parsed.setup_trim_hash,
            track_length_m: parsed.track_length_m,
            imported_at_ms: now_ms(),
        };
        self.session_store.save_reference_lap_with_params(
            &record,
            &parsed.trace,
            &parsed.setup_parameters,
        )?;
        Ok(record)
    }

    pub fn delete_reference_lap(&self, id: &str) -> Result<(), DomainError> {
        self.session_store.delete_reference_lap(id)
    }

    pub fn set_active_reference_lap(&self, reference_id: Option<&str>) -> Result<(), DomainError> {
        let (next_id, next_ref) = match reference_id {
            Some(id) if !id.trim().is_empty() => {
                let trimmed = id.trim().to_string();
                let (rec, trace) = self.session_store.get_reference_lap_with_trace(&trimmed)?;
                let corners = detect_corners(&trace);
                (
                    Some(trimmed),
                    Some(ActiveReferenceTrace {
                        label: format!("{} ({})", rec.driver_name, rec.setup_name),
                        car_model: rec.car_model,
                        track_name: rec.track_name,
                        track_config: rec.track_config,
                        samples: trace,
                        corners,
                    }),
                )
            }
            _ => (None, None),
        };
        if let Ok(mut guard) = self.shared.write() {
            guard.explicit_reference_id = next_id;
            guard.active_reference = next_ref;
        }
        self.emit_snapshot();
        Ok(())
    }

    pub fn compare_laps(
        &self,
        target_lap_id: i64,
        ref_kind: &str,
        ref_lap_id: Option<i64>,
        ref_external_id: Option<&str>,
        target_setup_hash: Option<&str>,
    ) -> Result<LapComparisonResult, DomainError> {
        let driver = self.get_settings().driver_name;
        let (target_rec, target_trace) = self
            .session_store
            .get_lap_with_trace(target_lap_id, &driver)?;

        let effective_target_hash = target_setup_hash
            .filter(|s| !s.trim().is_empty())
            .or(target_rec.setup_chassis_hash.as_deref());

        let hist_candidates = self.session_store.list_valid_laps_with_traces_for_car_track(
            &target_rec.car_model,
            &target_rec.track_name,
            &target_rec.track_config,
            &driver,
            40,
        );
        let session_candidates = self.session_store.list_valid_laps_with_traces_for_session(
            target_rec.session_id,
            &driver,
            30,
        );
        let (theo_scope_label, theo_synthesized) = if hist_candidates.len() >= 2 {
            let count = hist_candidates.len();
            (
                format!("{count} vueltas limpias · Histórico coche/circuito"),
                synthesize_theoretical_best(&hist_candidates),
            )
        } else {
            let count = session_candidates.len();
            let label = if count >= 2 {
                format!("{count} vueltas limpias · Sesión actual")
            } else {
                "1 vuelta limpia registrada".to_string()
            };
            (label, synthesize_theoretical_best(&session_candidates))
        };

        let (ref_label, ref_lap_ms, ref_track_len, ref_trace, compatibility) = match ref_kind {
            "theoretical" => {
                let theo = theo_synthesized.as_ref().ok_or_else(|| {
                    DomainError::Storage(
                        "Se necesita al menos 1 vuelta limpia con trazada para calcular el Mejor Teórico.".into(),
                    )
                })?;
                let compat = CompatibilityReport {
                    status: SetupCompatibility::ExactSetupMatch,
                    headline: format!("Mejor Teórico por segmentos ({theo_scope_label})"),
                    notices: Vec::new(),
                };
                (
                    "Mejor Teórico (Óptimo)".to_string(),
                    theo.theoretical_lap_ms,
                    theo.track_length_m,
                    theo.composite_trace.clone(),
                    compat,
                )
            }
            "external" => {
                let ext_id = ref_external_id.ok_or_else(|| {
                    DomainError::Storage("Selecciona una vuelta de referencia .fdalap.".into())
                })?;
                let (rec, trace) = self.session_store.get_reference_lap_with_trace(ext_id)?;
                let compat = check_compatibility(
                    &TargetLapCompatibility {
                        car_model: &target_rec.car_model,
                        track_name: &target_rec.track_name,
                        track_config: &target_rec.track_config,
                        compound: &target_rec.tyre_compound,
                        setup_hash: effective_target_hash,
                        setup_trim_hash: target_rec.setup_trim_hash.as_deref(),
                        road_temp_c: target_rec.road_temp_c,
                    },
                    &ReferenceLapCompatibility {
                        car_model: &rec.car_model,
                        track_name: &rec.track_name,
                        track_config: &rec.track_config,
                        compound: &rec.tyre_compound,
                        setup_name: &rec.setup_name,
                        setup_hash: rec.setup_hash.as_deref(),
                        setup_trim_hash: rec.setup_trim_hash.as_deref(),
                        road_temp_c: rec.road_temp_c,
                    },
                );
                (
                    format!("Ref: {} ({})", rec.driver_name, rec.setup_name),
                    rec.lap_time_ms,
                    rec.track_length_m,
                    trace,
                    compat,
                )
            }
            "lap" => {
                let id = ref_lap_id.ok_or_else(|| {
                    DomainError::Storage("Selecciona una vuelta para comparar.".into())
                })?;
                let (rec, trace) = self.session_store.get_lap_with_trace(id, &driver)?;
                let ref_setup_label = rec
                    .setup_name
                    .clone()
                    .unwrap_or_else(|| format!("Vuelta {}", rec.lap_number));
                let compat = check_compatibility(
                    &TargetLapCompatibility {
                        car_model: &target_rec.car_model,
                        track_name: &target_rec.track_name,
                        track_config: &target_rec.track_config,
                        compound: &target_rec.tyre_compound,
                        setup_hash: effective_target_hash,
                        setup_trim_hash: target_rec.setup_trim_hash.as_deref(),
                        road_temp_c: target_rec.road_temp_c,
                    },
                    &ReferenceLapCompatibility {
                        car_model: &rec.car_model,
                        track_name: &rec.track_name,
                        track_config: &rec.track_config,
                        compound: &rec.tyre_compound,
                        setup_name: &ref_setup_label,
                        setup_hash: rec.setup_chassis_hash.as_deref(),
                        setup_trim_hash: rec.setup_trim_hash.as_deref(),
                        road_temp_c: rec.road_temp_c,
                    },
                );
                (
                    format!("Vuelta {} ({})", rec.lap_number, ref_setup_label),
                    rec.lap_time_ms,
                    rec.track_length_m,
                    trace,
                    compat,
                )
            }
            _ => {
                let best = self
                    .session_store
                    .get_best_lap_for_car_track(
                        &target_rec.car_model,
                        &target_rec.track_name,
                        &target_rec.track_config,
                        &driver,
                    )
                    .ok_or_else(|| {
                        DomainError::Storage(
                            "No hay una vuelta rápida con trazada guardada para este coche y circuito.".into(),
                        )
                    })?;
                let best_setup_label = best
                    .0
                    .setup_name
                    .clone()
                    .unwrap_or_else(|| format!("Vta {}", best.0.lap_number));
                let compat = check_compatibility(
                    &TargetLapCompatibility {
                        car_model: &target_rec.car_model,
                        track_name: &target_rec.track_name,
                        track_config: &target_rec.track_config,
                        compound: &target_rec.tyre_compound,
                        setup_hash: effective_target_hash,
                        setup_trim_hash: target_rec.setup_trim_hash.as_deref(),
                        road_temp_c: target_rec.road_temp_c,
                    },
                    &ReferenceLapCompatibility {
                        car_model: &best.0.car_model,
                        track_name: &best.0.track_name,
                        track_config: &best.0.track_config,
                        compound: &best.0.tyre_compound,
                        setup_name: &best_setup_label,
                        setup_hash: best.0.setup_chassis_hash.as_deref(),
                        setup_trim_hash: best.0.setup_trim_hash.as_deref(),
                        road_temp_c: best.0.road_temp_c,
                    },
                );
                (
                    format!("Récord personal (Vta {})", best.0.lap_number),
                    best.0.lap_time_ms,
                    best.0.track_length_m,
                    best.1,
                    compat,
                )
            }
        };

        let mut comparison = compare_traces(
            &CompareLapMeta {
                label: format!("Vuelta {}", target_rec.lap_number),
                lap_time_ms: target_rec.lap_time_ms,
                track_length_m: target_rec.track_length_m,
            },
            &target_trace,
            &CompareLapMeta {
                label: ref_label,
                lap_time_ms: ref_lap_ms,
                track_length_m: ref_track_len,
            },
            &ref_trace,
            compatibility,
        )?;

        if let Some(theo) = theo_synthesized.as_ref() {
            if comparison.segments.len() == theo.segment_winner_laps.len() {
                for (seg, winner_lap) in comparison
                    .segments
                    .iter_mut()
                    .zip(theo.segment_winner_laps.iter())
                {
                    seg.best_lap_number = *winner_lap;
                }
            }
        }
        comparison.theoretical_best = build_theoretical_summary(
            theo_synthesized.as_ref(),
            target_rec.lap_time_ms,
            &theo_scope_label,
        );

        let ac_dir = self.get_settings().ac_install_dir;
        let disk_or_cached_ribbon =
            load_disk_track_ribbon(&ac_dir, &target_rec.track_name, &target_rec.track_config)
                .inspect(|ribbon| {
                    self.session_store.save_cached_track_ribbon(
                        &target_rec.track_name,
                        &target_rec.track_config,
                        "FAST_LANE_AI",
                        ribbon,
                    );
                })
                .or_else(|| {
                    self.session_store.get_cached_track_ribbon(
                        &target_rec.track_name,
                        &target_rec.track_config,
                    )
                });
        let extra_track_traces = self.session_store.list_traces_for_track(
            &target_rec.track_name,
            &target_rec.track_config,
            24,
        );
        comparison.track_ribbon = calibrate_and_project_track_ribbon(
            disk_or_cached_ribbon.as_deref(),
            &mut comparison.bins,
            &extra_track_traces,
            comparison.track_length_m,
        );
        Ok(comparison)
    }
}
