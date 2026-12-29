//! Explicit telemetry replay adapter strictly for testing and demos (source_mode=REPLAY).

use std::f32::consts::TAU;

use crate::core::models::{
    now_ms, DataQuality, EnvironmentTelemetry, RaceFlag, SessionType, SimStatus,
    SimulatorCapabilitiesSnapshot, SourceMode, TelemetryFrame, TyreTelemetry, WheelQuad,
};
use crate::simulators::base::SimulatorAdapter;

fn round_to(value: f32, decimals: i32) -> f32 {
    let factor = 10_f32.powi(decimals);
    (value * factor).round() / factor
}

pub struct TelemetryReplayAdapter {
    connected: bool,
    packet_id: i32,
    ticks_per_lap: i32,
    total_laps: i32,
    fuel: f32,
    max_fuel: f32,
    completed_laps: i32,
    best_lap_ms: i32,
    last_lap_ms: i32,
    wear: [f32; 4],
}

impl Default for TelemetryReplayAdapter {
    fn default() -> Self {
        Self::new(120, 20)
    }
}

impl TelemetryReplayAdapter {
    pub fn new(ticks_per_lap: i32, total_laps: i32) -> Self {
        Self {
            connected: false,
            packet_id: 0,
            ticks_per_lap,
            total_laps,
            fuel: 34.5,
            max_fuel: 100.0,
            completed_laps: 0,
            best_lap_ms: 0,
            last_lap_ms: 0,
            wear: [100.0, 100.0, 100.0, 100.0],
        }
    }

    pub fn reset(&mut self) {
        self.packet_id = 0;
        self.fuel = 34.5;
        self.completed_laps = 0;
        self.best_lap_ms = 0;
        self.last_lap_ms = 0;
        self.wear = [100.0, 100.0, 100.0, 100.0];
    }
}

const REPLAY_TRACK_LENGTH_M: f32 = 4800.0;

#[derive(Clone, Copy)]
struct ReplayCorner {
    center: f32,
    width: f32,
    min_speed: f32,
    dir: f32,
}

const REPLAY_CORNERS: [ReplayCorner; 6] = [
    ReplayCorner { center: 0.14, width: 0.045, min_speed: 82.0, dir: 1.0 },
    ReplayCorner { center: 0.29, width: 0.055, min_speed: 128.0, dir: 1.0 },
    ReplayCorner { center: 0.46, width: 0.042, min_speed: 96.0, dir: -1.0 },
    ReplayCorner { center: 0.62, width: 0.050, min_speed: 112.0, dir: 1.0 },
    ReplayCorner { center: 0.77, width: 0.048, min_speed: 145.0, dir: -1.0 },
    ReplayCorner { center: 0.91, width: 0.055, min_speed: 118.0, dir: 1.0 },
];

fn replay_track_xyz(spline: f32) -> (f32, f32, f32) {
    let theta = spline * TAU;
    let r = 680.0 + 180.0 * (2.0 * theta).cos() + 95.0 * (3.0 * theta + 0.5).sin();
    let x = r * theta.cos();
    let y = 14.0 * theta.sin() + 5.5 * (2.0 * theta + 0.4).cos();
    let z = 0.68 * r * theta.sin() + 70.0 * (4.0 * theta).sin();
    (x, y, z)
}

