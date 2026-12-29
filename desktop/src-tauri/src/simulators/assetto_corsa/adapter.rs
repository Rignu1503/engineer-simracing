//! AssettoCorsaAdapter translating AC1 Shared Memory into canonical TelemetryFrame.

use std::mem::size_of;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use windows_sys::Win32::Foundation::{CloseHandle, INVALID_HANDLE_VALUE};
use windows_sys::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W, TH32CS_SNAPPROCESS,
};

use crate::core::models::{
    now_ms, DataQuality, EnvironmentTelemetry, RaceFlag, SessionType, SimStatus,
    SimulatorCapabilitiesSnapshot, SourceMode, TelemetryFrame, TyreTelemetry, WheelQuad,
};
use crate::simulators::base::SimulatorAdapter;

use super::pitstop_executor::AC1_PITSTOP_LIMITATION_NOTE;
use super::shared_memory::{AcMemorySource, AcSharedMemoryReader, RawAcSnapshot};
use super::structs::decode_utf16_array;

const PROCESS_CHECK_THROTTLE: Duration = Duration::from_millis(250);
const AC1_PITSTOP_AUTO_APPLY_NOTE: &str =
    "Aplicación automática activa: actualiza el preset last.sp (FUEL/COMPOUND) y el menú \
     Quick Pits de Assetto Corsa al confirmar la parada.";

pub trait AcProcessMonitor: Send + Sync {
    fn is_sim_running(&self) -> bool;
}

impl<T: AcProcessMonitor + ?Sized> AcProcessMonitor for Arc<T> {
    fn is_sim_running(&self) -> bool {
        (**self).is_sim_running()
    }
}

impl<T: AcProcessMonitor + ?Sized> AcProcessMonitor for Box<T> {
    fn is_sim_running(&self) -> bool {
        (**self).is_sim_running()
    }
}

pub(crate) fn is_ac_process_name(name: &str) -> bool {
    let file_name = name.rsplit(['\\', '/']).next().unwrap_or(name);
    file_name.eq_ignore_ascii_case("acs.exe") || file_name.eq_ignore_ascii_case("acs_x86.exe")
}

fn probe_windows_ac_process() -> bool {
    unsafe {
        let snapshot = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        if snapshot == INVALID_HANDLE_VALUE || snapshot.is_null() {
            return false;
        }

        let mut entry: PROCESSENTRY32W = std::mem::zeroed();
        entry.dwSize = size_of::<PROCESSENTRY32W>() as u32;

        let mut found = false;
        if Process32FirstW(snapshot, &mut entry) != 0 {
            loop {
                let len = entry
                    .szExeFile
                    .iter()
                    .position(|&c| c == 0)
                    .unwrap_or(entry.szExeFile.len());
                let exe_name = String::from_utf16_lossy(&entry.szExeFile[..len]);
                if is_ac_process_name(&exe_name) {
                    found = true;
                    break;
                }
                if Process32NextW(snapshot, &mut entry) == 0 {
                    break;
                }
            }
        }

        CloseHandle(snapshot);
        found
    }
}

pub struct WindowsAcProcessMonitor {
    throttle_interval: Duration,
    cache: Mutex<Option<(Instant, bool)>>,
    probe_fn: Box<dyn Fn() -> bool + Send + Sync>,
}

impl Default for WindowsAcProcessMonitor {
    fn default() -> Self {
        Self::new()
    }
}

impl WindowsAcProcessMonitor {
    pub fn new() -> Self {
        Self::with_probe(PROCESS_CHECK_THROTTLE, probe_windows_ac_process)
    }

    fn with_probe<F>(throttle_interval: Duration, probe_fn: F) -> Self
    where
        F: Fn() -> bool + Send + Sync + 'static,
    {
        Self {
            throttle_interval,
            cache: Mutex::new(None),
            probe_fn: Box::new(probe_fn),
        }
    }
}

impl AcProcessMonitor for WindowsAcProcessMonitor {
    fn is_sim_running(&self) -> bool {
        if let Ok(guard) = self.cache.lock() {
            if let Some((checked_at, cached_running)) = *guard {
                if checked_at.elapsed() < self.throttle_interval {
                    return cached_running;
                }
            }
        }

        let running = (self.probe_fn)();
        if let Ok(mut guard) = self.cache.lock() {
            *guard = Some((Instant::now(), running));
        }
        running
    }
}

fn round_to(value: f32, decimals: i32) -> f32 {
    let factor = 10_f32.powi(decimals);
    (value * factor).round() / factor
}

