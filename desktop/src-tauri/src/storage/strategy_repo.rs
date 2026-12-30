//! SQLite persistence for historical compound stint rows, measured pit-lane transit profiles,
//! and customizable FDA championship race rules presets.

use rusqlite::{params, OptionalExtension};

use crate::core::errors::DomainError;
use crate::core::models::{
    now_ms, DataQuality, RaceRulesConfig, RaceRulesPresetRecord, TrackPitProfile,
    DEFAULT_PIT_TRANSIT_LOSS_S,
};
use crate::storage::session_store::SessionStore;

#[derive(Debug, Clone)]
pub struct HistoricalCompoundLapRow {
    pub session_id: i64,
    pub lap_number: i32,
    pub lap_time_ms: i32,
    pub fuel_start_liters: f32,
    pub fuel_used_liters: Option<f32>,
    pub is_valid_for_pace: bool,
    pub is_valid_for_fuel: bool,
    pub is_in_lap: bool,
    pub is_out_lap: bool,
    pub tyre_compound: String,
    pub avg_wear_pct: Option<f32>,
    pub min_wear_pct: Option<f32>,
    pub limiting_wheel: Option<String>,
    pub wear_delta_pct: Option<f32>,
    pub stint_lap_index: i32,
    pub had_yellow_flag: bool,
}

fn builtin_fda_presets(
    car_model: &str,
    track_name: &str,
    track_config: &str,
) -> Vec<RaceRulesPresetRecord> {
    vec![
        RaceRulesPresetRecord {
            id: "builtin_fda_sprint".to_string(),
            name: "FDA Sprint (Sin parada obligatoria)".to_string(),
            is_builtin: true,
            car_model: car_model.to_string(),
            track_name: track_name.to_string(),
            track_config: track_config.to_string(),
            rules: RaceRulesConfig::fda_sprint_default(),
            updated_at_ms: 0,
        },
        RaceRulesPresetRecord {
            id: "builtin_fda_feature".to_string(),
            name: "FDA Feature (1 parada obligatoria)".to_string(),
            is_builtin: true,
            car_model: car_model.to_string(),
            track_name: track_name.to_string(),
            track_config: track_config.to_string(),
            rules: RaceRulesConfig::fda_feature_mandatory_pit_default(),
            updated_at_ms: 0,
        },
        RaceRulesPresetRecord {
            id: "builtin_fda_endurance".to_string(),
            name: "FDA Endurance (60 min + 1 vta)".to_string(),
            is_builtin: true,
            car_model: car_model.to_string(),
            track_name: track_name.to_string(),
            track_config: track_config.to_string(),
            rules: RaceRulesConfig::fda_endurance_default(),
            updated_at_ms: 0,
        },
    ]
}

impl SessionStore {
    /// Batch-loads all laps for `(car_model, track_name, track_config)` in chronological session/lap order,
    /// reconstructing `stint_lap_index` and per-lap `wear_delta_pct` automatically for legacy sessions
    /// recorded prior to the additive migration.
    pub fn load_compound_laps_for_car_track(
        &self,
        car_model: &str,
        track_name: &str,
        track_config: &str,
    ) -> Vec<HistoricalCompoundLapRow> {
        if car_model.trim().is_empty() || track_name.trim().is_empty() {
            return Vec::new();
        }
        let Ok(guard) = self.inner.lock() else {
            return Vec::new();
        };
        let sql = "
            SELECT COALESCE(l.session_id, 0), l.lap_number, l.lap_time_ms,
                   l.fuel_start_liters, l.fuel_used_liters,
                   l.is_valid_for_pace, l.is_valid_for_fuel,
                   l.is_in_lap, l.is_out_lap,
                   l.tyre_compound, l.avg_wear_pct,
                   l.min_wear_pct, l.limiting_wheel, l.wear_delta_pct,
                   COALESCE(l.stint_lap_index, 1), COALESCE(l.had_yellow_flag, 0)
            FROM laps l
            INNER JOIN sessions s ON s.id = l.session_id
            WHERE lower(s.car_model) = lower(?1)
              AND lower(s.track_name) = lower(?2)
              AND lower(COALESCE(s.track_config, '')) = lower(?3)
            ORDER BY l.session_id ASC, l.lap_number ASC, l.id ASC
        ";
        let Ok(mut stmt) = guard.conn.prepare(sql) else {
            return Vec::new();
        };
        let raw_rows: Vec<HistoricalCompoundLapRow> = stmt
            .query_map(params![car_model, track_name, track_config], |r| {
                Ok(HistoricalCompoundLapRow {
                    session_id: r.get(0)?,
                    lap_number: r.get(1)?,
                    lap_time_ms: r.get(2)?,
                    fuel_start_liters: r.get(3)?,
                    fuel_used_liters: r.get(4)?,
                    is_valid_for_pace: r.get::<_, i32>(5)? != 0,
                    is_valid_for_fuel: r.get::<_, i32>(6)? != 0,
                    is_in_lap: r.get::<_, i32>(7)? != 0,
                    is_out_lap: r.get::<_, i32>(8)? != 0,
                    tyre_compound: r.get(9)?,
                    avg_wear_pct: r.get(10)?,
                    min_wear_pct: r.get(11)?,
                    limiting_wheel: r.get(12)?,
                    wear_delta_pct: r.get(13)?,
                    stint_lap_index: r.get(14)?,
                    had_yellow_flag: r.get::<_, i32>(15)? != 0,
                })
            })
            .ok()
            .into_iter()
            .flatten()
            .filter_map(Result::ok)
            .collect();

        normalize_historical_stint_indices(raw_rows)
    }

