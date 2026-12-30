//! Fuel consumption tracker with outlier rejection and adaptive sample-size safety margin.

use std::collections::VecDeque;

use crate::core::models::{DataQuality, FuelMetrics};

const MAX_FUEL_SAMPLES: usize = 100;
const MIN_VALID_CONSUMPTION_L: f32 = 0.05;
const MAX_VALID_CONSUMPTION_L: f32 = 25.0;

fn round_to(value: f32, decimals: i32) -> f32 {
    let factor = 10_f32.powi(decimals);
    (value * factor).round() / factor
}

fn median_of_deque(values: &VecDeque<f32>) -> Option<f32> {
    if values.is_empty() {
        return None;
    }
    let mut sorted: Vec<f32> = values.iter().copied().collect();
    sorted.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    let mid = sorted.len() / 2;
    if sorted.len() % 2 == 1 {
        Some(sorted[mid])
    } else {
        Some((sorted[mid - 1] + sorted[mid]) * 0.5)
    }
}

pub struct FuelConsumptionTracker {
    recent_window: usize,
    max_samples: usize,
    samples: VecDeque<f32>,
}

impl Default for FuelConsumptionTracker {
    fn default() -> Self {
        Self::new(3, MAX_FUEL_SAMPLES)
    }
}

impl FuelConsumptionTracker {
    pub fn new(recent_window: usize, max_samples: usize) -> Self {
        Self {
            recent_window,
            max_samples,
            samples: VecDeque::with_capacity(max_samples),
        }
    }

    pub fn reset(&mut self) {
        self.samples.clear();
    }

    pub fn record_lap_burn(
        &mut self,
        fuel_start_liters: f32,
        fuel_end_liters: f32,
        is_valid_flying_lap: bool,
    ) -> Option<f32> {
        let fuel_used = fuel_start_liters - fuel_end_liters;
        if !(MIN_VALID_CONSUMPTION_L..=MAX_VALID_CONSUMPTION_L).contains(&fuel_used) {
            return None;
        }
        let rounded = round_to(fuel_used, 4);
        if !is_valid_flying_lap {
            return None;
        }

        // Statistical outlier filter once we have >= 4 clean flying laps (e.g., spin / off-track coasting)
        if self.samples.len() >= 4 {
            if let Some(med) = median_of_deque(&self.samples) {
                if med > 0.1 && (rounded < med * 0.55 || rounded > med * 1.65) {
                    return Some(rounded);
                }
            }
        }

        if self.samples.len() >= self.max_samples {
            self.samples.pop_front();
        }
        self.samples.push_back(rounded);
        Some(rounded)
    }

    pub fn compute_metrics(
        &self,
        current_fuel_liters: Option<f32>,
        max_fuel_liters: Option<f32>,
        baseline_fuel_per_lap: Option<f32>,
    ) -> FuelMetrics {
        let current = current_fuel_liters.map(|v| round_to(v, 2));
        let max_fuel = max_fuel_liters.map(|v| round_to(v, 2));

        if !self.samples.is_empty() {
            let count = self.samples.len();
            let avg_burn: f32 = self.samples.iter().copied().sum::<f32>() / count as f32;
            let start = count.saturating_sub(self.recent_window);
            let recent_count = count - start;
            let recent_burn: f32 =
                self.samples.iter().skip(start).copied().sum::<f32>() / recent_count as f32;

            // Adaptive uncertainty margin: wider early in stint, tighter once >= 6 clean laps converge
            let conservative = if count <= 2 {
                avg_burn.max(recent_burn) * 1.03
            } else if count <= 5 {
                let variance = self
                    .samples
                    .iter()
                    .map(|&v| {
                        let d = v - avg_burn;
                        d * d
                    })
                    .sum::<f32>()
                    / count as f32;
                let std_dev = variance.sqrt();
                (avg_burn + 0.5 * std_dev).max(recent_burn)
            } else {
                avg_burn.max(recent_burn)
            };

            return FuelMetrics {
                current_fuel_liters: current,
                max_fuel_liters: max_fuel,
                avg_per_lap_liters: Some(round_to(avg_burn, 3)),
                recent_per_lap_liters: Some(round_to(recent_burn, 3)),
                conservative_per_lap_liters: Some(round_to(conservative, 3)),
                sample_laps_count: count,
                quality: DataQuality::Derived,
            };
        }

        if let Some(base) = baseline_fuel_per_lap.filter(|&v| v > 0.0) {
            let r = round_to(base, 3);
            return FuelMetrics {
                current_fuel_liters: current,
                max_fuel_liters: max_fuel,
                avg_per_lap_liters: Some(r),
                recent_per_lap_liters: Some(r),
                conservative_per_lap_liters: Some(r),
                sample_laps_count: 0,
                quality: DataQuality::ManualProfile,
            };
        }

        FuelMetrics {
            current_fuel_liters: current,
            max_fuel_liters: max_fuel,
            ..Default::default()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn adaptive_conservative_burn_tightens_as_samples_converge() {
        let mut tracker = FuelConsumptionTracker::default();
        tracker.record_lap_burn(50.0, 47.5, true);
        let early = tracker.compute_metrics(Some(47.5), Some(100.0), None);
        // 1 sample of 2.50 L -> 3% uncertainty buffer = 2.575 L
        assert_eq!(early.avg_per_lap_liters, Some(2.5));
        assert_eq!(early.conservative_per_lap_liters, Some(2.575));

        for _ in 0..5 {
            tracker.record_lap_burn(50.0, 47.5, true);
        }
        let converged = tracker.compute_metrics(Some(35.0), Some(100.0), None);
        assert_eq!(converged.sample_laps_count, 6);
        assert_eq!(converged.conservative_per_lap_liters, Some(2.5));
    }

    #[test]
    fn rejects_extreme_outlier_from_corrupting_converged_average() {
        let mut tracker = FuelConsumptionTracker::default();
        for _ in 0..4 {
            tracker.record_lap_burn(40.0, 37.5, true);
        }
        // Extreme off-track coasting lap burning only 0.9 L (< 55% of 2.5 L median)
        let recorded = tracker.record_lap_burn(30.0, 29.1, true);
        assert_eq!(recorded, Some(0.9));
        let metrics = tracker.compute_metrics(Some(29.1), Some(100.0), None);
        assert_eq!(metrics.sample_laps_count, 4);
        assert_eq!(metrics.avg_per_lap_liters, Some(2.5));
    }
}