fn has_meaningful_wheel_values(vals: [f32; 4]) -> bool {
    vals.iter().any(|v| v.abs() > 1e-4)
}

fn to_wheel_quad(vals: [f32; 4]) -> WheelQuad {
    WheelQuad {
        fl: Some(round_to(vals[0], 2)),
        fr: Some(round_to(vals[1], 2)),
        rl: Some(round_to(vals[2], 2)),
        rr: Some(round_to(vals[3], 2)),
    }
}

fn map_session(raw: i32) -> SessionType {
    match raw {
        0 => SessionType::Practice,
        1 => SessionType::Qualify,
        2 => SessionType::Race,
        3 => SessionType::Hotlap,
        4 => SessionType::TimeAttack,
        5 => SessionType::Drift,
        6 => SessionType::Drag,
        _ => SessionType::Unknown,
    }
}

fn map_status(raw: i32) -> SimStatus {
    match raw {
        1 => SimStatus::Replay,
        2 => SimStatus::Live,
        3 => SimStatus::Pause,
        _ => SimStatus::Off,
    }
}

fn map_flag(raw: i32) -> RaceFlag {
    match raw {
        1 => RaceFlag::Blue,
        2 => RaceFlag::Yellow,
        3 => RaceFlag::Black,
        4 => RaceFlag::White,
        5 => RaceFlag::Checkered,
        6 => RaceFlag::Penalty,
        _ => RaceFlag::None,
    }
}

pub fn map_ac_snapshot_to_frame(raw: &RawAcSnapshot, timestamp_ms: i64) -> TelemetryFrame {
    let p = raw.physics;
    let g = raw.graphics;
    let s = raw.static_info;

    // Copy fixed arrays locally to stay strictly aligned-safe with packed(4) structs.
    let tyre_compound_buf = g.tyre_compound;
    let car_model_buf = s.car_model;
    let track_buf = s.track;
    let track_cfg_buf = s.track_configuration;
    let player_name_buf = s.player_name;

    let compound = decode_utf16_array(&tyre_compound_buf);
    let core_vals = p.tyre_core_temperature;
    let wear_vals = p.tyre_wear;
    let has_temps = has_meaningful_wheel_values(core_vals);
    let has_wear = has_meaningful_wheel_values(wear_vals);

    let tyres = TyreTelemetry {
        compound_quality: if compound.is_empty() {
            DataQuality::Unavailable
        } else {
            DataQuality::Live
        },
        compound,
        available_compounds: Vec::new(),
        available_compounds_quality: DataQuality::Unavailable,
        core_temp_c: if has_temps {
            to_wheel_quad(core_vals)
        } else {
            WheelQuad::default()
        },
        temp_inner_c: if has_temps {
            to_wheel_quad(p.tyre_temp_i)
        } else {
            WheelQuad::default()
        },
        temp_middle_c: if has_temps {
            to_wheel_quad(p.tyre_temp_m)
        } else {
            WheelQuad::default()
        },
        temp_outer_c: if has_temps {
            to_wheel_quad(p.tyre_temp_o)
        } else {
            WheelQuad::default()
        },
        pressure_psi: to_wheel_quad(p.wheels_pressure),
        wear_pct: if has_wear {
            to_wheel_quad(wear_vals)
        } else {
            WheelQuad::default()
        },
        temp_quality: if has_temps {
            DataQuality::Live
        } else {
            DataQuality::Unavailable
        },
        wear_quality: if has_wear {
            DataQuality::Live
        } else {
            DataQuality::Unavailable
        },
    };

    let environment = EnvironmentTelemetry {
        air_temp_c: Some(round_to(p.air_temp, 1)),
        road_temp_c: Some(round_to(p.road_temp, 1)),
        surface_grip: Some(round_to(g.surface_grip, 3)),
        wind_speed_kmh: Some(round_to(g.wind_speed, 1)),
        wind_direction_deg: Some(round_to(g.wind_direction, 1)),
    };

    TelemetryFrame {
        timestamp_ms,
        packet_id: p.packet_id,
        source_mode: SourceMode::Live,
        simulator_name: "Assetto Corsa (AC1)".to_string(),
        sim_status: map_status(g.status),
        session_type: map_session(g.session),
        car_model: decode_utf16_array(&car_model_buf),
        track_name: decode_utf16_array(&track_buf),
        track_config: decode_utf16_array(&track_cfg_buf),
        driver_name: decode_utf16_array(&player_name_buf),
        speed_kmh: round_to(p.speed_kmh.max(0.0), 1),
        rpms: p.rpms.max(0),
        max_rpm: s.max_rpm.max(1000),
        gear: p.gear - 1, // AC1 encodes 0=R, 1=N, 2=1st...
        gas: round_to(p.gas, 3),
        brake: round_to(p.brake, 3),
        fuel_liters: round_to(p.fuel.max(0.0), 3),
        max_fuel_liters: round_to(s.max_fuel.max(0.0), 2),
        completed_laps: g.completed_laps.max(0),
        total_laps: g.number_of_laps.max(0),
        is_timed_race: s.is_timed_race != 0,
        has_extra_lap: s.has_extra_lap != 0,
        session_time_left_s: g.session_time_left.max(0.0),
        position: g.position.max(0),
        current_lap_ms: g.i_current_time.max(0),
        last_lap_ms: g.i_last_time.max(0),
        best_lap_ms: g.i_best_time.max(0),
        normalized_spline_pos: round_to(g.normalized_car_position, 4),
        is_in_pit: g.is_in_pit != 0,
        is_in_pit_lane: g.is_in_pit_lane != 0,
        pit_window_start: s.pit_window_start,
        pit_window_end: s.pit_window_end,
        mandatory_pit_done: g.mandatory_pit_done != 0,
        flag: map_flag(g.flag),
        tyres,
        environment,
        steer_angle: round_to(p.steer_angle, 4),
        acc_g_lat: round_to(p.acc_g[0], 3),
        acc_g_lon: round_to(p.acc_g[2], 3),
        wheel_slip: to_wheel_quad(p.wheel_slip),
        car_pos_x: round_to(g.car_coordinates[0], 2),
        car_pos_y: round_to(g.car_coordinates[1], 2),
        car_pos_z: round_to(g.car_coordinates[2], 2),
        track_length_m: round_to(s.track_spline_length.max(0.0), 1),
    }
}

