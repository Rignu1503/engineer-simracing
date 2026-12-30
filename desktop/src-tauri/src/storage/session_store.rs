//! Lightweight bundled SQLite store persisting live sessions, laps, 5m traces, setups, references, and radio logs.

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;
use std::sync::Mutex;

use rusqlite::{params, Connection, OptionalExtension};

use crate::core::errors::DomainError;
use crate::core::models::{
    now_ms, LapSummary, MessageCategory, PitStopPlan, RadioMessage, ReferenceLapRecord,
    ResolvedActiveSetup, SessionRecord, StoredLapRecord, TraceSample, TrackRibbonPoint,
};
use crate::storage::schema::initialize_and_migrate;

#[derive(Debug, Clone, Default)]
pub struct SessionStartContext<'a> {
    pub simulator_name: &'a str,
    pub car_model: &'a str,
    pub track_name: &'a str,
    pub track_config: &'a str,
    pub session_type: &'a str,
    pub driver_name: &'a str,
    pub air_temp_c: Option<f32>,
    pub road_temp_c: Option<f32>,
    pub surface_grip: Option<f32>,
    pub setup: Option<&'a ResolvedActiveSetup>,
}

#[derive(Debug, Clone, Default)]
pub struct LapRecordContext<'a> {
    pub air_temp_c: Option<f32>,
    pub road_temp_c: Option<f32>,
    pub surface_grip: Option<f32>,
    pub setup: Option<&'a ResolvedActiveSetup>,
}

pub(crate) fn map_stored_lap_with_trace_row(
    r: &rusqlite::Row<'_>,
    fallback_driver: &str,
) -> rusqlite::Result<(StoredLapRecord, String)> {
    let db_driver: String = r.get(12)?;
    let trace_json: String = r.get(18)?;
    Ok((
        StoredLapRecord {
            id: r.get(0)?,
            session_id: r.get(1)?,
            lap_number: r.get(2)?,
            lap_time_ms: r.get(3)?,
            tyre_compound: r.get(4)?,
            is_valid_for_pace: r.get::<_, i32>(5)? != 0,
            fuel_used_liters: r.get(6)?,
            track_length_m: r.get(7)?,
            has_trace: true,
            recorded_at_ms: r.get(8)?,
            car_model: r.get(9)?,
            track_name: r.get(10)?,
            track_config: r.get(11)?,
            driver_name: if db_driver.trim().is_empty() {
                fallback_driver.to_string()
            } else {
                db_driver
            },
            session_type: r.get(13)?,
            road_temp_c: r.get(14)?,
            setup_name: r.get(15)?,
            setup_chassis_hash: r.get(16)?,
            setup_trim_hash: r.get(17)?,
        },
        trace_json,
    ))
}

pub(crate) const STORED_LAP_WITH_TRACE_SELECT: &str = "
    SELECT l.id, COALESCE(l.session_id, 0), l.lap_number, l.lap_time_ms,
           l.tyre_compound, l.is_valid_for_pace, l.fuel_used_liters,
           t.track_length_m, l.recorded_at_ms,
           COALESCE(s.car_model, ''), COALESCE(s.track_name, ''), COALESCE(s.track_config, ''),
           COALESCE(s.driver_name, ''), COALESCE(s.session_type, ''),
           COALESCE(l.road_temp_c, s.road_temp_c),
           COALESCE(l.setup_name, s.setup_name),
           COALESCE(l.setup_chassis_hash, s.setup_chassis_hash),
           COALESCE(l.setup_trim_hash, s.setup_trim_hash),
           t.trace_json
    FROM laps l
    INNER JOIN lap_traces t ON t.lap_id = l.id
    LEFT JOIN sessions s ON s.id = l.session_id
";

pub(crate) struct InnerStore {
    pub conn: Connection,
    pub active_session_id: Option<i64>,
}

pub struct SessionStore {
    pub(crate) inner: Mutex<InnerStore>,
}