    pub fn list_distinct_compounds_for_car_track(
        &self,
        car_model: &str,
        track_name: &str,
        track_config: &str,
    ) -> Vec<String> {
        let Ok(guard) = self.inner.lock() else {
            return Vec::new();
        };
        let sql = "
            SELECT DISTINCT trim(l.tyre_compound)
            FROM laps l
            INNER JOIN sessions s ON s.id = l.session_id
            WHERE lower(s.car_model) = lower(?1)
              AND lower(s.track_name) = lower(?2)
              AND lower(COALESCE(s.track_config, '')) = lower(?3)
              AND trim(l.tyre_compound) <> ''
            ORDER BY l.tyre_compound ASC
        ";
        let Ok(mut stmt) = guard.conn.prepare(sql) else {
            return Vec::new();
        };
        stmt.query_map(params![car_model, track_name, track_config], |r| r.get(0))
            .ok()
            .into_iter()
            .flatten()
            .filter_map(Result::ok)
            .collect()
    }

    pub fn record_pit_transit_sample(
        &self,
        track_name: &str,
        track_config: &str,
        transit_loss_s: f32,
    ) {
        if track_name.trim().is_empty() || !(5.0..=65.0).contains(&transit_loss_s) {
            return;
        }
        let Ok(guard) = self.inner.lock() else {
            return;
        };
        let existing: Option<(Option<f32>, i64, Option<f32>)> = guard
            .conn
            .query_row(
                "SELECT avg_transit_loss_s, sample_count, manual_transit_loss_s
                 FROM track_pit_profiles
                 WHERE lower(track_name) = lower(?1)
                   AND lower(track_config) = lower(?2)",
                params![track_name, track_config],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .optional()
            .ok()
            .flatten();

        let (next_avg, next_count, manual) = match existing {
            Some((Some(prev_avg), count, manual)) if count > 0 => {
                let capped = count.min(19) as f32;
                let blended = (prev_avg * capped + transit_loss_s) / (capped + 1.0);
                (((blended * 100.0).round() / 100.0), count + 1, manual)
            }
            Some((_, _, manual)) => (((transit_loss_s * 100.0).round() / 100.0), 1, manual),
            None => (((transit_loss_s * 100.0).round() / 100.0), 1, None),
        };

        let _ = guard.conn.execute(
            "INSERT OR REPLACE INTO track_pit_profiles (
                track_name, track_config, avg_transit_loss_s, sample_count, manual_transit_loss_s, updated_at_ms
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![track_name, track_config, next_avg, next_count, manual, now_ms()],
        );
    }

    pub fn set_manual_track_pit_loss(
        &self,
        track_name: &str,
        track_config: &str,
        manual_loss_s: Option<f32>,
    ) {
        if track_name.trim().is_empty() {
            return;
        }
        let clean_manual = manual_loss_s.filter(|&v| (4.0..=90.0).contains(&v));
        let Ok(guard) = self.inner.lock() else {
            return;
        };
        let existing: Option<(Option<f32>, i64)> = guard
            .conn
            .query_row(
                "SELECT avg_transit_loss_s, sample_count
                 FROM track_pit_profiles
                 WHERE lower(track_name) = lower(?1)
                   AND lower(track_config) = lower(?2)",
                params![track_name, track_config],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()
            .ok()
            .flatten();

        let (avg_opt, count) = existing.unwrap_or((None, 0));
        let _ = guard.conn.execute(
            "INSERT OR REPLACE INTO track_pit_profiles (
                track_name, track_config, avg_transit_loss_s, sample_count, manual_transit_loss_s, updated_at_ms
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![track_name, track_config, avg_opt, count, clean_manual, now_ms()],
        );
    }

    pub fn get_track_pit_profile(&self, track_name: &str, track_config: &str) -> TrackPitProfile {
        if track_name.trim().is_empty() {
            return TrackPitProfile::fallback(track_name, track_config);
        }
        let Ok(guard) = self.inner.lock() else {
            return TrackPitProfile::fallback(track_name, track_config);
        };
        let row: Option<(Option<f32>, i64, Option<f32>)> = guard
            .conn
            .query_row(
                "SELECT avg_transit_loss_s, sample_count, manual_transit_loss_s
                 FROM track_pit_profiles
                 WHERE lower(track_name) = lower(?1)
                   AND lower(track_config) = lower(?2)",
                params![track_name, track_config],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .optional()
            .ok()
            .flatten();

        match row {
            Some((measured, count, manual)) => {
                let (effective, quality) = if let Some(m) = manual.filter(|&v| v > 0.0) {
                    (m, DataQuality::ManualProfile)
                } else if let Some(avg) = measured.filter(|&v| v > 0.0) {
                    (avg, DataQuality::Derived)
                } else {
                    (DEFAULT_PIT_TRANSIT_LOSS_S, DataQuality::Unavailable)
                };
                TrackPitProfile {
                    track_name: track_name.to_string(),
                    track_config: track_config.to_string(),
                    measured_transit_loss_s: measured,
                    sample_count: count.max(0) as usize,
                    manual_transit_loss_s: manual,
                    effective_transit_loss_s: effective,
                    quality,
                }
            }
            None => TrackPitProfile::fallback(track_name, track_config),
        }
    }

    pub fn list_race_rules_presets(
        &self,
        car_model: &str,
        track_name: &str,
        track_config: &str,
    ) -> Vec<RaceRulesPresetRecord> {
        let mut out = builtin_fda_presets(car_model, track_name, track_config);
        let Ok(guard) = self.inner.lock() else {
            return out;
        };
        let sql = "
            SELECT id, name, car_model, track_name, track_config, rules_json, updated_at_ms
            FROM race_rules_presets
            WHERE (car_model = '' OR lower(car_model) = lower(?1))
              AND (track_name = '' OR lower(track_name) = lower(?2))
            ORDER BY updated_at_ms DESC
        ";
        let Ok(mut stmt) = guard.conn.prepare(sql) else {
            return out;
        };
        let custom = stmt
            .query_map(params![car_model, track_name], |r| {
                let id: String = r.get(0)?;
                let name: String = r.get(1)?;
                let car: String = r.get(2)?;
                let track: String = r.get(3)?;
                let cfg: String = r.get(4)?;
                let json: String = r.get(5)?;
                let updated: i64 = r.get(6)?;
                Ok((id, name, car, track, cfg, json, updated))
            })
            .ok()
            .into_iter()
            .flatten()
            .filter_map(Result::ok);

        for (id, name, car, track, cfg, json, updated) in custom {
            if let Ok(mut rules) = serde_json::from_str::<RaceRulesConfig>(&json) {
                rules.preset_id = Some(id.clone());
                rules.preset_name = name.clone();
                out.push(RaceRulesPresetRecord {
                    id,
                    name,
                    is_builtin: false,
                    car_model: car,
                    track_name: track,
                    track_config: cfg,
                    rules,
                    updated_at_ms: updated,
                });
            }
        }
        out
    }

    pub fn save_race_rules_preset(
        &self,
        name: &str,
        car_model: &str,
        track_name: &str,
        track_config: &str,
        mut rules: RaceRulesConfig,
    ) -> Result<RaceRulesPresetRecord, DomainError> {
        let trimmed = name.trim();
        if trimmed.is_empty() {
            return Err(DomainError::Storage(
                "El nombre del perfil de reglamento no puede estar vacío.".into(),
            ));
        }
        let now = now_ms();
        let id = rules
            .preset_id
            .clone()
            .filter(|pid| !pid.starts_with("builtin_") && !pid.trim().is_empty())
            .unwrap_or_else(|| format!("fda_preset_{now}"));
        rules.preset_id = Some(id.clone());
        rules.preset_name = trimmed.to_string();

        let json = serde_json::to_string(&rules)
            .map_err(|e| DomainError::Storage(format!("Error serializando reglamento: {e}")))?;

        let guard = self
            .inner
            .lock()
            .map_err(|_| DomainError::Storage("Almacén SQLite ocupado.".into()))?;
        guard
            .conn
            .execute(
                "INSERT OR REPLACE INTO race_rules_presets (
                    id, name, car_model, track_name, track_config, rules_json, updated_at_ms
                 ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
                params![id, trimmed, car_model, track_name, track_config, json, now],
            )
            .map_err(|e| DomainError::Storage(format!("Error guardando reglamento: {e}")))?;

        Ok(RaceRulesPresetRecord {
            id,
            name: trimmed.to_string(),
            is_builtin: false,
            car_model: car_model.to_string(),
            track_name: track_name.to_string(),
            track_config: track_config.to_string(),
            rules,
            updated_at_ms: now,
        })
    }

    pub fn delete_race_rules_preset(&self, preset_id: &str) -> Result<(), DomainError> {
        if preset_id.starts_with("builtin_") {
            return Err(DomainError::Storage(
                "Las plantillas base de FDA no se pueden eliminar.".into(),
            ));
        }
        let guard = self
            .inner
            .lock()
            .map_err(|_| DomainError::Storage("Almacén SQLite ocupado.".into()))?;
        guard
            .conn
            .execute("DELETE FROM race_rules_presets WHERE id = ?1", [preset_id])
            .map_err(|e| DomainError::Storage(format!("Error eliminando reglamento: {e}")))?;
        Ok(())
    }
}

fn normalize_historical_stint_indices(
    mut rows: Vec<HistoricalCompoundLapRow>,
) -> Vec<HistoricalCompoundLapRow> {
    let mut prev_session: Option<i64> = None;
    let mut prev_compound = String::new();
    let mut prev_wear: Option<f32> = None;
    let mut inferred_stint_lap = 0_i32;

    for row in &mut rows {
        let effective_wear = row.min_wear_pct.or(row.avg_wear_pct);
        let fresh_tyres_fitted = match (prev_wear, effective_wear) {
            (Some(pw), Some(cw)) => cw > pw + 3.0,
            _ => false,
        };
        let session_or_compound_changed = prev_session != Some(row.session_id)
            || !prev_compound.eq_ignore_ascii_case(&row.tyre_compound);

        if session_or_compound_changed || row.is_out_lap || fresh_tyres_fitted {
            inferred_stint_lap = 1;
        } else {
            inferred_stint_lap += 1;
        }

        if row.stint_lap_index <= 1 && inferred_stint_lap > 1 {
            row.stint_lap_index = inferred_stint_lap;
        }

        if row.wear_delta_pct.is_none() && !session_or_compound_changed && !fresh_tyres_fitted {
            if let (Some(pw), Some(cw)) = (prev_wear, effective_wear) {
                let delta = pw - cw;
                if (0.01..=25.0).contains(&delta) {
                    row.wear_delta_pct = Some((delta * 1000.0).round() / 1000.0);
                }
            }
        }
        if row.min_wear_pct.is_none() {
            row.min_wear_pct = row.avg_wear_pct;
        }

        prev_session = Some(row.session_id);
        prev_compound = row.tyre_compound.clone();
        prev_wear = effective_wear;
    }

    rows
}