pub struct AssettoCorsaAdapter {
    reader: Box<dyn AcMemorySource>,
    process_monitor: Box<dyn AcProcessMonitor>,
    last_packet_id: Option<i32>,
    pitstop_auto_apply: bool,
}

impl Default for AssettoCorsaAdapter {
    fn default() -> Self {
        Self::new()
    }
}

impl AssettoCorsaAdapter {
    pub fn new() -> Self {
        Self::with_components(AcSharedMemoryReader::new(), WindowsAcProcessMonitor::new())
    }

    pub fn with_process_monitor(process_monitor: impl AcProcessMonitor + 'static) -> Self {
        Self::with_components(AcSharedMemoryReader::new(), process_monitor)
    }

    pub fn with_components(
        reader: impl AcMemorySource + 'static,
        process_monitor: impl AcProcessMonitor + 'static,
    ) -> Self {
        Self {
            reader: Box::new(reader),
            process_monitor: Box::new(process_monitor),
            last_packet_id: None,
            pitstop_auto_apply: true,
        }
    }

    pub fn set_pitstop_auto_apply(&mut self, enabled: bool) {
        self.pitstop_auto_apply = enabled;
    }

    pub fn pitstop_auto_apply(&self) -> bool {
        self.pitstop_auto_apply
    }
}