impl SimulatorAdapter for TelemetryReplayAdapter {
    fn name(&self) -> &'static str {
        "FDA Replay (Grabado)"
    }

    fn source_mode(&self) -> SourceMode {
        SourceMode::Replay
    }

    fn capabilities(&self) -> SimulatorCapabilitiesSnapshot {
        SimulatorCapabilitiesSnapshot {
            simulator_name: self.name().to_string(),
            supports_live_telemetry: false,
            supports_tyre_temps: true,
            supports_tyre_wear: true,
            supports_compound_list: true,
            supports_pitstop_write: false,
            pitstop_limitation_note: "Modo Replay de demostración/pruebas (no es telemetría real de Assetto Corsa). Operación de pit stops en Modo Asistido Seguro.".to_string(),
        }
    }

    fn connect(&mut self) -> bool {
        self.connected = true;
        true
    }

    fn disconnect(&mut self) {
        self.connected = false;
    }

    fn is_connected(&self) -> bool {
        self.connected
    }

    fn read_frame(&mut self) -> Option<TelemetryFrame> {
        if !self.connected {
            return None;
        }
        self.packet_id += 1;
        let lap_tick = self.packet_id % self.ticks_per_lap;
        let spline_pos = lap_tick as f32 / self.ticks_per_lap as f32;

        let lap_time_ms =
            (108_400.0 + 450.0 * (self.completed_laps as f32 * 0.9).sin() + self.completed_laps as f32 * 45.0)
                as i32;
        if lap_tick == 0 && self.packet_id > 0 {
            self.completed_laps = (self.completed_laps + 1).min(self.total_laps);
            self.last_lap_ms = lap_time_ms;
            if self.best_lap_ms == 0 || lap_time_ms < self.best_lap_ms {
                self.best_lap_ms = lap_time_ms;
            }
        }

        self.fuel = (self.fuel - (2.65 / self.ticks_per_lap as f32)).max(0.0);
        let rates = [0.018_f32, 0.015, 0.012, 0.011];
        for (w, r) in self.wear.iter_mut().zip(rates) {
            *w = (*w - r).max(45.0);
        }

        let lap_bias = ((self.completed_laps % 3) as f32) - 1.0; // varies braking/line slightly per lap
        let mut speed = 264.0_f32;
        let mut gas = 1.0_f32;
        let mut brake = 0.0_f32;
        let mut steer_angle = 0.0_f32;
        let mut g_lat = 0.0_f32;
        let mut g_lon = 0.15_f32;
        let mut slip_f = 0.04_f32;
        let mut slip_r = 0.03_f32;

        for corner in REPLAY_CORNERS {
            let shifted_center = corner.center + 0.002 * lap_bias;
            let dist = spline_pos - shifted_center;
            let abs_d = dist.abs();
            if abs_d < corner.width * 1.45 {
                let norm = (dist / corner.width).clamp(-1.45, 1.45);
                let dip = (-norm * norm * 2.1).exp();
                let target_v = 264.0 - (264.0 - (corner.min_speed - 2.5 * lap_bias)) * dip;
                if target_v < speed {
                    speed = target_v;
                }
                if norm < -0.25 && norm > -1.25 {
                    brake = brake.max((0.92 * (1.0 - (norm + 0.65).abs())).clamp(0.0, 0.96));
                    gas = 0.0;
                    g_lon = -1.45 * brake;
                } else if (-0.25..=0.35).contains(&norm) {
                    gas = 0.25;
                    brake = 0.12 * (0.35 - norm).max(0.0);
                    g_lon = -0.2;
                }
                steer_angle = corner.dir * 0.58 * dip;
                g_lat = corner.dir * 1.65 * dip;
                if corner.center == 0.46 || corner.center == 0.62 {
                    slip_f = 0.18 + 0.24 * dip + 0.06 * lap_bias.max(0.0);
                    slip_r = 0.09 + 0.11 * dip;
                } else if corner.center == 0.77 {
                    slip_f = 0.08 + 0.09 * dip;
                    slip_r = 0.16 + 0.22 * dip;
                } else {
                    slip_f = 0.09 + 0.13 * dip;
                    slip_r = 0.09 + 0.12 * dip;
                }
            }
        }

        let (base_x, base_y, base_z) = replay_track_xyz(spline_pos);
        let lat_offset = lap_bias * 2.2 * steer_angle.abs();
        let pos_x = base_x + lat_offset;
        let pos_y = base_y;
        let pos_z = base_z - lat_offset * 0.6;

        let gear = (((speed - 55.0) / 36.0) as i32).clamp(2, 6);
        let rpms = (4900.0 + ((speed % 36.0) / 36.0) * 3200.0) as i32;

        let temp_base = 82.0 + 4.5 * (self.packet_id as f32 * 0.05).sin();

        let tyres = TyreTelemetry {
            compound: "Medium".to_string(),
            compound_quality: DataQuality::Live,
            available_compounds: vec!["Soft".into(), "Medium".into(), "Hard".into()],
            available_compounds_quality: DataQuality::ManualProfile,
            core_temp_c: WheelQuad {
                fl: Some(round_to(temp_base + 2.8, 1)),
                fr: Some(round_to(temp_base + 1.2, 1)),
                rl: Some(round_to(temp_base - 1.4, 1)),
                rr: Some(round_to(temp_base - 2.0, 1)),
            },
            temp_inner_c: WheelQuad {
                fl: Some(round_to(temp_base + 5.1, 1)),
                fr: Some(round_to(temp_base + 3.0, 1)),
                rl: Some(round_to(temp_base + 0.5, 1)),
                rr: Some(round_to(temp_base - 0.1, 1)),
            },
            temp_middle_c: WheelQuad {
                fl: Some(round_to(temp_base + 3.0, 1)),
                fr: Some(round_to(temp_base + 1.3, 1)),
                rl: Some(round_to(temp_base - 1.2, 1)),
                rr: Some(round_to(temp_base - 1.8, 1)),
            },
            temp_outer_c: WheelQuad {
                fl: Some(round_to(temp_base + 1.4, 1)),
                fr: Some(round_to(temp_base - 0.2, 1)),
                rl: Some(round_to(temp_base - 2.5, 1)),
                rr: Some(round_to(temp_base - 3.1, 1)),
            },
            pressure_psi: WheelQuad {
                fl: Some(27.4),
                fr: Some(27.1),
                rl: Some(26.6),
                rr: Some(26.4),
            },
            wear_pct: WheelQuad {
                fl: Some(round_to(self.wear[0], 1)),
                fr: Some(round_to(self.wear[1], 1)),
                rl: Some(round_to(self.wear[2], 1)),
                rr: Some(round_to(self.wear[3], 1)),
            },
            temp_quality: DataQuality::Live,
            wear_quality: DataQuality::Live,
        };

        Some(TelemetryFrame {
            timestamp_ms: now_ms(),
            packet_id: self.packet_id,
            source_mode: SourceMode::Replay,
            simulator_name: self.name().to_string(),
            sim_status: SimStatus::Replay,
            session_type: SessionType::Race,
            car_model: "ks_ferrari_488_gt3".to_string(),
            track_name: "monza".to_string(),
            track_config: String::new(),
            driver_name: "Piloto FDA".to_string(),
            speed_kmh: round_to(speed, 1),
            rpms,
            max_rpm: 8500,
            gear,
            gas,
            brake,
            fuel_liters: round_to(self.fuel, 3),
            max_fuel_liters: self.max_fuel,
            completed_laps: self.completed_laps,
            total_laps: self.total_laps,
            is_timed_race: false,
            has_extra_lap: false,
            session_time_left_s: ((self.total_laps - self.completed_laps) as f32 * 108.5).max(0.0),
            position: 4,
            current_lap_ms: (spline_pos * lap_time_ms as f32) as i32,
            last_lap_ms: self.last_lap_ms,
            best_lap_ms: self.best_lap_ms,
            normalized_spline_pos: round_to(spline_pos, 4),
            is_in_pit: false,
            is_in_pit_lane: false,
            pit_window_start: 6,
            pit_window_end: 15,
            mandatory_pit_done: false,
            flag: RaceFlag::None,
            tyres,
            environment: EnvironmentTelemetry {
                air_temp_c: Some(24.0),
                road_temp_c: Some(34.5),
                surface_grip: Some(0.985),
                wind_speed_kmh: Some(6.2),
                wind_direction_deg: Some(140.0),
            },
            steer_angle: round_to(steer_angle, 4),
            acc_g_lat: round_to(g_lat, 3),
            acc_g_lon: round_to(g_lon, 3),
            wheel_slip: WheelQuad {
                fl: Some(round_to(slip_f, 3)),
                fr: Some(round_to(slip_f * 0.95, 3)),
                rl: Some(round_to(slip_r, 3)),
                rr: Some(round_to(slip_r * 0.92, 3)),
            },
            car_pos_x: round_to(pos_x, 2),
            car_pos_y: round_to(pos_y, 2),
            car_pos_z: round_to(pos_z, 2),
            track_length_m: REPLAY_TRACK_LENGTH_M,
        })
    }
}
