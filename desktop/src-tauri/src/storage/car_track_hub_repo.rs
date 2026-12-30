//! Historical Car + Circuit hub repository: grouped session catalogs, persisted Personal Best &
//! Theoretical Best records, setup value leaderboards ("¿Cuánto vale cada setup?"), and setup snapshot lookup.

use std::collections::{BTreeMap, HashMap};

use rusqlite::{params, OptionalExtension};

use crate::analysis::theoretical_best::synthesize_theoretical_best;
use crate::core::errors::DomainError;
use crate::core::models::{
    now_ms, AcSetupFileInfo, CarTrackGroupSummary, CarTrackOverview, ResolvedActiveSetup,
    SessionRecord, SetupPerformanceEntry, StoredLapRecord, TraceSample,
};
use crate::storage::session_store::{
    map_stored_lap_with_trace_row, query_sessions_locked, save_setup_snapshot_locked, SessionStore,
    STORED_LAP_WITH_TRACE_SELECT,
};

impl SessionStore {
    /// Recalculates and persists `car_track_benchmarks` (PB absolute, PB Practice/Qualy, PB Race,
    /// and Historical Theoretical Best across up to 40 fastest clean traced laps) for `(car, track, config)`.
    pub fn refresh_car_track_benchmarks(
        &self,
        car_model: &str,
        track_name: &str,
        track_config: &str,
        driver_name: &str,
    ) {
        if car_model.trim().is_empty() || track_name.trim().is_empty() {
            return;
        }
        let candidates = self.list_valid_laps_with_traces_for_car_track(
            car_model,
            track_name,
            track_config,
            driver_name,
            40,
        );
        let theoretical_best_ms =
            synthesize_theoretical_best(&candidates).map(|t| t.theoretical_lap_ms);

        let Ok(guard) = self.inner.lock() else {
            return;
        };

        let find_best = |race_filter: Option<bool>| -> Option<(i64, i32)> {
            let filter_mode: i32 = match race_filter {
                None => 0,
                Some(true) => 1,
                Some(false) => 2,
            };
            guard
                .conn
                .query_row(
                    "SELECT l.id, l.lap_time_ms
                     FROM laps l
                     INNER JOIN sessions s ON s.id = l.session_id
                     WHERE lower(s.car_model) = lower(?1)
                       AND lower(s.track_name) = lower(?2)
                       AND lower(COALESCE(s.track_config, '')) = lower(?3)
                       AND l.is_valid_for_pace = 1
                       AND l.lap_time_ms > 0
                       AND (
                            ?4 = 0
                            OR (?4 = 1 AND upper(s.session_type) = 'RACE')
                            OR (?4 = 2 AND upper(s.session_type) != 'RACE')
                       )
                     ORDER BY l.lap_time_ms ASC
                     LIMIT 1",
                    params![car_model, track_name, track_config, filter_mode],
                    |r| Ok((r.get(0)?, r.get(1)?)),
                )
                .optional()
                .ok()
                .flatten()
        };

        let overall = find_best(None);
        let practice = find_best(Some(false));
        let race = find_best(Some(true));

        let _ = guard.conn.execute(
            "INSERT INTO car_track_benchmarks (
                car_model, track_name, track_config,
                best_lap_id, best_lap_ms,
                best_practice_lap_id, best_practice_lap_ms,
                best_race_lap_id, best_race_lap_ms,
                theoretical_best_ms, updated_at_ms
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)
             ON CONFLICT(car_model, track_name, track_config) DO UPDATE SET
                best_lap_id = excluded.best_lap_id,
                best_lap_ms = excluded.best_lap_ms,
                best_practice_lap_id = excluded.best_practice_lap_id,
                best_practice_lap_ms = excluded.best_practice_lap_ms,
                best_race_lap_id = excluded.best_race_lap_id,
                best_race_lap_ms = excluded.best_race_lap_ms,
                theoretical_best_ms = COALESCE(excluded.theoretical_best_ms, car_track_benchmarks.theoretical_best_ms),
                updated_at_ms = excluded.updated_at_ms",
            params![
                car_model.to_lowercase(),
                track_name.to_lowercase(),
                track_config.to_lowercase(),
                overall.map(|x| x.0),
                overall.map(|x| x.1),
                practice.map(|x| x.0),
                practice.map(|x| x.1),
                race.map(|x| x.0),
                race.map(|x| x.1),
                theoretical_best_ms,
                now_ms(),
            ],
        );
    }

    pub fn list_car_track_groups(&self, driver_name: &str) -> Vec<CarTrackGroupSummary> {
        struct RawCarTrackGroupRow {
            car_model: String,
            track_name: String,
            track_config: String,
            total_sessions: usize,
            practice_qualy_sessions: usize,
            race_sessions: usize,
            valid_lap_count: usize,
            best_lap_ms: Option<i32>,
            best_practice_lap_ms: Option<i32>,
            best_race_lap_ms: Option<i32>,
            distinct_setup_count: usize,
            last_driven_at_ms: i64,
            theoretical_best_ms: Option<i32>,
        }

        let raw_groups: Vec<RawCarTrackGroupRow> = {
            let Ok(guard) = self.inner.lock() else {
                return Vec::new();
            };
            let Ok(mut stmt) = guard.conn.prepare(
                "SELECT MAX(s.car_model) AS car_model,
                        MAX(s.track_name) AS track_name,
                        MAX(COALESCE(s.track_config, '')) AS track_config,
                        COUNT(DISTINCT s.id) AS total_sessions,
                        COUNT(DISTINCT CASE WHEN upper(s.session_type) != 'RACE' THEN s.id END) AS practice_sessions,
                        COUNT(DISTINCT CASE WHEN upper(s.session_type) = 'RACE' THEN s.id END) AS race_sessions,
                        SUM(CASE WHEN l.is_valid_for_pace = 1 AND l.lap_time_ms > 0 THEN 1 ELSE 0 END) AS valid_laps,
                        MIN(CASE WHEN l.is_valid_for_pace = 1 AND l.lap_time_ms > 0 THEN l.lap_time_ms END) AS best_lap_ms,
                        MIN(CASE WHEN l.is_valid_for_pace = 1 AND l.lap_time_ms > 0 AND upper(s.session_type) != 'RACE' THEN l.lap_time_ms END) AS best_practice_ms,
                        MIN(CASE WHEN l.is_valid_for_pace = 1 AND l.lap_time_ms > 0 AND upper(s.session_type) = 'RACE' THEN l.lap_time_ms END) AS best_race_ms,
                        COUNT(DISTINCT COALESCE(NULLIF(l.setup_chassis_hash, ''), NULLIF(s.setup_chassis_hash, ''))) AS setup_count,
                        MAX(COALESCE(s.ended_at_ms, s.started_at_ms)) AS last_driven_ms,
                        b.theoretical_best_ms
                 FROM sessions s
                 LEFT JOIN laps l ON l.session_id = s.id
                 LEFT JOIN car_track_benchmarks b
                        ON b.car_model = lower(s.car_model)
                       AND b.track_name = lower(s.track_name)
                       AND b.track_config = lower(COALESCE(s.track_config, ''))
                 WHERE trim(s.car_model) != '' AND trim(s.track_name) != ''
                 GROUP BY lower(s.car_model), lower(s.track_name), lower(COALESCE(s.track_config, ''))
                 ORDER BY last_driven_ms DESC",
            ) else {
                return Vec::new();
            };

            let Ok(rows) = stmt.query_map([], |r| {
                Ok(RawCarTrackGroupRow {
                    car_model: r.get::<_, String>(0)?,
                    track_name: r.get::<_, String>(1)?,
                    track_config: r.get::<_, String>(2)?,
                    total_sessions: r.get::<_, i64>(3)? as usize,
                    practice_qualy_sessions: r.get::<_, i64>(4)? as usize,
                    race_sessions: r.get::<_, i64>(5)? as usize,
                    valid_lap_count: r.get::<_, Option<i64>>(6)?.unwrap_or(0) as usize,
                    best_lap_ms: r.get::<_, Option<i32>>(7)?,
                    best_practice_lap_ms: r.get::<_, Option<i32>>(8)?,
                    best_race_lap_ms: r.get::<_, Option<i32>>(9)?,
                    distinct_setup_count: r.get::<_, i64>(10)? as usize,
                    last_driven_at_ms: r.get::<_, i64>(11)?,
                    theoretical_best_ms: r.get::<_, Option<i32>>(12)?,
                })
            }) else {
                return Vec::new();
            };
            rows.filter_map(Result::ok).collect()
        };

        let mut results = Vec::with_capacity(raw_groups.len());
        for RawCarTrackGroupRow {
            car_model,
            track_name,
            track_config,
            total_sessions,
            practice_qualy_sessions,
            race_sessions,
            valid_lap_count,
            best_lap_ms,
            best_practice_lap_ms,
            best_race_lap_ms,
            distinct_setup_count,
            last_driven_at_ms,
            mut theoretical_best_ms,
        } in raw_groups
        {
            // Backfill persisted theoretical best on the fly if valid laps exist without cached benchmark yet
            if theoretical_best_ms.is_none() && valid_lap_count > 0 {
                self.refresh_car_track_benchmarks(
                    &car_model,
                    &track_name,
                    &track_config,
                    driver_name,
                );
                theoretical_best_ms = self.query_cached_theoretical_ms(
                    &car_model,
                    &track_name,
                    &track_config,
                );
            }

            let (best_lap_id, best_lap_setup_name) =
                self.query_best_lap_id_and_setup(&car_model, &track_name, &track_config);

            let driving_potential_ms = match (best_lap_ms, theoretical_best_ms) {
                (Some(pb), Some(theo)) if pb >= theo => Some(pb - theo),
                _ => None,
            };

            results.push(CarTrackGroupSummary {
                car_model,
                track_name,
                track_config,
                total_sessions,
                practice_qualy_sessions,
                race_sessions,
                valid_lap_count,
                best_lap_id,
                best_lap_ms,
                best_lap_setup_name,
                best_practice_lap_ms,
                best_race_lap_ms,
                theoretical_best_ms,
                driving_potential_ms,
                distinct_setup_count,
                last_driven_at_ms,
            });
        }
        results
    }

    pub fn list_sessions_for_car_track(
        &self,
        car_model: &str,
        track_name: &str,
        track_config: &str,
        session_kind_filter: &str,
        limit: usize,
    ) -> Vec<SessionRecord> {
        let Ok(guard) = self.inner.lock() else {
            return Vec::new();
        };
        query_sessions_locked(
            &guard.conn,
            Some(car_model),
            Some(track_name),
            Some(track_config),
            session_kind_filter,
            limit.clamp(1, 300),
        )
    }

    pub fn get_car_track_overview(
        &self,
        car_model: &str,
        track_name: &str,
        track_config: &str,
        session_kind_filter: &str,
        driver_name: &str,
        active_detected_setup: Option<AcSetupFileInfo>,
    ) -> Result<CarTrackOverview, DomainError> {
        self.refresh_car_track_benchmarks(car_model, track_name, track_config, driver_name);

        let all_groups = self.list_car_track_groups(driver_name);
        let summary = all_groups
            .into_iter()
            .find(|g| {
                g.car_model.eq_ignore_ascii_case(car_model)
                    && g.track_name.eq_ignore_ascii_case(track_name)
                    && g.track_config.eq_ignore_ascii_case(track_config)
            })
            .unwrap_or(CarTrackGroupSummary {
                car_model: car_model.to_string(),
                track_name: track_name.to_string(),
                track_config: track_config.to_string(),
                total_sessions: 0,
                practice_qualy_sessions: 0,
                race_sessions: 0,
                valid_lap_count: 0,
                best_lap_id: None,
                best_lap_ms: None,
                best_lap_setup_name: None,
                best_practice_lap_ms: None,
                best_race_lap_ms: None,
                theoretical_best_ms: None,
                driving_potential_ms: None,
                distinct_setup_count: 0,
                last_driven_at_ms: 0,
            });

        let pinned_base_chassis_hash =
            self.get_pinned_base_setup(car_model, track_name, track_config);
        let sessions = self.list_sessions_for_car_track(
            car_model,
            track_name,
            track_config,
            session_kind_filter,
            200,
        );
        let setup_leaderboard = self.build_setup_leaderboard(
            car_model,
            track_name,
            track_config,
            driver_name,
            pinned_base_chassis_hash.as_deref(),
        );

        Ok(CarTrackOverview {
            summary,
            pinned_base_chassis_hash,
            active_detected_setup,
            sessions,
            setup_leaderboard,
        })
    }

    pub fn set_pinned_base_setup(
        &self,
        car_model: &str,
        track_name: &str,
        track_config: &str,
        chassis_hash: Option<&str>,
    ) -> Result<(), DomainError> {
        let guard = self
            .inner
            .lock()
            .map_err(|_| DomainError::Storage("Base de datos ocupada.".into()))?;
        let clean_hash = chassis_hash.map(str::trim).filter(|s| !s.is_empty());
        guard
            .conn
            .execute(
                "INSERT INTO car_track_benchmarks (
                    car_model, track_name, track_config, pinned_base_chassis_hash, updated_at_ms
                 ) VALUES (?1, ?2, ?3, ?4, ?5)
                 ON CONFLICT(car_model, track_name, track_config) DO UPDATE SET
                    pinned_base_chassis_hash = excluded.pinned_base_chassis_hash,
                    updated_at_ms = excluded.updated_at_ms",
                params![
                    car_model.to_lowercase(),
                    track_name.to_lowercase(),
                    track_config.to_lowercase(),
                    clean_hash,
                    now_ms(),
                ],
            )
            .map_err(|e| DomainError::Storage(format!("Error fijando setup base: {e}")))?;
        Ok(())
    }

    pub fn assign_session_setup_override(
        &self,
        session_id: i64,
        setup: &ResolvedActiveSetup,
    ) -> Result<(), DomainError> {
        let guard = self
            .inner
            .lock()
            .map_err(|_| DomainError::Storage("Base de datos ocupada.".into()))?;
        let car_model: String = guard
            .conn
            .query_row(
                "SELECT car_model FROM sessions WHERE id = ?1",
                [session_id],
                |r| r.get(0),
            )
            .optional()
            .map_err(|e| DomainError::Storage(e.to_string()))?
            .unwrap_or_default();

        if !car_model.is_empty() {
            save_setup_snapshot_locked(&guard.conn, &car_model, setup, now_ms());
        }

        guard
            .conn
            .execute(
                "UPDATE sessions
                 SET setup_name = ?1, setup_chassis_hash = ?2, setup_trim_hash = ?3, setup_source = ?4
                 WHERE id = ?5",
                params![
                    setup.setup_name,
                    setup.chassis_hash,
                    setup.trim_hash,
                    setup.source.as_str(),
                    session_id
                ],
            )
            .map_err(|e| DomainError::Storage(e.to_string()))?;

        guard
            .conn
            .execute(
                "UPDATE laps
                 SET setup_name = ?1, setup_chassis_hash = ?2, setup_trim_hash = ?3
                 WHERE session_id = ?4",
                params![
                    setup.setup_name,
                    setup.chassis_hash,
                    setup.trim_hash,
                    session_id
                ],
            )
            .map_err(|e| DomainError::Storage(e.to_string()))?;
        Ok(())
    }

    pub fn get_setup_snapshot_params(
        &self,
        chassis_hash: &str,
    ) -> Option<(String, BTreeMap<String, String>)> {
        let guard = self.inner.lock().ok()?;
        let row: Option<(String, String)> = guard
            .conn
            .query_row(
                "SELECT setup_name, params_json
                 FROM setup_snapshots
                 WHERE chassis_hash = ?1
                 ORDER BY captured_at_ms DESC
                 LIMIT 1",
                [chassis_hash],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()
            .ok()
            .flatten();

        if let Some((name, json)) = row {
            if let Ok(params) = serde_json::from_str::<BTreeMap<String, String>>(&json) {
                if !params.is_empty() {
                    return Some((name, params));
                }
            }
        }

        // Also check imported .fdalap references if hash came from a shared reference lap
        let ref_row: Option<(String, String)> = guard
            .conn
            .query_row(
                "SELECT setup_name, setup_params_json
                 FROM reference_laps
                 WHERE setup_hash = ?1
                 LIMIT 1",
                [chassis_hash],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()
            .ok()
            .flatten();

        let (name, json) = ref_row?;
        let params: BTreeMap<String, String> = serde_json::from_str(&json).ok()?;
        (!params.is_empty()).then_some((name, params))
    }

    fn get_pinned_base_setup(
        &self,
        car_model: &str,
        track_name: &str,
        track_config: &str,
    ) -> Option<String> {
        let guard = self.inner.lock().ok()?;
        guard
            .conn
            .query_row(
                "SELECT pinned_base_chassis_hash
                 FROM car_track_benchmarks
                 WHERE car_model = lower(?1) AND track_name = lower(?2) AND track_config = lower(?3)",
                params![car_model, track_name, track_config],
                |r| r.get::<_, Option<String>>(0),
            )
            .optional()
            .ok()
            .flatten()
            .flatten()
    }

    fn query_cached_theoretical_ms(
        &self,
        car_model: &str,
        track_name: &str,
        track_config: &str,
    ) -> Option<i32> {
        let guard = self.inner.lock().ok()?;
        guard
            .conn
            .query_row(
                "SELECT theoretical_best_ms
                 FROM car_track_benchmarks
                 WHERE car_model = lower(?1) AND track_name = lower(?2) AND track_config = lower(?3)",
                params![car_model, track_name, track_config],
                |r| r.get::<_, Option<i32>>(0),
            )
            .optional()
            .ok()
            .flatten()
            .flatten()
    }

    fn query_best_lap_id_and_setup(
        &self,
        car_model: &str,
        track_name: &str,
        track_config: &str,
    ) -> (Option<i64>, Option<String>) {
        let Ok(guard) = self.inner.lock() else {
            return (None, None);
        };
        guard
            .conn
            .query_row(
                "SELECT l.id, COALESCE(l.setup_name, s.setup_name)
                 FROM laps l
                 INNER JOIN sessions s ON s.id = l.session_id
                 WHERE lower(s.car_model) = lower(?1)
                   AND lower(s.track_name) = lower(?2)
                   AND lower(COALESCE(s.track_config, '')) = lower(?3)
                   AND l.is_valid_for_pace = 1
                   AND l.lap_time_ms > 0
                 ORDER BY l.lap_time_ms ASC
                 LIMIT 1",
                params![car_model, track_name, track_config],
                |r| Ok((Some(r.get::<_, i64>(0)?), r.get::<_, Option<String>>(1)?)),
            )
            .optional()
            .ok()
            .flatten()
            .unwrap_or((None, None))
    }

    fn build_setup_leaderboard(
        &self,
        car_model: &str,
        track_name: &str,
        track_config: &str,
        driver_name: &str,
        pinned_base_hash: Option<&str>,
    ) -> Vec<SetupPerformanceEntry> {
        let traced_laps: Vec<(StoredLapRecord, Vec<TraceSample>, String)> = {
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
                 LIMIT 120"
            );
            let Ok(mut stmt) = guard.conn.prepare(&sql) else {
                return Vec::new();
            };
            let Ok(rows) = stmt.query_map(
                params![car_model, track_name, track_config],
                |r| map_stored_lap_with_trace_row(r, driver_name),
            ) else {
                return Vec::new();
            };

            let mut list = Vec::new();
            for item in rows.filter_map(Result::ok) {
                let Ok(trace) = serde_json::from_str::<Vec<TraceSample>>(&item.1) else {
                    continue;
                };
                let src_kind: String = item
                    .0
                    .setup_chassis_hash
                    .as_deref()
                    .and_then(|ch| {
                        guard
                            .conn
                            .query_row(
                                "SELECT source_kind FROM setup_snapshots WHERE chassis_hash = ?1 LIMIT 1",
                                [ch],
                                |r| r.get(0),
                            )
                            .optional()
                            .ok()
                            .flatten()
                    })
                    .unwrap_or_else(|| "UNVERIFIED".to_string());
                list.push((item.0, trace, src_kind));
            }
            list
        };

        if traced_laps.is_empty() {
            return Vec::new();
        }

        let mut buckets: HashMap<String, Vec<(StoredLapRecord, Vec<TraceSample>, String)>> =
            HashMap::new();
        for row in traced_laps {
            let key = row
                .0
                .setup_chassis_hash
                .clone()
                .filter(|s| !s.trim().is_empty())
                .unwrap_or_else(|| "unverified".to_string());
            buckets.entry(key).or_default().push(row);
        }

        struct RawEntry {
            chassis_hash: String,
            trim_hash: String,
            setup_name: String,
            source_kind: String,
            is_pinned_base: bool,
            valid_lap_count: usize,
            best_lap_id: i64,
            best_lap_ms: i32,
            top5_avg_lap_ms: Option<i32>,
            theoretical_best_ms: Option<i32>,
            avg_fuel_per_lap_liters: Option<f32>,
            avg_road_temp_c: Option<f32>,
            primary_compound: String,
        }

        let mut raw_entries = Vec::with_capacity(buckets.len());
        for (hash_key, mut group) in buckets {
            group.sort_by_key(|(rec, _, _)| rec.lap_time_ms);
            let best_rec = &group[0].0;
            let source_kind = group[0].2.clone();
            let setup_name = best_rec
                .setup_name
                .clone()
                .filter(|s| !s.trim().is_empty())
                .unwrap_or_else(|| "Sin setup registrado".to_string());
            let trim_hash = best_rec.setup_trim_hash.clone().unwrap_or_default();

            let top_n: Vec<i32> = group.iter().take(5).map(|(r, _, _)| r.lap_time_ms).collect();
            let top5_avg_lap_ms = (!top_n.is_empty()).then(|| {
                let sum: i64 = top_n.iter().map(|&v| i64::from(v)).sum();
                (sum / top_n.len() as i64) as i32
            });

            let fuel_vals: Vec<f32> = group
                .iter()
                .filter_map(|(r, _, _)| r.fuel_used_liters)
                .filter(|&f| f > 0.05)
                .collect();
            let avg_fuel_per_lap_liters = (!fuel_vals.is_empty()).then(|| {
                let avg = fuel_vals.iter().sum::<f32>() / fuel_vals.len() as f32;
                (avg * 100.0).round() / 100.0
            });

            let temp_vals: Vec<f32> = group
                .iter()
                .filter_map(|(r, _, _)| r.road_temp_c)
                .collect();
            let avg_road_temp_c = (!temp_vals.is_empty()).then(|| {
                let avg = temp_vals.iter().sum::<f32>() / temp_vals.len() as f32;
                (avg * 10.0).round() / 10.0
            });

            let pairs_for_theo: Vec<(StoredLapRecord, Vec<TraceSample>)> = group
                .iter()
                .take(20)
                .map(|(r, t, _)| (r.clone(), t.clone()))
                .collect();
            let theoretical_best_ms =
                synthesize_theoretical_best(&pairs_for_theo).map(|t| t.theoretical_lap_ms);

            let is_pinned_base =
                pinned_base_hash.is_some_and(|p| !hash_key.is_empty() && p == hash_key);

            raw_entries.push(RawEntry {
                chassis_hash: hash_key,
                trim_hash,
                setup_name,
                source_kind,
                is_pinned_base,
                valid_lap_count: group.len(),
                best_lap_id: best_rec.id,
                best_lap_ms: best_rec.lap_time_ms,
                top5_avg_lap_ms,
                theoretical_best_ms,
                avg_fuel_per_lap_liters,
                avg_road_temp_c,
                primary_compound: best_rec.tyre_compound.clone(),
            });
        }

        raw_entries.sort_by_key(|e| e.best_lap_ms);

        // Reference setup is either the pinned FDA Base Setup or the fastest setup (#1)
        let ref_idx = raw_entries
            .iter()
            .position(|e| e.is_pinned_base)
            .unwrap_or(0);
        let ref_best_ms = raw_entries[ref_idx].best_lap_ms;
        let ref_top5_ms = raw_entries[ref_idx].top5_avg_lap_ms;

        raw_entries
            .into_iter()
            .map(|e| SetupPerformanceEntry {
                delta_vs_reference_setup_ms: e.best_lap_ms - ref_best_ms,
                pace_delta_vs_reference_ms: match (e.top5_avg_lap_ms, ref_top5_ms) {
                    (Some(cur), Some(base)) => Some(cur - base),
                    _ => None,
                },
                chassis_hash: e.chassis_hash,
                trim_hash: e.trim_hash,
                setup_name: e.setup_name,
                source_kind: e.source_kind,
                is_pinned_base: e.is_pinned_base,
                valid_lap_count: e.valid_lap_count,
                best_lap_id: e.best_lap_id,
                best_lap_ms: e.best_lap_ms,
                top5_avg_lap_ms: e.top5_avg_lap_ms,
                theoretical_best_ms: e.theoretical_best_ms,
                avg_fuel_per_lap_liters: e.avg_fuel_per_lap_liters,
                avg_road_temp_c: e.avg_road_temp_c,
                primary_compound: e.primary_compound,
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::models::{LapSummary, SetupSourceKind};
    use crate::storage::session_store::{LapRecordContext, SessionStartContext};
    use std::collections::BTreeMap;
    use std::fs;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn make_simple_trace(lap_ms: i32) -> Vec<TraceSample> {
        let track_len = 1000.0_f32;
        (0..=100)
            .map(|i| {
                let frac = i as f32 / 100.0;
                TraceSample {
                    distance_m: frac * track_len,
                    normalized_pos: frac,
                    lap_time_ms: (frac * lap_ms as f32).round() as i32,
                    speed_kmh: 180.0,
                    gas: 1.0,
                    brake: 0.0,
                    steer_angle: 0.0,
                    acc_g_lat: 0.1,
                    acc_g_lon: 0.1,
                    slip_front: 0.02,
                    slip_rear: 0.02,
                    pos_x: frac * track_len,
                    pos_y: 0.0,
                    pos_z: 0.0,
                    gear: 4,
                }
            })
            .collect()
    }

    #[test]
    fn groups_practice_and_race_sessions_by_car_track_and_computes_setup_value_leaderboard() {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let db_path = std::env::temp_dir().join(format!("fda_hub_test_{nanos}.db"));
        let store = SessionStore::open(&db_path).unwrap();

        let setup_base = ResolvedActiveSetup {
            setup_name: "fixed_base".into(),
            source: SetupSourceKind::SavedFile,
            chassis_hash: "hash_chassis_base".into(),
            trim_hash: "hash_trim_base".into(),
            matched_file_path: None,
            parameters: BTreeMap::from([("WING_1".into(), "7".into())]),
        };
        let setup_fast = ResolvedActiveSetup {
            setup_name: "low_drag_v2".into(),
            source: SetupSourceKind::SavedFile,
            chassis_hash: "hash_chassis_fast".into(),
            trim_hash: "hash_trim_fast".into(),
            matched_file_path: None,
            parameters: BTreeMap::from([("WING_1".into(), "4".into())]),
        };

        // Session 1: Practice with setup_base (91.2s)
        let s1 = store
            .start_session_with_context(&SessionStartContext {
                simulator_name: "AC1",
                car_model: "rss_gtm_macca_72_evo_v8",
                track_name: "ks_nurburgring",
                track_config: "layout_gp_gt",
                session_type: "PRACTICE",
                driver_name: "RIGNU",
                air_temp_c: Some(21.0),
                road_temp_c: Some(29.0),
                surface_grip: Some(0.98),
                setup: Some(&setup_base),
            })
            .unwrap();
        let l1 = store
            .record_lap_with_context(
                &LapSummary {
                    lap_number: 1,
                    lap_time_ms: 91_200,
                    fuel_start_liters: 40.0,
                    fuel_end_liters: 37.2,
                    fuel_used_liters: Some(2.8),
                    is_valid_for_fuel: true,
                    is_valid_for_pace: true,
                    is_in_lap: false,
                    is_out_lap: false,
                    tyre_compound: "Medium".into(),
                    avg_wear_pct: None,
                    recorded_at_ms: 1000,
                    ..Default::default()
                },
                &LapRecordContext {
                    road_temp_c: Some(29.0),
                    setup: Some(&setup_base),
                    ..Default::default()
                },
            )
            .unwrap();
        store.record_lap_trace(l1, s1, 1000.0, &make_simple_trace(91_200));

        // Session 2: Race with setup_fast (90.5s -> -700ms faster than setup_base!)
        let s2 = store
            .start_session_with_context(&SessionStartContext {
                simulator_name: "AC1",
                car_model: "rss_gtm_macca_72_evo_v8",
                track_name: "ks_nurburgring",
                track_config: "layout_gp_gt",
                session_type: "RACE",
                driver_name: "RIGNU",
                air_temp_c: Some(22.0),
                road_temp_c: Some(31.0),
                surface_grip: Some(0.99),
                setup: Some(&setup_fast),
            })
            .unwrap();
        let l2 = store
            .record_lap_with_context(
                &LapSummary {
                    lap_number: 1,
                    lap_time_ms: 90_500,
                    fuel_start_liters: 60.0,
                    fuel_end_liters: 57.3,
                    fuel_used_liters: Some(2.7),
                    is_valid_for_fuel: true,
                    is_valid_for_pace: true,
                    is_in_lap: false,
                    is_out_lap: false,
                    tyre_compound: "Medium".into(),
                    avg_wear_pct: None,
                    recorded_at_ms: 2000,
                    ..Default::default()
                },
                &LapRecordContext {
                    road_temp_c: Some(31.0),
                    setup: Some(&setup_fast),
                    ..Default::default()
                },
            )
            .unwrap();
        store.record_lap_trace(l2, s2, 1000.0, &make_simple_trace(90_500));

        // Pin `setup_base` as official FDA baseline so `setup_fast` shows `-700 ms` gain!
        store
            .set_pinned_base_setup(
                "rss_gtm_macca_72_evo_v8",
                "ks_nurburgring",
                "layout_gp_gt",
                Some("hash_chassis_base"),
            )
            .unwrap();

        let overview = store
            .get_car_track_overview(
                "rss_gtm_macca_72_evo_v8",
                "ks_nurburgring",
                "layout_gp_gt",
                "ALL",
                "RIGNU",
                None,
            )
            .unwrap();

        assert_eq!(overview.summary.total_sessions, 2);
        assert_eq!(overview.summary.practice_qualy_sessions, 1);
        assert_eq!(overview.summary.race_sessions, 1);
        assert_eq!(overview.summary.best_lap_ms, Some(90_500));
        assert_eq!(overview.summary.best_practice_lap_ms, Some(91_200));
        assert_eq!(overview.summary.best_race_lap_ms, Some(90_500));
        assert!(overview.summary.theoretical_best_ms.is_some());
        assert_eq!(overview.setup_leaderboard.len(), 2);

        let fast_entry = &overview.setup_leaderboard[0];
        assert_eq!(fast_entry.setup_name, "low_drag_v2");
        assert_eq!(fast_entry.delta_vs_reference_setup_ms, -700);

        let base_entry = &overview.setup_leaderboard[1];
        assert!(base_entry.is_pinned_base);
        assert_eq!(base_entry.delta_vs_reference_setup_ms, 0);

        // Practice-only filter returns 1 session
        let practice_only = store.list_sessions_for_car_track(
            "rss_gtm_macca_72_evo_v8",
            "ks_nurburgring",
            "layout_gp_gt",
            "PRACTICE",
            50,
        );
        assert_eq!(practice_only.len(), 1);
        assert_eq!(practice_only[0].session_type, "PRACTICE");

        drop(store);
        let _ = fs::remove_file(&db_path);
        let _ = fs::remove_file(db_path.with_extension("db-wal"));
        let _ = fs::remove_file(db_path.with_extension("db-shm"));
    }
}