impl SessionStore {
    pub fn open(db_path: impl AsRef<Path>) -> Result<Self, DomainError> {
        let path = db_path.as_ref();
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)
                .map_err(|e| DomainError::Storage(format!("No se pudo crear {parent:?}: {e}")))?;
        }
        let conn = Connection::open(path)
            .map_err(|e| DomainError::Storage(format!("Error abriendo SQLite: {e}")))?;
        initialize_and_migrate(&conn)?;

        Ok(Self {
            inner: Mutex::new(InnerStore {
                conn,
                active_session_id: None,
            }),
        })
    }

    pub fn active_session_id(&self) -> Option<i64> {
        self.inner.lock().ok().and_then(|g| g.active_session_id)
    }

    pub fn start_session(
        &self,
        simulator_name: &str,
        car_model: &str,
        track_name: &str,
        track_config: &str,
        session_type: &str,
    ) -> Option<i64> {
        self.start_session_with_context(&SessionStartContext {
            simulator_name,
            car_model,
            track_name,
            track_config,
            session_type,
            ..Default::default()
        })
    }

    pub fn start_session_with_context(&self, ctx: &SessionStartContext<'_>) -> Option<i64> {
        let mut guard = self.inner.lock().ok()?;
        let now = now_ms();
        if let Some(prev_id) = guard.active_session_id {
            let _ = guard.conn.execute(
                "UPDATE sessions SET ended_at_ms = ?1 WHERE id = ?2 AND ended_at_ms IS NULL",
                params![now, prev_id],
            );
        }

        if let Some(setup) = ctx.setup {
            save_setup_snapshot_locked(&guard.conn, ctx.car_model, setup, now);
        }

        let res = guard.conn.execute(
            "INSERT INTO sessions (
                started_at_ms, ended_at_ms, simulator_name, source_mode, car_model,
                track_name, track_config, session_type, driver_name,
                air_temp_c, road_temp_c, surface_grip,
                setup_name, setup_chassis_hash, setup_trim_hash, setup_source
             ) VALUES (?1, ?1, ?2, 'LIVE', ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14)",
            params![
                now,
                ctx.simulator_name,
                ctx.car_model,
                ctx.track_name,
                ctx.track_config,
                ctx.session_type,
                ctx.driver_name,
                ctx.air_temp_c,
                ctx.road_temp_c,
                ctx.surface_grip,
                ctx.setup.map(|s| s.setup_name.as_str()),
                ctx.setup.map(|s| s.chassis_hash.as_str()),
                ctx.setup.map(|s| s.trim_hash.as_str()),
                ctx.setup.map(|s| s.source.as_str()),
            ],
        );
        if res.is_ok() {
            let id = guard.conn.last_insert_rowid();
            guard.active_session_id = Some(id);
            Some(id)
        } else {
            None
        }
    }

    pub fn close_active_session(&self) {
        let Ok(mut guard) = self.inner.lock() else {
            return;
        };
        if let Some(active_id) = guard.active_session_id.take() {
            let _ = guard.conn.execute(
                "UPDATE sessions SET ended_at_ms = ?1 WHERE id = ?2",
                params![now_ms(), active_id],
            );
        }
    }

    pub fn record_lap(&self, summary: &LapSummary) -> Option<i64> {
        self.record_lap_with_context(summary, &LapRecordContext::default())
    }

    pub fn record_lap_with_context(
        &self,
        summary: &LapSummary,
        ctx: &LapRecordContext<'_>,
    ) -> Option<i64> {
        let guard = self.inner.lock().ok()?;
        let now = now_ms();
        if let Some(active_id) = guard.active_session_id {
            if let Some(setup) = ctx.setup {
                let car_opt: Option<String> = guard
                    .conn
                    .query_row(
                        "SELECT car_model FROM sessions WHERE id = ?1",
                        [active_id],
                        |r| r.get(0),
                    )
                    .optional()
                    .ok()
                    .flatten();
                if let Some(ref car) = car_opt {
                    save_setup_snapshot_locked(&guard.conn, car, setup, now);
                }
            }
            let _ = guard.conn.execute(
                "UPDATE sessions
                 SET ended_at_ms = ?1,
                     road_temp_c = COALESCE(?2, road_temp_c),
                     air_temp_c = COALESCE(?3, air_temp_c),
                     surface_grip = COALESCE(?4, surface_grip),
                     setup_name = COALESCE(?5, setup_name),
                     setup_chassis_hash = COALESCE(?6, setup_chassis_hash),
                     setup_trim_hash = COALESCE(?7, setup_trim_hash),
                     setup_source = COALESCE(?8, setup_source)
                 WHERE id = ?9",
                params![
                    now,
                    ctx.road_temp_c,
                    ctx.air_temp_c,
                    ctx.surface_grip,
                    ctx.setup.map(|s| s.setup_name.as_str()),
                    ctx.setup.map(|s| s.chassis_hash.as_str()),
                    ctx.setup.map(|s| s.trim_hash.as_str()),
                    ctx.setup.map(|s| s.source.as_str()),
                    active_id,
                ],
            );
        }

        let res = guard.conn.execute(
            "INSERT INTO laps (
                session_id, lap_number, lap_time_ms, fuel_start_liters, fuel_end_liters,
                fuel_used_liters, is_valid_for_fuel, is_valid_for_pace, is_in_lap,
                is_out_lap, tyre_compound, avg_wear_pct, recorded_at_ms,
                road_temp_c, air_temp_c, surface_grip,
                setup_name, setup_chassis_hash, setup_trim_hash,
                min_wear_pct, limiting_wheel, wear_delta_pct, stint_lap_index, had_yellow_flag
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17, ?18, ?19, ?20, ?21, ?22, ?23, ?24)",
            params![
                guard.active_session_id,
                summary.lap_number,
                summary.lap_time_ms,
                summary.fuel_start_liters,
                summary.fuel_end_liters,
                summary.fuel_used_liters,
                i32::from(summary.is_valid_for_fuel),
                i32::from(summary.is_valid_for_pace),
                i32::from(summary.is_in_lap),
                i32::from(summary.is_out_lap),
                summary.tyre_compound,
                summary.avg_wear_pct,
                summary.recorded_at_ms,
                ctx.road_temp_c,
                ctx.air_temp_c,
                ctx.surface_grip,
                ctx.setup.map(|s| s.setup_name.as_str()),
                ctx.setup.map(|s| s.chassis_hash.as_str()),
                ctx.setup.map(|s| s.trim_hash.as_str()),
                summary.min_wear_pct,
                summary.limiting_wheel.as_deref(),
                summary.wear_delta_pct,
                summary.stint_lap_index.max(1),
                i32::from(summary.had_yellow_flag),
            ],
        );
        if res.is_ok() {
            Some(guard.conn.last_insert_rowid())
        } else {
            None
        }
    }

    pub fn record_lap_trace(
        &self,
        lap_id: i64,
        session_id: i64,
        track_length_m: f32,
        samples: &[TraceSample],
    ) {
        if samples.is_empty() {
            return;
        }
        let Ok(trace_json) = serde_json::to_string(samples) else {
            return;
        };
        let Ok(guard) = self.inner.lock() else {
            return;
        };
        let _ = guard.conn.execute(
            "INSERT OR REPLACE INTO lap_traces (lap_id, session_id, track_length_m, sample_count, trace_json)
             VALUES (?1, ?2, ?3, ?4, ?5)",
            params![
                lap_id,
                session_id,
                track_length_m,
                samples.len() as i64,
                trace_json
            ],
        );
    }

    pub fn list_sessions(&self, limit: usize) -> Vec<SessionRecord> {
        let Ok(guard) = self.inner.lock() else {
            return Vec::new();
        };
        query_sessions_locked(&guard.conn, None, None, None, "ALL", limit)
    }

    pub fn list_session_laps(&self, session_id: i64, driver_name: &str) -> Vec<StoredLapRecord> {
        let Ok(guard) = self.inner.lock() else {
            return Vec::new();
        };
        let Ok(mut stmt) = guard.conn.prepare(
            "SELECT l.id, COALESCE(l.session_id, 0), l.lap_number, l.lap_time_ms,
                    l.tyre_compound, l.is_valid_for_pace, l.fuel_used_liters,
                    COALESCE(t.track_length_m, 0.0),
                    CASE WHEN t.lap_id IS NOT NULL THEN 1 ELSE 0 END,
                    l.recorded_at_ms,
                    COALESCE(s.car_model, ''),
                    COALESCE(s.track_name, ''),
                    COALESCE(s.track_config, ''),
                    COALESCE(s.driver_name, ''),
                    COALESCE(s.session_type, ''),
                    COALESCE(l.road_temp_c, s.road_temp_c),
                    COALESCE(l.setup_name, s.setup_name),
                    COALESCE(l.setup_chassis_hash, s.setup_chassis_hash),
                    COALESCE(l.setup_trim_hash, s.setup_trim_hash)
             FROM laps l
             LEFT JOIN lap_traces t ON t.lap_id = l.id
             LEFT JOIN sessions s ON s.id = l.session_id
             WHERE l.session_id = ?1
             ORDER BY l.lap_number ASC, l.id ASC",
        ) else {
            return Vec::new();
        };
        let rows = stmt.query_map([session_id], |row| {
            let db_driver: String = row.get(13)?;
            Ok(StoredLapRecord {
                id: row.get(0)?,
                session_id: row.get(1)?,
                lap_number: row.get(2)?,
                lap_time_ms: row.get(3)?,
                tyre_compound: row.get(4)?,
                is_valid_for_pace: row.get::<_, i32>(5)? != 0,
                fuel_used_liters: row.get(6)?,
                track_length_m: row.get(7)?,
                has_trace: row.get::<_, i32>(8)? != 0,
                recorded_at_ms: row.get(9)?,
                car_model: row.get(10)?,
                track_name: row.get(11)?,
                track_config: row.get(12)?,
                driver_name: if db_driver.trim().is_empty() {
                    driver_name.to_string()
                } else {
                    db_driver
                },
                session_type: row.get(14)?,
                road_temp_c: row.get(15)?,
                setup_name: row.get(16)?,
                setup_chassis_hash: row.get(17)?,
                setup_trim_hash: row.get(18)?,
            })
        });
        rows.map(|iter| iter.filter_map(Result::ok).collect())
            .unwrap_or_default()
    }

    pub fn get_lap_with_trace(
        &self,
        lap_id: i64,
        driver_name: &str,
    ) -> Result<(StoredLapRecord, Vec<TraceSample>), DomainError> {
        let guard = self
            .inner
            .lock()
            .map_err(|_| DomainError::Storage("Base de datos ocupada.".into()))?;
        let sql = format!("{STORED_LAP_WITH_TRACE_SELECT} WHERE l.id = ?1");
        let row = guard
            .conn
            .query_row(&sql, [lap_id], |r| {
                map_stored_lap_with_trace_row(r, driver_name)
            })
            .optional()
            .map_err(|e| DomainError::Storage(format!("Error consultando vuelta: {e}")))?;

        let Some((record, trace_json)) = row else {
            return Err(DomainError::Storage(
                "La vuelta seleccionada no tiene trazada grabada.".into(),
            ));
        };
        let trace: Vec<TraceSample> = serde_json::from_str(&trace_json)
            .map_err(|e| DomainError::Storage(format!("Trazada corrupta en SQLite: {e}")))?;
        Ok((record, trace))
    }

    pub fn list_valid_laps_with_traces_for_session(
        &self,
        session_id: i64,
        driver_name: &str,
        limit: usize,
    ) -> Vec<(StoredLapRecord, Vec<TraceSample>)> {
        let Ok(guard) = self.inner.lock() else {
            return Vec::new();
        };
        let sql = format!(
            "{STORED_LAP_WITH_TRACE_SELECT}
             WHERE l.session_id = ?1 AND l.is_valid_for_pace = 1 AND l.lap_time_ms > 0
             ORDER BY l.lap_time_ms ASC LIMIT ?2"
        );
        let Ok(mut stmt) = guard.conn.prepare(&sql) else {
            return Vec::new();
        };
        let Ok(rows) = stmt.query_map(params![session_id, limit as i64], |r| {
            map_stored_lap_with_trace_row(r, driver_name)
        }) else {
            return Vec::new();
        };
        rows.filter_map(Result::ok)
            .filter_map(|(rec, json)| {
                serde_json::from_str::<Vec<TraceSample>>(&json)
                    .ok()
                    .map(|trace| (rec, trace))
            })
            .collect()
    }

    pub fn list_valid_laps_with_traces_for_car_track(
        &self,
        car_model: &str,
        track_name: &str,
        track_config: &str,
        driver_name: &str,
        limit: usize,
    ) -> Vec<(StoredLapRecord, Vec<TraceSample>)> {
        let Ok(guard) = self.inner.lock() else {
            return Vec::new();
        };
        let sql = format!(
            "{STORED_LAP_WITH_TRACE_SELECT}
             WHERE lower(s.car_model) = lower(?1)
               AND lower(s.track_name) = lower(?2)
               AND lower(COALESCE(s.track_config, '')) = lower(?3)
               AND l.is_valid_for_pace = 1
               AND l.lap_time_ms > 0
             ORDER BY l.lap_time_ms ASC
             LIMIT ?4"
        );
        let Ok(mut stmt) = guard.conn.prepare(&sql) else {
            return Vec::new();
        };
        let Ok(rows) = stmt.query_map(
            params![car_model, track_name, track_config, limit as i64],
            |r| map_stored_lap_with_trace_row(r, driver_name),
        ) else {
            return Vec::new();
        };
        rows.filter_map(Result::ok)
            .filter_map(|(rec, json)| {
                serde_json::from_str::<Vec<TraceSample>>(&json)
                    .ok()
                    .map(|trace| (rec, trace))
            })
            .collect()
    }

    pub fn get_best_lap_for_car_track(
        &self,
        car_model: &str,
        track_name: &str,
        track_config: &str,
        driver_name: &str,
    ) -> Option<(StoredLapRecord, Vec<TraceSample>)> {
        let guard = self.inner.lock().ok()?;
        let sql = format!(
            "{STORED_LAP_WITH_TRACE_SELECT}
             WHERE lower(s.car_model) = lower(?1)
               AND lower(s.track_name) = lower(?2)
               AND lower(COALESCE(s.track_config, '')) = lower(?3)
               AND l.is_valid_for_pace = 1
               AND l.lap_time_ms > 0
             ORDER BY l.lap_time_ms ASC
             LIMIT 1"
        );
        let row = guard
            .conn
            .query_row(&sql, params![car_model, track_name, track_config], |r| {
                map_stored_lap_with_trace_row(r, driver_name)
            })
            .optional()
            .ok()??;
        let trace: Vec<TraceSample> = serde_json::from_str(&row.1).ok()?;
        Some((row.0, trace))
    }

    pub fn get_latest_lap_with_trace(
        &self,
        car_model: &str,
        track_name: &str,
        track_config: &str,
        driver_name: &str,
        require_valid_pace: bool,
    ) -> Option<(StoredLapRecord, Vec<TraceSample>)> {
        let guard = self.inner.lock().ok()?;
        let sql = format!(
            "{STORED_LAP_WITH_TRACE_SELECT}
             WHERE lower(s.car_model) = lower(?1)
               AND lower(s.track_name) = lower(?2)
               AND lower(COALESCE(s.track_config, '')) = lower(?3)
               AND (?4 = 0 OR l.is_valid_for_pace = 1)
               AND l.lap_time_ms > 0
             ORDER BY l.id DESC
             LIMIT 1"
        );
        let row = guard
            .conn
            .query_row(
                &sql,
                params![
                    car_model,
                    track_name,
                    track_config,
                    i32::from(require_valid_pace)
                ],
                |r| map_stored_lap_with_trace_row(r, driver_name),
            )
            .optional()
            .ok()??;
        let trace: Vec<TraceSample> = serde_json::from_str(&row.1).ok()?;
        Some((row.0, trace))
    }

    pub fn save_reference_lap_with_params(
        &self,
        record: &ReferenceLapRecord,
        trace: &[TraceSample],
        setup_params: &BTreeMap<String, String>,
    ) -> Result<(), DomainError> {
        let trace_json = serde_json::to_string(trace)
            .map_err(|e| DomainError::Storage(format!("Error serializando trazada: {e}")))?;
        let params_json =
            serde_json::to_string(setup_params).unwrap_or_else(|_| "{}".to_string());
        let guard = self
            .inner
            .lock()
            .map_err(|_| DomainError::Storage("Base de datos ocupada.".into()))?;
        guard
            .conn
            .execute(
                "INSERT OR REPLACE INTO reference_laps (
                    id, driver_name, car_model, track_name, track_config, lap_time_ms,
                    tyre_compound, road_temp_c, surface_grip, setup_name, setup_hash,
                    setup_trim_hash, setup_params_json, track_length_m, imported_at_ms, trace_json
                 ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16)",
                params![
                    record.id,
                    record.driver_name,
                    record.car_model,
                    record.track_name,
                    record.track_config,
                    record.lap_time_ms,
                    record.tyre_compound,
                    record.road_temp_c,
                    record.surface_grip,
                    record.setup_name,
                    record.setup_hash,
                    record.setup_trim_hash,
                    params_json,
                    record.track_length_m,
                    record.imported_at_ms,
                    trace_json
                ],
            )
            .map_err(|e| DomainError::Storage(format!("Error guardando vuelta referencia: {e}")))?;
        Ok(())
    }

    pub fn save_reference_lap(
        &self,
        record: &ReferenceLapRecord,
        trace: &[TraceSample],
    ) -> Result<(), DomainError> {
        self.save_reference_lap_with_params(record, trace, &BTreeMap::new())
    }

    pub fn list_reference_laps(&self) -> Vec<ReferenceLapRecord> {
        let Ok(guard) = self.inner.lock() else {
            return Vec::new();
        };
        let Ok(mut stmt) = guard.conn.prepare(
            "SELECT id, driver_name, car_model, track_name, track_config, lap_time_ms,
                    tyre_compound, road_temp_c, surface_grip, setup_name, setup_hash,
                    setup_trim_hash, track_length_m, imported_at_ms
             FROM reference_laps
             ORDER BY lap_time_ms ASC",
        ) else {
            return Vec::new();
        };
        let rows = stmt.query_map([], |row| {
            Ok(ReferenceLapRecord {
                id: row.get(0)?,
                driver_name: row.get(1)?,
                car_model: row.get(2)?,
                track_name: row.get(3)?,
                track_config: row.get(4)?,
                lap_time_ms: row.get(5)?,
                tyre_compound: row.get(6)?,
                road_temp_c: row.get(7)?,
                surface_grip: row.get(8)?,
                setup_name: row.get(9)?,
                setup_hash: row.get(10)?,
                setup_trim_hash: row.get(11)?,
                track_length_m: row.get(12)?,
                imported_at_ms: row.get(13)?,
            })
        });
        rows.map(|iter| iter.filter_map(Result::ok).collect())
            .unwrap_or_default()
    }

    pub fn get_reference_lap_with_trace(
        &self,
        id: &str,
    ) -> Result<(ReferenceLapRecord, Vec<TraceSample>), DomainError> {
        let guard = self
            .inner
            .lock()
            .map_err(|_| DomainError::Storage("Base de datos ocupada.".into()))?;
        let row = guard
            .conn
            .query_row(
                "SELECT id, driver_name, car_model, track_name, track_config, lap_time_ms,
                        tyre_compound, road_temp_c, surface_grip, setup_name, setup_hash,
                        setup_trim_hash, track_length_m, imported_at_ms, trace_json
                 FROM reference_laps WHERE id = ?1",
                [id],
                |r| {
                    let trace_json: String = r.get(14)?;
                    Ok((
                        ReferenceLapRecord {
                            id: r.get(0)?,
                            driver_name: r.get(1)?,
                            car_model: r.get(2)?,
                            track_name: r.get(3)?,
                            track_config: r.get(4)?,
                            lap_time_ms: r.get(5)?,
                            tyre_compound: r.get(6)?,
                            road_temp_c: r.get(7)?,
                            surface_grip: r.get(8)?,
                            setup_name: r.get(9)?,
                            setup_hash: r.get(10)?,
                            setup_trim_hash: r.get(11)?,
                            track_length_m: r.get(12)?,
                            imported_at_ms: r.get(13)?,
                        },
                        trace_json,
                    ))
                },
            )
            .optional()
            .map_err(|e| DomainError::Storage(format!("Error leyendo referencia: {e}")))?;

        let Some((record, trace_json)) = row else {
            return Err(DomainError::Storage("Vuelta de referencia no encontrada.".into()));
        };
        let trace: Vec<TraceSample> = serde_json::from_str(&trace_json)
            .map_err(|e| DomainError::Storage(format!("Trazada de referencia inválida: {e}")))?;
        Ok((record, trace))
    }

    pub fn delete_reference_lap(&self, id: &str) -> Result<(), DomainError> {
        let guard = self
            .inner
            .lock()
            .map_err(|_| DomainError::Storage("Base de datos ocupada.".into()))?;
        guard
            .conn
            .execute("DELETE FROM reference_laps WHERE id = ?1", [id])
            .map_err(|e| DomainError::Storage(format!("Error eliminando referencia: {e}")))?;
        Ok(())
    }

    pub fn record_pit_stop(&self, plan: &PitStopPlan) {
        let Ok(guard) = self.inner.lock() else {
            return;
        };
        let warnings_json = serde_json::to_string(&plan.warnings).unwrap_or_else(|_| "[]".into());
        let _ = guard.conn.execute(
            "INSERT INTO pit_stops (
                session_id, plan_id, status, execution_mode, compound,
                fuel_to_add_liters, target_lap, warnings_json, updated_at_ms
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
            params![
                guard.active_session_id,
                plan.plan_id,
                plan.status.as_str(),
                plan.execution_mode.as_str(),
                plan.compound,
                plan.fuel_to_add_liters,
                plan.target_lap,
                warnings_json,
                plan.updated_at_ms
            ],
        );
    }

    pub fn record_radio_message(&self, msg: &RadioMessage) {
        let Ok(guard) = self.inner.lock() else {
            return;
        };
        let _ = guard.conn.execute(
            "INSERT OR REPLACE INTO radio_log (
                id, session_id, timestamp_ms, category, intent_type, text, origin
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![
                msg.id,
                guard.active_session_id,
                msg.timestamp_ms,
                msg.category.as_str(),
                msg.intent_type,
                msg.text,
                msg.origin
            ],
        );
    }

    pub fn list_recent_radio(&self, limit: usize) -> Vec<RadioMessage> {
        let Ok(guard) = self.inner.lock() else {
            return Vec::new();
        };
        let Ok(mut stmt) = guard.conn.prepare(
            "SELECT id, timestamp_ms, category, intent_type, text, origin
             FROM radio_log ORDER BY timestamp_ms DESC LIMIT ?1",
        ) else {
            return Vec::new();
        };
        let rows = stmt.query_map([limit as i64], |row| {
            let category_str: String = row.get(2)?;
            Ok(RadioMessage {
                id: row.get(0)?,
                timestamp_ms: row.get(1)?,
                category: MessageCategory::from_db(&category_str),
                intent_type: row.get(3)?,
                text: row.get(4)?,
                origin: row.get(5)?,
            })
        });
        let mut items: Vec<RadioMessage> = rows
            .map(|iter| iter.filter_map(Result::ok).collect())
            .unwrap_or_default();
        items.reverse();
        items
    }

    pub fn save_cached_track_ribbon(
        &self,
        track_name: &str,
        track_config: &str,
        source_kind: &str,
        ribbon: &[TrackRibbonPoint],
    ) {
        if track_name.trim().is_empty() || ribbon.len() < 8 {
            return;
        }
        let Ok(ribbon_json) = serde_json::to_string(ribbon) else {
            return;
        };
        let Ok(guard) = self.inner.lock() else {
            return;
        };
        let _ = guard.conn.execute(
            "INSERT OR REPLACE INTO track_ribbons (
                track_name, track_config, source_kind, ribbon_json, updated_at_ms
             ) VALUES (?1, ?2, ?3, ?4, ?5)",
            params![
                track_name.trim().to_ascii_lowercase(),
                track_config.trim().to_ascii_lowercase(),
                source_kind,
                ribbon_json,
                now_ms()
            ],
        );
    }

    pub fn get_cached_track_ribbon(
        &self,
        track_name: &str,
        track_config: &str,
    ) -> Option<Vec<TrackRibbonPoint>> {
        let guard = self.inner.lock().ok()?;
        let json_str: String = guard
            .conn
            .query_row(
                "SELECT ribbon_json FROM track_ribbons
                 WHERE track_name = ?1 AND track_config = ?2",
                params![
                    track_name.trim().to_ascii_lowercase(),
                    track_config.trim().to_ascii_lowercase()
                ],
                |r| r.get(0),
            )
            .optional()
            .ok()??;
        let parsed: Vec<TrackRibbonPoint> = serde_json::from_str(&json_str).ok()?;
        (parsed.len() >= 8).then_some(parsed)
    }

    pub fn list_traces_for_track(
        &self,
        track_name: &str,
        track_config: &str,
        limit: usize,
    ) -> Vec<Vec<TraceSample>> {
        let Ok(guard) = self.inner.lock() else {
            return Vec::new();
        };
        let Ok(mut stmt) = guard.conn.prepare(
            "SELECT lt.trace_json
             FROM laps l
             INNER JOIN sessions s ON s.id = l.session_id
             INNER JOIN lap_traces lt ON lt.lap_id = l.id
             WHERE lower(s.track_name) = lower(?1)
               AND lower(COALESCE(s.track_config, '')) = lower(?2)
               AND l.is_valid_for_pace = 1
               AND l.lap_time_ms > 0
             ORDER BY l.lap_time_ms ASC
             LIMIT ?3",
        ) else {
            return Vec::new();
        };
        let Ok(rows) = stmt.query_map(
            params![track_name.trim(), track_config.trim(), limit as i64],
            |r| r.get::<_, String>(0),
        ) else {
            return Vec::new();
        };

        rows.filter_map(Result::ok)
            .filter_map(|raw| serde_json::from_str::<Vec<TraceSample>>(&raw).ok())
            .filter(|samples| samples.len() >= 12)
            .collect()
    }
}

