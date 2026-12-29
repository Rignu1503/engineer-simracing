//! Lap tracker storing clean flying laps in a bounded buffer and computing rolling pace.

use std::collections::VecDeque;

use crate::core::models::{LapSummary, PaceAnalysis, PaceTrend};

const MAX_TRACKED_LAPS: usize = 200;
const MIN_VALID_LAP_MS: i32 = 10_000;
const DEGRADING_DELTA_MS: f64 = 400.0;
const IMPROVING_DELTA_MS: f64 = -250.0;

pub struct LapTracker {
    rolling_window: usize,
    max_laps: usize,
    laps: VecDeque<LapSummary>,
    clean_lap_times_ms: VecDeque<i32>,
    best_lap_ms: Option<i32>,
}

impl Default for LapTracker {
    fn default() -> Self {
        Self::new(5, MAX_TRACKED_LAPS)
    }
}

impl LapTracker {
    pub fn new(rolling_window: usize, max_laps: usize) -> Self {
        Self {
            rolling_window,
            max_laps,
            laps: VecDeque::with_capacity(max_laps),
            clean_lap_times_ms: VecDeque::with_capacity(max_laps),
            best_lap_ms: None,
        }
    }

    pub fn reset(&mut self) {
        self.laps.clear();
        self.clean_lap_times_ms.clear();
        self.best_lap_ms = None;
    }

    pub fn record_lap(&mut self, summary: LapSummary) {
        if summary.is_valid_for_pace && summary.lap_time_ms >= MIN_VALID_LAP_MS {
            if self.clean_lap_times_ms.len() >= self.max_laps {
                self.clean_lap_times_ms.pop_front();
            }
            self.clean_lap_times_ms.push_back(summary.lap_time_ms);
            self.best_lap_ms = Some(
                self.best_lap_ms
                    .map_or(summary.lap_time_ms, |b| b.min(summary.lap_time_ms)),
            );
        }
        if self.laps.len() >= self.max_laps {
            self.laps.pop_front();
        }
        self.laps.push_back(summary);
    }

    pub fn get_reference_lap_ms(&self) -> Option<i32> {
        if self.clean_lap_times_ms.is_empty() {
            return self.best_lap_ms;
        }
        let len = self.clean_lap_times_ms.len();
        let start = len.saturating_sub(self.rolling_window);
        let slice = self.clean_lap_times_ms.iter().skip(start);
        let (sum, count) = slice.fold((0_i64, 0_i64), |(acc, n), &v| (acc + i64::from(v), n + 1));
        if count > 0 {
            Some((sum / count) as i32)
        } else {
            self.best_lap_ms
        }
    }

    pub fn analyze_pace(&self) -> PaceAnalysis {
        let count = self.clean_lap_times_ms.len();
        if count == 0 {
            return PaceAnalysis::default();
        }
        let last_lap = *self.clean_lap_times_ms.back().unwrap_or(&0);
        let best_lap = self.best_lap_ms.unwrap_or(last_lap);
        let start = count.saturating_sub(self.rolling_window);
        let (sum, n) = self
            .clean_lap_times_ms
            .iter()
            .skip(start)
            .fold((0_f64, 0_f64), |(acc, c), &v| (acc + f64::from(v), c + 1.0));
        let rolling_avg = sum / n;
        let delta_vs_rolling = f64::from(last_lap) - rolling_avg;
        let delta_vs_best = f64::from(last_lap - best_lap);

        let trend = if count < 3 {
            PaceTrend::InsufficientData
        } else if delta_vs_rolling <= IMPROVING_DELTA_MS {
            PaceTrend::Improving
        } else if delta_vs_rolling >= DEGRADING_DELTA_MS {
            PaceTrend::Degrading
        } else {
            PaceTrend::Stable
        };

        PaceAnalysis {
            last_lap_ms: Some(last_lap),
            best_lap_ms: Some(best_lap),
            rolling_avg_ms: Some((rolling_avg * 10.0).round() / 10.0),
            delta_vs_rolling_ms: Some((delta_vs_rolling * 10.0).round() / 10.0),
            delta_vs_best_ms: Some((delta_vs_best * 10.0).round() / 10.0),
            sample_laps_count: count,
            trend,
        }
    }
}
