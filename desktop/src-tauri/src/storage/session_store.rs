//! Lightweight bundled SQLite store persisting sessions, laps, 5m traces, references, pit stops, and radio logs.

use std::fs;
use std::path::Path;
use std::sync::Mutex;

use rusqlite::{params, Connection, OptionalExtension};

use crate::core::errors::DomainError;
use crate::core::models::{
    now_ms, LapSummary, MessageCategory, PitStopPlan, RadioMessage, ReferenceLapRecord,
    SessionRecord, StoredLapRecord, TraceSample,
};

const SCHEMA_SQL: &str = "
CREATE TABLE IF NOT EXISTS sessions (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    started_at_ms INTEGER NOT NULL,
    simulator_name TEXT NOT NULL,
    source_mode TEXT NOT NULL,
    car_model TEXT NOT NULL,
    track_name TEXT NOT NULL,
    track_config TEXT NOT NULL DEFAULT '',
    session_type TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS laps (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    session_id INTEGER,
    lap_number INTEGER NOT NULL,
    lap_time_ms INTEGER NOT NULL,
    fuel_start_liters REAL NOT NULL,
    fuel_end_liters REAL NOT NULL,
    fuel_used_liters REAL,
    is_valid_for_fuel INTEGER NOT NULL,
    is_valid_for_pace INTEGER NOT NULL,
    is_in_lap INTEGER NOT NULL,
    is_out_lap INTEGER NOT NULL,
    tyre_compound TEXT NOT NULL,
    avg_wear_pct REAL,
    recorded_at_ms INTEGER NOT NULL
);

CREATE TABLE IF NOT EXISTS lap_traces (
    lap_id INTEGER PRIMARY KEY,
    session_id INTEGER NOT NULL,
    track_length_m REAL NOT NULL,
    sample_count INTEGER NOT NULL,
    trace_json TEXT NOT NULL,
    FOREIGN KEY(lap_id) REFERENCES laps(id)
);

CREATE TABLE IF NOT EXISTS reference_laps (
    id TEXT PRIMARY KEY,
    driver_name TEXT NOT NULL,
    car_model TEXT NOT NULL,
    track_name TEXT NOT NULL,
    track_config TEXT NOT NULL,
    lap_time_ms INTEGER NOT NULL,
    tyre_compound TEXT NOT NULL,
    road_temp_c REAL,
    surface_grip REAL,
    setup_name TEXT NOT NULL,
    setup_hash TEXT,
    track_length_m REAL NOT NULL,
    imported_at_ms INTEGER NOT NULL,
    trace_json TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS pit_stops (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    session_id INTEGER,
    plan_id TEXT,
    status TEXT NOT NULL,
    execution_mode TEXT NOT NULL,
    compound TEXT,
    fuel_to_add_liters REAL NOT NULL,
    target_lap INTEGER,
    warnings_json TEXT NOT NULL,
    updated_at_ms INTEGER NOT NULL
);

CREATE TABLE IF NOT EXISTS radio_log (
    id TEXT PRIMARY KEY,
    session_id INTEGER,
    timestamp_ms INTEGER NOT NULL,
    category TEXT NOT NULL,
    intent_type TEXT,
    text TEXT NOT NULL,
    origin TEXT NOT NULL
);
";

const INDEXES_SQL: &str = "
CREATE INDEX IF NOT EXISTS idx_sessions_started_at
    ON sessions(started_at_ms DESC);
CREATE INDEX IF NOT EXISTS idx_sessions_car_track_mode
    ON sessions(lower(car_model), lower(track_name), lower(track_config), upper(source_mode));
CREATE INDEX IF NOT EXISTS idx_laps_session_pace_time
    ON laps(session_id, is_valid_for_pace, lap_time_ms);
CREATE INDEX IF NOT EXISTS idx_lap_traces_session
    ON lap_traces(session_id);
CREATE INDEX IF NOT EXISTS idx_reference_laps_time
    ON reference_laps(lap_time_ms ASC);
CREATE INDEX IF NOT EXISTS idx_pit_stops_session_updated
    ON pit_stops(session_id, updated_at_ms DESC);
CREATE INDEX IF NOT EXISTS idx_radio_log_timestamp
    ON radio_log(timestamp_ms DESC);
";

fn map_stored_lap_row(
    r: &rusqlite::Row<'_>,
    driver_name: &str,
) -> rusqlite::Result<(StoredLapRecord, String)> {
    let trace_json: String = r.get(12)?;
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
            driver_name: driver_name.to_string(),
            car_model: r.get(9)?,
            track_name: r.get(10)?,
            track_config: r.get(11)?,
        },
        trace_json,
    ))
}