pub(crate) fn save_setup_snapshot_locked(
    conn: &Connection,
    car_model: &str,
    setup: &ResolvedActiveSetup,
    captured_at_ms: i64,
) {
    if setup.chassis_hash.is_empty() {
        return;
    }
    let Ok(params_json) = serde_json::to_string(&setup.parameters) else {
        return;
    };
    let _ = conn.execute(
        "INSERT OR REPLACE INTO setup_snapshots (
            chassis_hash, trim_hash, car_model, setup_name, source_kind, params_json, captured_at_ms
         ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
        params![
            setup.chassis_hash,
            setup.trim_hash,
            car_model,
            setup.setup_name,
            setup.source.as_str(),
            params_json,
            captured_at_ms
        ],
    );
}

pub(crate) fn query_sessions_locked(
    conn: &Connection,
    car_model: Option<&str>,
    track_name: Option<&str>,
    track_config: Option<&str>,
    session_kind_filter: &str,
    limit: usize,
) -> Vec<SessionRecord> {
    let kind_norm = session_kind_filter.trim().to_ascii_uppercase();
    let Ok(mut stmt) = conn.prepare(
        "SELECT s.id, s.started_at_ms, s.ended_at_ms, s.simulator_name, s.source_mode,
                s.car_model, s.track_name, COALESCE(s.track_config, ''),
                s.session_type,
                COUNT(l.id) AS lap_count,
                SUM(CASE WHEN l.is_valid_for_pace = 1 AND l.lap_time_ms > 0 THEN 1 ELSE 0 END) AS valid_lap_count,
                MIN(CASE WHEN l.is_valid_for_pace = 1 AND l.lap_time_ms > 0 THEN l.lap_time_ms ELSE NULL END) AS best_lap_ms,
                s.road_temp_c, s.setup_name, s.setup_chassis_hash, s.setup_source
         FROM sessions s
         LEFT JOIN laps l ON l.session_id = s.id
         WHERE (?1 IS NULL OR lower(s.car_model) = lower(?1))
           AND (?2 IS NULL OR lower(s.track_name) = lower(?2))
           AND (?3 IS NULL OR lower(COALESCE(s.track_config, '')) = lower(?3))
           AND (
                ?4 = 'ALL'
                OR (?4 = 'RACE' AND upper(s.session_type) = 'RACE')
                OR (?4 = 'PRACTICE' AND upper(s.session_type) != 'RACE')
           )
         GROUP BY s.id
         ORDER BY s.started_at_ms DESC
         LIMIT ?5",
    ) else {
        return Vec::new();
    };

    let rows = stmt.query_map(
        params![
            car_model,
            track_name,
            track_config,
            kind_norm,
            limit as i64
        ],
        |row| {
            Ok(SessionRecord {
                id: row.get(0)?,
                started_at_ms: row.get(1)?,
                ended_at_ms: row.get(2)?,
                simulator_name: row.get(3)?,
                source_mode: row.get(4)?,
                car_model: row.get(5)?,
                track_name: row.get(6)?,
                track_config: row.get(7)?,
                session_type: row.get(8)?,
                lap_count: row.get::<_, i64>(9)? as usize,
                valid_lap_count: row.get::<_, Option<i64>>(10)?.unwrap_or(0) as usize,
                best_lap_ms: row.get(11)?,
                road_temp_c: row.get(12)?,
                setup_name: row.get(13)?,
                setup_chassis_hash: row.get(14)?,
                setup_source: row.get(15)?,
            })
        },
    );
    rows.map(|iter| iter.filter_map(Result::ok).collect())
        .unwrap_or_default()
}
