//! Telemetry analysis service: sessions, `.fdalap` export/import, active references, and Theoretical Best comparison.

use uuid::Uuid;

use crate::analysis::comparator::{compare_traces, CompareLapMeta};
use crate::analysis::corner_detector::detect_corners;
use crate::analysis::reference_io::{
    check_compatibility, list_ac_setup_files, parse_fdalap, serialize_fdalap,
    ReferenceLapCompatibility, TargetLapCompatibility, FDALAP_FORMAT_VERSION,
};
use crate::analysis::theoretical_best::{
    build_theoretical_summary, synthesize_theoretical_best,
};
use crate::analysis::track_geometry::resolve_track_ribbon_and_backfill_elevation;
use crate::core::errors::DomainError;
use crate::core::models::{
    now_ms, AcSetupFileInfo, CompatibilityReport, FdaLapFile, LapComparisonResult,
    ReferenceLapRecord, SessionRecord, SetupCompatibility, StoredLapRecord,
};
use crate::core::runtime::EngineerRuntime;
use crate::core::shared_state::ActiveReferenceTrace;

impl EngineerRuntime {
    pub fn list_sessions(&self, limit: usize) -> Vec<SessionRecord> {
        self.session_store.list_sessions(limit.clamp(1, 100))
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
        let (road_temp_c, surface_grip) = self
            .shared
            .read()
            .ok()
            .and_then(|g| {
                g.telemetry
                    .as_ref()
                    .map(|t| (t.environment.road_temp_c, t.environment.surface_grip))
            })
            .unwrap_or((None, None));
        let clean_setup_name = if setup_name.trim().is_empty() {
            "Setup sin etiqueta".to_string()
        } else {
            setup_name.trim().to_string()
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
            setup_hash,
            track_length_m: record.track_length_m,
            exported_at_ms: now_ms(),
            trace,
        };
        serialize_fdalap(&file)
    }

    pub fn import_reference_fdalap(&self, json_text: &str) -> Result<ReferenceLapRecord, DomainError> {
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
            track_length_m: parsed.track_length_m,
            imported_at_ms: now_ms(),
        };
        self.session_store.save_reference_lap(&record, &parsed.trace)?;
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

        let session_source_mode = self
            .session_store
            .get_session_source_mode(target_rec.session_id);

        let session_candidates = self.session_store.list_valid_laps_with_traces_for_session(
            target_rec.session_id,
            &driver,
            30,
        );
        let (theo_scope_label, theo_synthesized) = if session_candidates.len() >= 2 {
            let count = session_candidates.len();
            (
                format!("{count} vueltas limpias · Sesión actual"),
                synthesize_theoretical_best(&session_candidates),
            )
        } else {
            let hist_candidates =
                self.session_store.list_valid_laps_with_traces_for_car_track(
                    &target_rec.car_model,
                    &target_rec.track_name,
                    &target_rec.track_config,
                    session_source_mode.as_deref(),
                    &driver,
                    30,
                );
            let count = hist_candidates.len();
            let label = if count >= 2 {
                format!("{count} vueltas limpias · Histórico coche/circuito")
            } else {
                "1 vuelta limpia registrada".to_string()
            };
            (label, synthesize_theoretical_best(&hist_candidates))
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
                        setup_hash: target_setup_hash,
                        road_temp_c: None,
                    },
                    &ReferenceLapCompatibility {
                        car_model: &rec.car_model,
                        track_name: &rec.track_name,
                        track_config: &rec.track_config,
                        compound: &rec.tyre_compound,
                        setup_name: &rec.setup_name,
                        setup_hash: rec.setup_hash.as_deref(),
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
                let compat = CompatibilityReport {
                    status: SetupCompatibility::SameCarTrackSetupUnverified,
                    headline: format!("Comparación interna · Vuelta {}", rec.lap_number),
                    notices: Vec::new(),
                };
                (
                    format!("Vuelta {} (local)", rec.lap_number),
                    rec.lap_time_ms,
                    rec.track_length_m,
                    trace,
                    compat,
                )
            }
            _ => {
                let best = self
                    .session_store
                    .get_best_lap_for_car_track_in_mode(
                        &target_rec.car_model,
                        &target_rec.track_name,
                        &target_rec.track_config,
                        session_source_mode.as_deref(),
                        &driver,
                    )
                    .or_else(|| {
                        self.session_store.get_best_lap_for_car_track(
                            &target_rec.car_model,
                            &target_rec.track_name,
                            &target_rec.track_config,
                            &driver,
                        )
                    })
                    .ok_or_else(|| {
                        DomainError::Storage(
                            "No hay una vuelta rápida con trazada guardada para este coche y circuito.".into(),
                        )
                    })?;
                let compat = CompatibilityReport {
                    status: SetupCompatibility::ExactSetupMatch,
                    headline: "Mejor vuelta histórica propia".to_string(),
                    notices: Vec::new(),
                };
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
        comparison.track_ribbon = resolve_track_ribbon_and_backfill_elevation(
            &ac_dir,
            &target_rec.track_name,
            &target_rec.track_config,
            &mut comparison.bins,
        );
        Ok(comparison)
    }
}
