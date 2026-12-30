//! SQLite schema, safe additive migrations, indexes, and legacy synthetic Replay purge.

use rusqlite::Connection;

use crate::core::errors::DomainError;

const BASE_SCHEMA_SQL: &str = "
CREATE TABLE IF NOT EXISTS sessions (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    started_at_ms INTEGER NOT NULL,
    ended_at_ms INTEGER,
    simulator_name TEXT NOT NULL,
    source_mode TEXT NOT NULL,
    car_model TEXT NOT NULL,
    track_name TEXT NOT NULL,
    track_config TEXT NOT NULL DEFAULT '',
    session_type TEXT NOT NULL,
    driver_name TEXT NOT NULL DEFAULT '',
    air_temp_c REAL,
    road_temp_c REAL,
    surface_grip REAL,
    setup_name TEXT,
    setup_chassis_hash TEXT,
    setup_trim_hash TEXT,
    setup_source TEXT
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
    recorded_at_ms INTEGER NOT NULL,
    road_temp_c REAL,
    air_temp_c REAL,
    surface_grip REAL,
    setup_name TEXT,
    setup_chassis_hash TEXT,
    setup_trim_hash TEXT,
    min_wear_pct REAL,
    limiting_wheel TEXT,
    wear_delta_pct REAL,
    stint_lap_index INTEGER NOT NULL DEFAULT 1,
    had_yellow_flag INTEGER NOT NULL DEFAULT 0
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
    setup_trim_hash TEXT,
    setup_params_json TEXT NOT NULL DEFAULT '{}',
    track_length_m REAL NOT NULL,
    imported_at_ms INTEGER NOT NULL,
    trace_json TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS setup_snapshots (
    chassis_hash TEXT NOT NULL,
    trim_hash TEXT NOT NULL,
    car_model TEXT NOT NULL,
    setup_name TEXT NOT NULL,
    source_kind TEXT NOT NULL,
    params_json TEXT NOT NULL,
    captured_at_ms INTEGER NOT NULL,
    PRIMARY KEY (chassis_hash, trim_hash)
);

CREATE TABLE IF NOT EXISTS car_track_benchmarks (
    car_model TEXT NOT NULL,
    track_name TEXT NOT NULL,
    track_config TEXT NOT NULL DEFAULT '',
    best_lap_id INTEGER,
    best_lap_ms INTEGER,
    best_practice_lap_id INTEGER,
    best_practice_lap_ms INTEGER,
    best_race_lap_id INTEGER,
    best_race_lap_ms INTEGER,
    theoretical_best_ms INTEGER,
    pinned_base_chassis_hash TEXT,
    updated_at_ms INTEGER NOT NULL,
    PRIMARY KEY (car_model, track_name, track_config)
);

CREATE TABLE IF NOT EXISTS track_ribbons (
    track_name TEXT NOT NULL,
    track_config TEXT NOT NULL DEFAULT '',
    source_kind TEXT NOT NULL,
    ribbon_json TEXT NOT NULL,
    updated_at_ms INTEGER NOT NULL,
    PRIMARY KEY (track_name, track_config)
);

CREATE TABLE IF NOT EXISTS track_pit_profiles (
    track_name TEXT NOT NULL,
    track_config TEXT NOT NULL DEFAULT '',
    avg_transit_loss_s REAL,
    sample_count INTEGER NOT NULL DEFAULT 0,
    manual_transit_loss_s REAL,
    updated_at_ms INTEGER NOT NULL,
    PRIMARY KEY (track_name, track_config)
);

CREATE TABLE IF NOT EXISTS race_rules_presets (
    id TEXT PRIMARY KEY,
    name TEXT NOT NULL,
    car_model TEXT NOT NULL DEFAULT '',
    track_name TEXT NOT NULL DEFAULT '',
    track_config TEXT NOT NULL DEFAULT '',
    rules_json TEXT NOT NULL,
    updated_at_ms INTEGER NOT NULL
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

const ADDITIVE_COLUMN_MIGRATIONS: &[&str] = &[
    "ALTER TABLE sessions ADD COLUMN track_config TEXT NOT NULL DEFAULT ''",
    "ALTER TABLE sessions ADD COLUMN ended_at_ms INTEGER",
    "ALTER TABLE sessions ADD COLUMN driver_name TEXT NOT NULL DEFAULT ''",
    "ALTER TABLE sessions ADD COLUMN air_temp_c REAL",
    "ALTER TABLE sessions ADD COLUMN road_temp_c REAL",
    "ALTER TABLE sessions ADD COLUMN surface_grip REAL",
    "ALTER TABLE sessions ADD COLUMN setup_name TEXT",
    "ALTER TABLE sessions ADD COLUMN setup_chassis_hash TEXT",
    "ALTER TABLE sessions ADD COLUMN setup_trim_hash TEXT",
    "ALTER TABLE sessions ADD COLUMN setup_source TEXT",
    "ALTER TABLE laps ADD COLUMN road_temp_c REAL",
    "ALTER TABLE laps ADD COLUMN air_temp_c REAL",
    "ALTER TABLE laps ADD COLUMN surface_grip REAL",
    "ALTER TABLE laps ADD COLUMN setup_name TEXT",
    "ALTER TABLE laps ADD COLUMN setup_chassis_hash TEXT",
    "ALTER TABLE laps ADD COLUMN setup_trim_hash TEXT",
    "ALTER TABLE laps ADD COLUMN min_wear_pct REAL",
    "ALTER TABLE laps ADD COLUMN limiting_wheel TEXT",
    "ALTER TABLE laps ADD COLUMN wear_delta_pct REAL",
    "ALTER TABLE laps ADD COLUMN stint_lap_index INTEGER NOT NULL DEFAULT 1",
    "ALTER TABLE laps ADD COLUMN had_yellow_flag INTEGER NOT NULL DEFAULT 0",
    "ALTER TABLE reference_laps ADD COLUMN setup_trim_hash TEXT",
    "ALTER TABLE reference_laps ADD COLUMN setup_params_json TEXT NOT NULL DEFAULT '{}'",
];

const PURGE_SYNTHETIC_REPLAY_SQL: &str = "
DELETE FROM lap_traces WHERE session_id IN (SELECT id FROM sessions WHERE upper(source_mode) = 'REPLAY');
DELETE FROM laps WHERE session_id IN (SELECT id FROM sessions WHERE upper(source_mode) = 'REPLAY');
DELETE FROM pit_stops WHERE session_id IN (SELECT id FROM sessions WHERE upper(source_mode) = 'REPLAY');
DELETE FROM radio_log WHERE session_id IN (SELECT id FROM sessions WHERE upper(source_mode) = 'REPLAY');
DELETE FROM sessions WHERE upper(source_mode) = 'REPLAY';
";

const INDEXES_SQL: &str = "
CREATE INDEX IF NOT EXISTS idx_sessions_started_at
    ON sessions(started_at_ms DESC);
CREATE INDEX IF NOT EXISTS idx_sessions_car_track
    ON sessions(lower(car_model), lower(track_name), lower(track_config), started_at_ms DESC);
CREATE INDEX IF NOT EXISTS idx_laps_session_pace_time
    ON laps(session_id, is_valid_for_pace, lap_time_ms);
CREATE INDEX IF NOT EXISTS idx_laps_setup_chassis
    ON laps(setup_chassis_hash, is_valid_for_pace, lap_time_ms);
CREATE INDEX IF NOT EXISTS idx_laps_session_compound
    ON laps(session_id, tyre_compound, lap_number);
CREATE INDEX IF NOT EXISTS idx_lap_traces_session
    ON lap_traces(session_id);
CREATE INDEX IF NOT EXISTS idx_reference_laps_time
    ON reference_laps(lap_time_ms ASC);
CREATE INDEX IF NOT EXISTS idx_setup_snapshots_car
    ON setup_snapshots(lower(car_model), captured_at_ms DESC);
CREATE INDEX IF NOT EXISTS idx_pit_stops_session_updated
    ON pit_stops(session_id, updated_at_ms DESC);
CREATE INDEX IF NOT EXISTS idx_radio_log_timestamp
    ON radio_log(timestamp_ms DESC);
";

pub fn initialize_and_migrate(conn: &Connection) -> Result<(), DomainError> {
    conn.execute_batch(
        "PRAGMA journal_mode=WAL; PRAGMA synchronous=NORMAL; PRAGMA temp_store=MEMORY;",
    )
    .map_err(|e| DomainError::Storage(format!("Error configurando SQLite WAL: {e}")))?;

    conn.execute_batch(BASE_SCHEMA_SQL)
        .map_err(|e| DomainError::Storage(format!("Error creando esquema SQLite: {e}")))?;

    for alter_sql in ADDITIVE_COLUMN_MIGRATIONS {
        let _ = conn.execute(alter_sql, []);
    }

    let _ = conn.execute_batch(PURGE_SYNTHETIC_REPLAY_SQL);

    conn.execute_batch(INDEXES_SQL)
        .map_err(|e| DomainError::Storage(format!("Error creando índices SQLite: {e}")))?;

    Ok(())
}