impl SimulatorAdapter for AssettoCorsaAdapter {
    fn name(&self) -> &'static str {
        "Assetto Corsa (AC1)"
    }

    fn source_mode(&self) -> SourceMode {
        SourceMode::Live
    }

    fn capabilities(&self) -> SimulatorCapabilitiesSnapshot {
        SimulatorCapabilitiesSnapshot {
            simulator_name: self.name().to_string(),
            supports_live_telemetry: true,
            supports_tyre_temps: true,
            supports_tyre_wear: true,
            supports_compound_list: false,
            supports_pitstop_write: self.pitstop_auto_apply,
            pitstop_limitation_note: if self.pitstop_auto_apply {
                AC1_PITSTOP_AUTO_APPLY_NOTE.to_string()
            } else {
                AC1_PITSTOP_LIMITATION_NOTE.to_string()
            },
        }
    }

    fn connect(&mut self) -> bool {
        self.last_packet_id = None;
        if !self.process_monitor.is_sim_running() {
            if self.reader.is_open() {
                self.reader.close();
            }
            return false;
        }
        self.reader.open()
    }

    fn disconnect(&mut self) {
        self.reader.close();
        self.last_packet_id = None;
    }

    fn is_connected(&self) -> bool {
        self.reader.is_open()
    }

    fn read_frame(&mut self) -> Option<TelemetryFrame> {
        if !self.reader.is_open() {
            if !self.process_monitor.is_sim_running() {
                return None;
            }
            if !self.reader.open() {
                return None;
            }
        } else if !self.process_monitor.is_sim_running() {
            self.disconnect();
            return None;
        }

        let Some(raw) = self.reader.read() else {
            self.disconnect();
            return None;
        };

        let status = raw.graphics.status;
        if status == 0 {
            self.disconnect();
            return None;
        }

        let packet_id = raw.physics.packet_id;
        if self.last_packet_id == Some(packet_id) {
            return None;
        }
        self.last_packet_id = Some(packet_id);
        Some(map_ac_snapshot_to_frame(&raw, now_ms()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

    use crate::simulators::assetto_corsa::structs::{
        encode_utf16_fixed, SPageFileGraphic, SPageFilePhysics, SPageFileStatic,
    };

    fn make_raw_snapshot(status: i32, packet_id: i32) -> RawAcSnapshot {
        let mut physics: SPageFilePhysics = unsafe { std::mem::zeroed() };
        physics.packet_id = packet_id;
        physics.speed_kmh = 210.0;
        physics.rpms = 7200;
        physics.gear = 5;
        physics.fuel = 40.0;

        let mut graphics: SPageFileGraphic = unsafe { std::mem::zeroed() };
        graphics.status = status;
        graphics.session = 2;
        graphics.completed_laps = 1;
        graphics.number_of_laps = 10;
        graphics.position = 2;
        graphics.tyre_compound = encode_utf16_fixed("Soft");

        let mut static_info: SPageFileStatic = unsafe { std::mem::zeroed() };
        static_info.car_model = encode_utf16_fixed("ks_ferrari_488_gt3");
        static_info.track = encode_utf16_fixed("spa");
        static_info.max_rpm = 8000;
        static_info.max_fuel = 110.0;

        RawAcSnapshot {
            physics,
            graphics,
            static_info,
        }
    }

    struct MockProcessMonitor {
        running: Arc<AtomicBool>,
    }

    impl MockProcessMonitor {
        fn new(initial: bool) -> (Self, Arc<AtomicBool>) {
            let running = Arc::new(AtomicBool::new(initial));
            (
                Self {
                    running: Arc::clone(&running),
                },
                running,
            )
        }
    }

    impl AcProcessMonitor for MockProcessMonitor {
        fn is_sim_running(&self) -> bool {
            self.running.load(Ordering::SeqCst)
        }
    }

    #[derive(Clone)]
    struct MockMemoryState {
        open: bool,
        open_result: bool,
        open_calls: usize,
        close_calls: usize,
        snapshot: Option<RawAcSnapshot>,
    }

    struct MockMemorySource {
        state: Arc<Mutex<MockMemoryState>>,
    }

    impl MockMemorySource {
        fn new(open_result: bool, snapshot: Option<RawAcSnapshot>) -> (Self, Arc<Mutex<MockMemoryState>>) {
            let state = Arc::new(Mutex::new(MockMemoryState {
                open: false,
                open_result,
                open_calls: 0,
                close_calls: 0,
                snapshot,
            }));
            (
                Self {
                    state: Arc::clone(&state),
                },
                state,
            )
        }
    }

    impl AcMemorySource for MockMemorySource {
        fn open(&mut self) -> bool {
            let mut g = self.state.lock().unwrap();
            g.open_calls += 1;
            if g.open_result {
                g.open = true;
                true
            } else {
                g.open = false;
                false
            }
        }

        fn is_open(&self) -> bool {
            self.state.lock().unwrap().open
        }

        fn read(&self) -> Option<RawAcSnapshot> {
            let g = self.state.lock().unwrap();
            if !g.open {
                return None;
            }
            g.snapshot
        }

        fn close(&mut self) {
            let mut g = self.state.lock().unwrap();
            g.close_calls += 1;
            g.open = false;
        }
    }

    #[test]
    fn maps_ac1_packed_structs_to_canonical_frame() {
        let mut physics: SPageFilePhysics = unsafe { std::mem::zeroed() };
        physics.packet_id = 42;
        physics.speed_kmh = 248.5;
        physics.rpms = 7950;
        physics.gear = 6; // AC1 5th gear
        physics.fuel = 32.4;
        physics.air_temp = 23.0;
        physics.road_temp = 35.0;
        physics.tyre_core_temperature = [85.0, 84.0, 80.0, 79.0];
        physics.tyre_wear = [92.0, 91.5, 94.0, 93.8];

        let mut graphics: SPageFileGraphic = unsafe { std::mem::zeroed() };
        graphics.status = 2;
        graphics.session = 2;
        graphics.completed_laps = 4;
        graphics.number_of_laps = 20;
        graphics.position = 3;
        graphics.tyre_compound = encode_utf16_fixed("Medium");
        graphics.surface_grip = 0.99;

        let mut static_info: SPageFileStatic = unsafe { std::mem::zeroed() };
        static_info.car_model = encode_utf16_fixed("ks_porsche_911_gt3_r_2016");
        static_info.track = encode_utf16_fixed("monza");
        static_info.max_rpm = 8500;
        static_info.max_fuel = 120.0;

        let raw = RawAcSnapshot {
            physics,
            graphics,
            static_info,
        };
        let frame = map_ac_snapshot_to_frame(&raw, 1234);

        assert_eq!(frame.source_mode, SourceMode::Live);
        assert_eq!(frame.sim_status, SimStatus::Live);
        assert_eq!(frame.session_type, SessionType::Race);
        assert_eq!(frame.gear, 5);
        assert_eq!(frame.tyres.compound, "Medium");
        assert_eq!(frame.tyres.temp_quality, DataQuality::Live);
        assert_eq!(frame.tyres.wear_quality, DataQuality::Live);
        assert_eq!(frame.car_model, "ks_porsche_911_gt3_r_2016");
        assert_eq!(frame.track_name, "monza");
        assert!(std::mem::size_of::<SPageFilePhysics>() > 500);
        assert!(std::mem::size_of::<SPageFileGraphic>() > 200);
        assert!(std::mem::size_of::<SPageFileStatic>() > 400);
    }

    #[test]
    fn lazy_open_guard_skips_shared_memory_when_sim_not_running() {
        let (monitor, running) = MockProcessMonitor::new(false);
        let (reader, mem_state) = MockMemorySource::new(true, Some(make_raw_snapshot(2, 1)));
        let mut adapter = AssettoCorsaAdapter::with_components(reader, monitor);

        assert!(!adapter.connect());
        assert!(!adapter.is_connected());
        assert!(adapter.read_frame().is_none());
        assert!(!adapter.is_connected());
        assert_eq!(mem_state.lock().unwrap().open_calls, 0);

        // Once acs.exe starts running, read_frame lazily opens and returns a frame.
        running.store(true, Ordering::SeqCst);
        let frame = adapter.read_frame().expect("should connect and yield frame");
        assert_eq!(frame.packet_id, 1);
        assert!(adapter.is_connected());
        assert_eq!(mem_state.lock().unwrap().open_calls, 1);
    }

    #[test]
    fn ac_pause_keeps_connection_alive_while_sim_running() {
        let (monitor, _running) = MockProcessMonitor::new(true);
        let (reader, mem_state) = MockMemorySource::new(true, Some(make_raw_snapshot(2, 10)));
        let mut adapter = AssettoCorsaAdapter::with_components(reader, monitor);

        assert!(adapter.connect());
        let live = adapter.read_frame().expect("initial live frame");
        assert_eq!(live.sim_status, SimStatus::Live);
        assert!(adapter.is_connected());

        // AC1 paused with frozen packet_id -> returns None without disconnecting.
        mem_state.lock().unwrap().snapshot = Some(make_raw_snapshot(3, 10));
        assert!(adapter.read_frame().is_none());
        assert!(adapter.is_connected());
        assert_eq!(mem_state.lock().unwrap().close_calls, 0);

        // AC1 paused with incremented packet_id -> yields SimStatus::Pause frame, stays connected.
        mem_state.lock().unwrap().snapshot = Some(make_raw_snapshot(3, 11));
        let paused = adapter.read_frame().expect("pause frame");
        assert_eq!(paused.sim_status, SimStatus::Pause);
        assert!(adapter.is_connected());
        assert_eq!(mem_state.lock().unwrap().close_calls, 0);
    }

    #[test]
    fn ac_off_disconnects_and_closes_handles_immediately() {
        let (monitor, _running) = MockProcessMonitor::new(true);
        let (reader, mem_state) = MockMemorySource::new(true, Some(make_raw_snapshot(2, 20)));
        let mut adapter = AssettoCorsaAdapter::with_components(reader, monitor);

        assert!(adapter.connect());
        assert!(adapter.read_frame().is_some());
        assert!(adapter.is_connected());

        // Transition to AC_OFF (status == 0): must disconnect and close handles immediately.
        mem_state.lock().unwrap().snapshot = Some(make_raw_snapshot(0, 21));
        assert!(adapter.read_frame().is_none());
        assert!(!adapter.is_connected());
        assert_eq!(mem_state.lock().unwrap().close_calls, 1);
    }

    #[test]
    fn process_exit_disconnects_immediately_even_with_stale_live_and_frozen_packet() {
        let (monitor, running) = MockProcessMonitor::new(true);
        let (reader, mem_state) = MockMemorySource::new(true, Some(make_raw_snapshot(2, 30)));
        let mut adapter = AssettoCorsaAdapter::with_components(reader, monitor);

        assert!(adapter.connect());
        assert!(adapter.read_frame().is_some());
        assert!(adapter.is_connected());

        // Simulate acs.exe crash/exit while shared memory still has stale AC_LIVE and frozen packet_id=30.
        running.store(false, Ordering::SeqCst);
        assert!(adapter.read_frame().is_none());
        assert!(!adapter.is_connected());
        assert_eq!(mem_state.lock().unwrap().close_calls, 1);

        // Subsequent polls while acs.exe remains stopped must not re-open stale shared memory.
        assert!(adapter.read_frame().is_none());
        assert!(!adapter.is_connected());
        assert_eq!(mem_state.lock().unwrap().open_calls, 1);
    }

    #[test]
    fn reader_returning_none_disconnects_and_closes_handles() {
        let (monitor, _running) = MockProcessMonitor::new(true);
        let (reader, mem_state) = MockMemorySource::new(true, Some(make_raw_snapshot(2, 40)));
        let mut adapter = AssettoCorsaAdapter::with_components(reader, monitor);

        assert!(adapter.connect());
        assert!(adapter.read_frame().is_some());

        mem_state.lock().unwrap().snapshot = None;
        assert!(adapter.read_frame().is_none());
        assert!(!adapter.is_connected());
        assert_eq!(mem_state.lock().unwrap().close_calls, 1);
    }

    #[test]
    fn capabilities_reflects_pitstop_auto_apply_flag() {
        let (monitor, _running) = MockProcessMonitor::new(false);
        let mut adapter = AssettoCorsaAdapter::with_process_monitor(monitor);

        assert!(adapter.pitstop_auto_apply());
        let cap_default = adapter.capabilities();
        assert!(cap_default.supports_pitstop_write);
        assert_eq!(cap_default.pitstop_limitation_note, AC1_PITSTOP_AUTO_APPLY_NOTE);

        adapter.set_pitstop_auto_apply(false);
        assert!(!adapter.pitstop_auto_apply());
        let cap_safe = adapter.capabilities();
        assert!(!cap_safe.supports_pitstop_write);
        assert_eq!(cap_safe.pitstop_limitation_note, AC1_PITSTOP_LIMITATION_NOTE);

        adapter.set_pitstop_auto_apply(true);
        assert!(adapter.capabilities().supports_pitstop_write);
    }

    #[test]
    fn matches_ac_process_names_case_insensitively() {
        assert!(is_ac_process_name("acs.exe"));
        assert!(is_ac_process_name("ACS.EXE"));
        assert!(is_ac_process_name("acs_x86.exe"));
        assert!(is_ac_process_name("Acs_X86.Exe"));
        assert!(is_ac_process_name(r"E:\SteamLibrary\assettocorsa\acs.exe"));
        assert!(!is_ac_process_name("AssettoCorsa.exe"));
        assert!(!is_ac_process_name("acs_launcher.exe"));
        assert!(!is_ac_process_name(""));
    }

    #[test]
    fn windows_process_monitor_throttles_probes_within_interval() {
        let calls = Arc::new(AtomicUsize::new(0));
        let calls_clone = Arc::clone(&calls);
        let monitor = WindowsAcProcessMonitor::with_probe(Duration::from_millis(250), move || {
            calls_clone.fetch_add(1, Ordering::SeqCst);
            true
        });

        assert!(monitor.is_sim_running());
        assert!(monitor.is_sim_running());
        assert!(monitor.is_sim_running());
        assert_eq!(calls.load(Ordering::SeqCst), 1);
    }
}