struct InnerStore {
    conn: Connection,
    active_session_id: Option<i64>,
}

pub struct SessionStore {
    inner: Mutex<InnerStore>,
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
        conn.execute_batch(
            "PRAGMA journal_mode=WAL; PRAGMA synchronous=NORMAL; PRAGMA temp_store=MEMORY;",
        )
        .map_err(|e| DomainError::Storage(format!("Error configurando WAL: {e}")))?;
        conn.execute_batch(SCHEMA_SQL)
            .map_err(|e| DomainError::Storage(format!("Error creando esquema SQLite: {e}")))?;

        // Safe upgrade for existing FDA databases created before track_config was tracked.
        let _ = conn.execute(
            "ALTER TABLE sessions ADD COLUMN track_config TEXT NOT NULL DEFAULT ''",
            [],
        );

        conn.execute_batch(INDEXES_SQL)
            .map_err(|e| DomainError::Storage(format!("Error creando índices SQLite: {e}")))?;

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
        source_mode: &str,
        car_model: &str,
        track_name: &str,
        track_config: &str,
        session_type: &str,
    ) -> Option<i64> {
        let mut guard = self.inner.lock().ok()?;
        let res = guard.conn.execute(
            "INSERT INTO sessions (started_at_ms, simulator_name, source_mode, car_model, track_name, track_config, session_type)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![
                now_ms(),
                simulator_name,
                source_mode,
                car_model,
                track_name,
                track_config,
                session_type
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

    pub fn record_lap(&self, summary: &LapSummary) -> Option<i64> {
        let guard = self.inner.lock().ok()?;
        let res = guard.conn.execute(
            "INSERT INTO laps (
                session_id, lap_number, lap_time_ms, fuel_start_liters, fuel_end_liters,
                fuel_used_liters, is_valid_for_fuel, is_valid_for_pace, is_in_lap,
                is_out_lap, tyre_compound, avg_wear_pct, recorded_at_ms
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13)",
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
                summary.recorded_at_ms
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
        let Ok(mut stmt) = guard.conn.prepare(
            "SELECT s.id, s.started_at_ms, s.simulator_name, s.source_mode,
                    s.car_model, s.track_name, COALESCE(s.track_config, ''),
                    s.session_type,
                    COUNT(l.id) AS lap_count,
                    MIN(CASE WHEN l.is_valid_for_pace = 1 AND l.lap_time_ms > 0 THEN l.lap_time_ms ELSE NULL END) AS best_lap_ms
             FROM sessions s
             LEFT JOIN laps l ON l.session_id = s.id
             GROUP BY s.id
             ORDER BY s.started_at_ms DESC
             LIMIT ?1",
        ) else {
            return Vec::new();
        };
        let rows = stmt.query_map([limit as i64], |row| {
            Ok(SessionRecord {
                id: row.get(0)?,
                started_at_ms: row.get(1)?,
                simulator_name: row.get(2)?,
                source_mode: row.get(3)?,
                car_model: row.get(4)?,
                track_name: row.get(5)?,
                track_config: row.get(6)?,
                session_type: row.get(7)?,
                lap_count: row.get::<_, i64>(8)? as usize,
                best_lap_ms: row.get(9)?,
            })
        });
        rows.map(|iter| iter.filter_map(Result::ok).collect())
            .unwrap_or_default()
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
                    COALESCE(s.track_config, '')
             FROM laps l
             LEFT JOIN lap_traces t ON t.lap_id = l.id
             LEFT JOIN sessions s ON s.id = l.session_id
             WHERE l.session_id = ?1
             ORDER BY l.lap_number ASC, l.id ASC",
        ) else {
            return Vec::new();
        };
        let rows = stmt.query_map([session_id], |row| {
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
                driver_name: driver_name.to_string(),
                car_model: row.get(10)?,
                track_name: row.get(11)?,
                track_config: row.get(12)?,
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
        let row = guard
            .conn
            .query_row(
                "SELECT l.id, COALESCE(l.session_id, 0), l.lap_number, l.lap_time_ms,
                        l.tyre_compound, l.is_valid_for_pace, l.fuel_used_liters,
                        t.track_length_m, l.recorded_at_ms,
                        COALESCE(s.car_model, ''), COALESCE(s.track_name, ''), COALESCE(s.track_config, ''),
                        t.trace_json
                 FROM laps l
                 INNER JOIN lap_traces t ON t.lap_id = l.id
                 LEFT JOIN sessions s ON s.id = l.session_id
                 WHERE l.id = ?1",
                [lap_id],
                |r| map_stored_lap_row(r, driver_name),
            )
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

    pub fn get_session_source_mode(&self, session_id: i64) -> Option<String> {
        let guard = self.inner.lock().ok()?;
        guard
            .conn
            .query_row(
                "SELECT source_mode FROM sessions WHERE id = ?1",
                [session_id],
                |r| r.get(0),
            )
            .optional()
            .ok()?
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
        let Ok(mut stmt) = guard.conn.prepare(
            "SELECT l.id, COALESCE(l.session_id, 0), l.lap_number, l.lap_time_ms,
                    l.tyre_compound, l.is_valid_for_pace, l.fuel_used_liters,
                    t.track_length_m, l.recorded_at_ms,
                    COALESCE(s.car_model, ''), COALESCE(s.track_name, ''), COALESCE(s.track_config, ''),
                    t.trace_json
             FROM laps l
             INNER JOIN lap_traces t ON t.lap_id = l.id
             LEFT JOIN sessions s ON s.id = l.session_id
             WHERE l.session_id = ?1
               AND l.is_valid_for_pace = 1
               AND l.lap_time_ms > 0
             ORDER BY l.lap_time_ms ASC
             LIMIT ?2",
        ) else {
            return Vec::new();
        };
        let Ok(rows) = stmt.query_map(params![session_id, limit as i64], |r| {
            map_stored_lap_row(r, driver_name)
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
        source_mode: Option<&str>,
        driver_name: &str,
        limit: usize,
    ) -> Vec<(StoredLapRecord, Vec<TraceSample>)> {
        let Ok(guard) = self.inner.lock() else {
            return Vec::new();
        };
        let Ok(mut stmt) = guard.conn.prepare(
            "SELECT l.id, COALESCE(l.session_id, 0), l.lap_number, l.lap_time_ms,
                    l.tyre_compound, l.is_valid_for_pace, l.fuel_used_liters,
                    t.track_length_m, l.recorded_at_ms,
                    s.car_model, s.track_name, COALESCE(s.track_config, ''),
                    t.trace_json
             FROM laps l
             INNER JOIN lap_traces t ON t.lap_id = l.id
             INNER JOIN sessions s ON s.id = l.session_id
             WHERE lower(s.car_model) = lower(?1)
               AND lower(s.track_name) = lower(?2)
               AND lower(COALESCE(s.track_config, '')) = lower(?3)
               AND (?4 IS NULL OR upper(s.source_mode) = upper(?4))
               AND l.is_valid_for_pace = 1
               AND l.lap_time_ms > 0
             ORDER BY l.lap_time_ms ASC
             LIMIT ?5",
        ) else {
            return Vec::new();
        };
        let Ok(rows) = stmt.query_map(
            params![car_model, track_name, track_config, source_mode, limit as i64],
            |r| map_stored_lap_row(r, driver_name),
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
        self.get_best_lap_for_car_track_in_mode(
            car_model,
            track_name,
            track_config,
            None,
            driver_name,
        )
    }

    pub fn get_best_lap_for_car_track_in_mode(
        &self,
        car_model: &str,
        track_name: &str,
        track_config: &str,
        source_mode: Option<&str>,
        driver_name: &str,
    ) -> Option<(StoredLapRecord, Vec<TraceSample>)> {
        let guard = self.inner.lock().ok()?;
        let row = guard
            .conn
            .query_row(
                "SELECT l.id, COALESCE(l.session_id, 0), l.lap_number, l.lap_time_ms,
                        l.tyre_compound, l.is_valid_for_pace, l.fuel_used_liters,
                        t.track_length_m, l.recorded_at_ms,
                        s.car_model, s.track_name, COALESCE(s.track_config, ''),
                        t.trace_json
                 FROM laps l
                 INNER JOIN lap_traces t ON t.lap_id = l.id
                 INNER JOIN sessions s ON s.id = l.session_id
                 WHERE lower(s.car_model) = lower(?1)
                   AND lower(s.track_name) = lower(?2)
                   AND lower(COALESCE(s.track_config, '')) = lower(?3)
                   AND (?4 IS NULL OR upper(s.source_mode) = upper(?4))
                   AND l.is_valid_for_pace = 1
                   AND l.lap_time_ms > 0
                 ORDER BY l.lap_time_ms ASC
                 LIMIT 1",
                params![car_model, track_name, track_config, source_mode],
                |r| map_stored_lap_row(r, driver_name),
            )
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
        source_mode: Option<&str>,
        driver_name: &str,
        require_valid_pace: bool,
    ) -> Option<(StoredLapRecord, Vec<TraceSample>)> {
        let guard = self.inner.lock().ok()?;
        let row = guard
            .conn
            .query_row(
                "SELECT l.id, COALESCE(l.session_id, 0), l.lap_number, l.lap_time_ms,
                        l.tyre_compound, l.is_valid_for_pace, l.fuel_used_liters,
                        t.track_length_m, l.recorded_at_ms,
                        s.car_model, s.track_name, COALESCE(s.track_config, ''),
                        t.trace_json
                 FROM laps l
                 INNER JOIN lap_traces t ON t.lap_id = l.id
                 INNER JOIN sessions s ON s.id = l.session_id
                 WHERE lower(s.car_model) = lower(?1)
                   AND lower(s.track_name) = lower(?2)
                   AND lower(COALESCE(s.track_config, '')) = lower(?3)
                   AND (?4 IS NULL OR upper(s.source_mode) = upper(?4))
                   AND (?5 = 0 OR l.is_valid_for_pace = 1)
                   AND l.lap_time_ms > 0
                 ORDER BY l.id DESC
                 LIMIT 1",
                params![
                    car_model,
                    track_name,
                    track_config,
                    source_mode,
                    i32::from(require_valid_pace)
                ],
                |r| map_stored_lap_row(r, driver_name),
            )
            .optional()
            .ok()??;
        let trace: Vec<TraceSample> = serde_json::from_str(&row.1).ok()?;
        Some((row.0, trace))
    }

    pub fn save_reference_lap(
        &self,
        record: &ReferenceLapRecord,
        trace: &[TraceSample],
    ) -> Result<(), DomainError> {
        let trace_json = serde_json::to_string(trace)
            .map_err(|e| DomainError::Storage(format!("Error serializando trazada: {e}")))?;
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
                    track_length_m, imported_at_ms, trace_json
                 ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14)",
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
                    record.track_length_m,
                    record.imported_at_ms,
                    trace_json
                ],
            )
            .map_err(|e| DomainError::Storage(format!("Error guardando vuelta referencia: {e}")))?;
        Ok(())
    }

    pub fn list_reference_laps(&self) -> Vec<ReferenceLapRecord> {
        let Ok(guard) = self.inner.lock() else {
            return Vec::new();
        };
        let Ok(mut stmt) = guard.conn.prepare(
            "SELECT id, driver_name, car_model, track_name, track_config, lap_time_ms,
                    tyre_compound, road_temp_c, surface_grip, setup_name, setup_hash,
                    track_length_m, imported_at_ms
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
                track_length_m: row.get(11)?,
                imported_at_ms: row.get(12)?,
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
                        track_length_m, imported_at_ms, trace_json
                 FROM reference_laps WHERE id = ?1",
                [id],
                |r| {
                    let trace_json: String = r.get(13)?;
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
                            track_length_m: r.get(11)?,
                            imported_at_ms: r.get(12)?,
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
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    #[test]
    fn persists_and_reads_sessions_laps_traces_references_and_radio() {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let db_path = std::env::temp_dir().join(format!("fda_sqlite_test_{nanos}.db"));
        let store = SessionStore::open(&db_path).unwrap();
        let session_id = store
            .start_session("AC1", "LIVE", "gt3", "monza", "", "RACE")
            .unwrap();

        let lap_id = store
            .record_lap(&LapSummary {
                lap_number: 1,
                lap_time_ms: 108_250,
                fuel_start_liters: 40.0,
                fuel_end_liters: 37.4,
                fuel_used_liters: Some(2.6),
                is_valid_for_fuel: true,
                is_valid_for_pace: true,
                is_in_lap: false,
                is_out_lap: false,
                tyre_compound: "Medium".into(),
                avg_wear_pct: Some(98.5),
                recorded_at_ms: 1_000,
            })
            .unwrap();

        let sample = TraceSample {
            distance_m: 100.0,
            normalized_pos: 0.02,
            lap_time_ms: 2_000,
            speed_kmh: 220.0,
            gas: 1.0,
            brake: 0.0,
            steer_angle: 0.0,
            acc_g_lat: 0.1,
            acc_g_lon: 0.2,
            slip_front: 0.03,
            slip_rear: 0.02,
            pos_x: 10.0,
            pos_y: 0.0,
            pos_z: 20.0,
            gear: 4,
        };
        store.record_lap_trace(lap_id, session_id, 4800.0, &[sample]);

        let sessions = store.list_sessions(10);
        assert_eq!(sessions.len(), 1);
        assert_eq!(sessions[0].lap_count, 1);
        assert_eq!(sessions[0].best_lap_ms, Some(108_250));

        let session_laps = store.list_session_laps(session_id, "Piloto FDA");
        assert_eq!(session_laps.len(), 1);
        assert!(session_laps[0].has_trace);

        let best = store
            .get_best_lap_for_car_track("gt3", "monza", "", "Piloto FDA")
            .unwrap();
        assert_eq!(best.1.len(), 1);

        let ref_rec = ReferenceLapRecord {
            id: "ref_1".into(),
            driver_name: "Carlos FDA".into(),
            car_model: "gt3".into(),
            track_name: "monza".into(),
            track_config: String::new(),
            lap_time_ms: 107_100,
            tyre_compound: "Medium".into(),
            road_temp_c: Some(32.0),
            surface_grip: Some(0.99),
            setup_name: "FDA Monza Fixed".into(),
            setup_hash: Some("abc123".into()),
            track_length_m: 4800.0,
            imported_at_ms: 3_000,
        };
        store.save_reference_lap(&ref_rec, &best.1).unwrap();
        assert_eq!(store.list_reference_laps().len(), 1);
        assert_eq!(
            store.get_reference_lap_with_trace("ref_1").unwrap().0.driver_name,
            "Carlos FDA"
        );
        store.delete_reference_lap("ref_1").unwrap();
        assert!(store.list_reference_laps().is_empty());

        store.record_radio_message(&RadioMessage {
            id: "msg1".into(),
            timestamp_ms: 2_000,
            category: MessageCategory::Query,
            intent_type: Some("FUEL_REMAINING".into()),
            text: "¿Cuánto combustible me queda?".into(),
            origin: "TEXT".into(),
        });
        assert_eq!(store.list_recent_radio(10).len(), 1);

        {
            let guard = store.inner.lock().unwrap();
            let plan_detail: String = guard
                .conn
                .query_row(
                    "EXPLAIN QUERY PLAN SELECT id FROM radio_log ORDER BY timestamp_ms DESC LIMIT 5",
                    [],
                    |r| r.get(3),
                )
                .unwrap();
            assert!(
                plan_detail.contains("idx_radio_log_timestamp"),
                "expected index scan, got: {plan_detail}"
            );
        }

        drop(store);
        let _ = fs::remove_file(&db_path);
        let _ = fs::remove_file(db_path.with_extension("db-wal"));
        let _ = fs::remove_file(db_path.with_extension("db-shm"));
    }

    #[test]
    fn filters_best_and_latest_laps_by_source_mode_and_valid_pace() {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let db_path = std::env::temp_dir().join(format!("fda_sqlite_mode_test_{nanos}.db"));
        let store = SessionStore::open(&db_path).unwrap();

        let sample = TraceSample {
            distance_m: 100.0,
            normalized_pos: 0.02,
            lap_time_ms: 2_000,
            speed_kmh: 210.0,
            gas: 1.0,
            brake: 0.0,
            steer_angle: 0.0,
            acc_g_lat: 0.1,
            acc_g_lon: 0.2,
            slip_front: 0.03,
            slip_rear: 0.02,
            pos_x: 10.0,
            pos_y: 0.0,
            pos_z: 20.0,
            gear: 4,
        };

        // Replay session has a faster lap that must NOT contaminate LIVE personal bests
        let replay_sess = store
            .start_session("AC1", "REPLAY", "gt3", "monza", "", "PRACTICE")
            .unwrap();
        let replay_lap = store
            .record_lap(&LapSummary {
                lap_number: 1,
                lap_time_ms: 104_000,
                fuel_start_liters: 40.0,
                fuel_end_liters: 37.5,
                fuel_used_liters: Some(2.5),
                is_valid_for_fuel: true,
                is_valid_for_pace: true,
                is_in_lap: false,
                is_out_lap: false,
                tyre_compound: "Soft".into(),
                avg_wear_pct: Some(99.0),
                recorded_at_ms: 1_000,
            })
            .unwrap();
        store.record_lap_trace(replay_lap, replay_sess, 4800.0, std::slice::from_ref(&sample));

        // Live session with two valid laps and one invalid (in/out) lap at the end
        let live_sess = store
            .start_session("AC1", "LIVE", "gt3", "monza", "", "RACE")
            .unwrap();
        let live_lap_1 = store
            .record_lap(&LapSummary {
                lap_number: 1,
                lap_time_ms: 107_000,
                fuel_start_liters: 40.0,
                fuel_end_liters: 37.5,
                fuel_used_liters: Some(2.5),
                is_valid_for_fuel: true,
                is_valid_for_pace: true,
                is_in_lap: false,
                is_out_lap: false,
                tyre_compound: "Medium".into(),
                avg_wear_pct: Some(98.5),
                recorded_at_ms: 2_000,
            })
            .unwrap();
        store.record_lap_trace(live_lap_1, live_sess, 4800.0, std::slice::from_ref(&sample));

        let live_lap_2 = store
            .record_lap(&LapSummary {
                lap_number: 2,
                lap_time_ms: 108_500,
                fuel_start_liters: 37.5,
                fuel_end_liters: 35.0,
                fuel_used_liters: Some(2.5),
                is_valid_for_fuel: true,
                is_valid_for_pace: true,
                is_in_lap: false,
                is_out_lap: false,
                tyre_compound: "Medium".into(),
                avg_wear_pct: Some(97.0),
                recorded_at_ms: 3_000,
            })
            .unwrap();
        store.record_lap_trace(live_lap_2, live_sess, 4800.0, std::slice::from_ref(&sample));

        let live_lap_3_invalid = store
            .record_lap(&LapSummary {
                lap_number: 3,
                lap_time_ms: 120_000,
                fuel_start_liters: 35.0,
                fuel_end_liters: 33.0,
                fuel_used_liters: Some(2.0),
                is_valid_for_fuel: false,
                is_valid_for_pace: false,
                is_in_lap: true,
                is_out_lap: false,
                tyre_compound: "Medium".into(),
                avg_wear_pct: Some(96.0),
                recorded_at_ms: 4_000,
            })
            .unwrap();
        store.record_lap_trace(live_lap_3_invalid, live_sess, 4800.0, std::slice::from_ref(&sample));

        let best_live = store
            .get_best_lap_for_car_track_in_mode("gt3", "monza", "", Some("LIVE"), "Piloto FDA")
            .unwrap();
        assert_eq!(best_live.0.id, live_lap_1);
        assert_eq!(best_live.0.lap_time_ms, 107_000);

        let best_replay = store
            .get_best_lap_for_car_track_in_mode("gt3", "monza", "", Some("REPLAY"), "Piloto FDA")
            .unwrap();
        assert_eq!(best_replay.0.id, replay_lap);

        let latest_valid_live = store
            .get_latest_lap_with_trace("gt3", "monza", "", Some("LIVE"), "Piloto FDA", true)
            .unwrap();
        assert_eq!(latest_valid_live.0.id, live_lap_2);

        let latest_any_live = store
            .get_latest_lap_with_trace("gt3", "monza", "", Some("LIVE"), "Piloto FDA", false)
            .unwrap();
        assert_eq!(latest_any_live.0.id, live_lap_3_invalid);

        drop(store);
        let _ = fs::remove_file(&db_path);
        let _ = fs::remove_file(db_path.with_extension("db-wal"));
        let _ = fs::remove_file(db_path.with_extension("db-shm"));
    }
}
