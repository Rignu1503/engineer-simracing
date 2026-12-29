//! Fuel consumption tracker rejecting refueling spikes and anomalous lap deltas.

use std::collections::VecDeque;

use crate::core::models::{DataQuality, FuelMetrics};

const MAX_FUEL_SAMPLES: usize = 100;
const MIN_VALID_CONSUMPTION_L: f32 = 0.05;
const MAX_VALID_CONSUMPTION_L: f32 = 25.0;

fn round_to(value: f32, decimals: i32) -> f32 {
    let factor = 10_f32.powi(decimals);
    (value * factor).round() / factor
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
        is_valid: bool,
    ) -> Option<f32> {
        if !is_valid {
            return None;
        }
        let fuel_used = fuel_start_liters - fuel_end_liters;
        if !(MIN_VALID_CONSUMPTION_L..=MAX_VALID_CONSUMPTION_L).contains(&fuel_used) {
            return None;
        }
        let rounded = round_to(fuel_used, 4);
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
            let conservative = avg_burn.max(recent_burn);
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
