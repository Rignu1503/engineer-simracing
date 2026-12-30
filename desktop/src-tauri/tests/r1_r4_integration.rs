//! Milestone M7 black-box acceptance & integration tests covering R1 through R4.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use fda_race_engineer_lib::ai::intent_parser::{parse_driver_message, IntentType};
use fda_race_engineer_lib::analysis::comparator::{compare_traces, CompareLapMeta};
use fda_race_engineer_lib::analysis::reference_io::{serialize_fdalap, FDALAP_FORMAT_VERSION};
use fda_race_engineer_lib::config::store::ConfigStore;
use fda_race_engineer_lib::core::models::{
    AppSettings, CompatibilityReport, ConnectionState, ControllerDeviceInfo, DataQuality,
    FdaLapFile, FuelStrategySnapshot, LapSummary, MessageCategory, PitExecutionMode, PitStopPlan,
    PitStopRequest, PitStopStatus, SetupCompatibility, SimStatus, TraceSample, TyreCompoundInfo,
};
use fda_race_engineer_lib::core::runtime::EngineerRuntime;
use fda_race_engineer_lib::pitstop::coordinator::PitStopCoordinator;
use fda_race_engineer_lib::simulators::assetto_corsa::adapter::{
    AcProcessMonitor, AssettoCorsaAdapter,
};
use fda_race_engineer_lib::simulators::assetto_corsa::car_data::{
    discover_car_compound_entries, extract_acd_file, extract_acd_file_from_bytes,
    read_pitstop_ini,
};
use fda_race_engineer_lib::simulators::assetto_corsa::pitstop_executor::{
    AcQuickPitsExecutor, AssistedPitStopExecutor, PitExecutionContext, QuickPitKeyAction,
    QuickPitsAutomationDriver,
};
use fda_race_engineer_lib::simulators::assetto_corsa::shared_memory::{
    AcMemorySource, RawAcSnapshot,
};
use fda_race_engineer_lib::simulators::assetto_corsa::structs::{
    SPageFileGraphic, SPageFilePhysics, SPageFileStatic,
};
use fda_race_engineer_lib::simulators::base::SimulatorAdapter;
use fda_race_engineer_lib::storage::session_store::SessionStore;
use fda_race_engineer_lib::voice::ptt_input::{
    capture_next_button, matches_controller_binding, parse_hotkey, ControllerRawState,
    HotkeySpec, InputHardwareSampler, PttInputListener,
};
use fda_race_engineer_lib::voice::tts::{SpeechPriority, TtsBackend, VoicePriorityQueue};

fn unique_temp_dir(prefix: &str) -> PathBuf {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let dir = std::env::temp_dir().join(format!("{prefix}_{}_{nanos}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    dir
}

fn encode_utf16_fixed<const N: usize>(value: &str) -> [u16; N] {
    let mut out = [0u16; N];
    for (idx, code) in value.encode_utf16().take(N.saturating_sub(1)).enumerate() {
        out[idx] = code;
    }
    out
}

fn derive_acd_key_for_test(car_model: &str) -> Vec<u8> {
    let lower = car_model.trim().to_lowercase();
    let b: Vec<i32> = lower.as_bytes().iter().map(|&c| c as i32).collect();
    let l = b.len();

    let k1 = b.iter().copied().sum::<i32>() & 0xff;
    let mut k2: i32 = 0;
    let mut i = 0;
    while i + 1 < l {
        k2 = k2.wrapping_mul(b[i]).wrapping_sub(b[i + 1]);
        i += 2;
    }
    k2 &= 0xff;

    let mut k3: i32 = 0;
    let mut i = 1;
    while i + 3 < l {
        let div = b[i + 1] + 0x1b;
        if div != 0 {
            k3 = (k3.wrapping_mul(b[i]) / div).wrapping_add(-0x1b - b[i - 1]);
        }
        i += 3;
    }
    k3 &= 0xff;

    let k4 = 0x1683_i32.wrapping_sub(b.iter().skip(1).copied().sum::<i32>()) & 0xff;

    let mut k5: i32 = 0x42;
    let mut i = 1;
    while i + 4 < l {
        k5 = (b[i] + 0x0f)
            .wrapping_mul(k5)
            .wrapping_mul(b[i - 1] + 0x0f)
            .wrapping_add(0x16);
        i += 4;
    }
    k5 &= 0xff;

    let mut k6: i32 = 0x65;
    let mut i = 0;
    while i + 2 < l {
        k6 = k6.wrapping_sub(b[i]);
        i += 2;
    }
    k6 &= 0xff;

    let mut k7: i32 = 0xab;
    let mut i = 0;
    while i + 2 < l {
        if b[i] != 0 {
            k7 %= b[i];
        }
        i += 2;
    }
    k7 &= 0xff;

    let mut k8: i32 = 0xab;
    let mut i = 0;
    while i + 1 < l {
        if b[i] != 0 {
            k8 = (k8 / b[i]).wrapping_add(b[i + 1]);
        }
        i += 1;
    }
    k8 &= 0xff;

    format!("{k1}-{k2}-{k3}-{k4}-{k5}-{k6}-{k7}-{k8}").into_bytes()
}

fn build_synthetic_acd(car_model: &str, files: &[(&str, &[u8])], with_neg_header: bool) -> Vec<u8> {
    let key = derive_acd_key_for_test(car_model);
    let mut buf = Vec::new();
    if with_neg_header {
        buf.extend_from_slice(&(-1111_i32).to_le_bytes());
        buf.extend_from_slice(&(1234_i32).to_le_bytes());
    }
    for (name, content) in files {
        let name_bytes = name.as_bytes();
        buf.extend_from_slice(&(name_bytes.len() as u32).to_le_bytes());
        buf.extend_from_slice(name_bytes);
        buf.extend_from_slice(&(content.len() as u32).to_le_bytes());
        for (i, &byte) in content.iter().enumerate() {
            let enc = byte.wrapping_add(key[i % key.len()]) as u32;
            buf.extend_from_slice(&enc.to_le_bytes());
        }
    }
    buf
}

// ============================================================================
// R1: Real AC1 data.acd + tyres.ini extraction & synthetic edge cases
// ============================================================================

#[test]
fn r1_real_ac1_data_acd_extracts_compounds_short_names_and_indices() {
    let ac_dir = r"E:\SteamLibrary\steamapps\common\assettocorsa";
    let cars_dir = Path::new(ac_dir).join("content").join("cars");
    if !cars_dir.exists() {
        return;
    }

    let pit_ini = read_pitstop_ini(ac_dir);
    assert!(pit_ini.exists);
    assert_eq!(pit_ini.use_mouse_pitstop, Some(false));
    assert_eq!(pit_ini.effective_presets_count(), 3);

    for car in [
        "abarth500",
        "rss_gtm_protech_p92_f6",
        "f1_2026_F_sf_26",
        "ks_mclaren_650_gt3",
    ] {
        let car_path = cars_dir.join(car);
        if !car_path.exists() {
            continue;
        }
        let discovered = discover_car_compound_entries(ac_dir, car);
        assert_eq!(
            discovered.quality,
            DataQuality::Live,
            "Expected DataQuality::Live for {car}, got reason: {}",
            discovered.reason
        );
        assert!(
            !discovered.entries.is_empty(),
            "Expected non-empty compound entries for {car}"
        );
        for (expected_idx, entry) in discovered.entries.iter().enumerate() {
            assert_eq!(entry.index, expected_idx);
            assert!(!entry.name.trim().is_empty());
        }
        if car == "f1_2026_F_sf_26" {
            assert!(
                discovered.entries.len() >= 7,
                "Expected >= 7 compounds for {car}, got {:?}",
                discovered.entries
            );
            assert!(discovered
                .entries
                .iter()
                .all(|e| !e.short_name.trim().is_empty()));
        }
    }
}

#[test]
fn r1_synthetic_acd_extraction_and_malformed_bounds_guards() {
    let dir = unique_temp_dir("fda_m7_r1_acd");
    let car_model = "ks_mclaren_650_gt3";
    let car_dir = dir.join("content").join("cars").join(car_model);
    fs::create_dir_all(&car_dir).unwrap();

    let tyres_ini = b"[HEADER]\nVERSION=10\n\
        [FRONT]\nNAME=Slick Soft\nSHORT_NAME=S\n\
        [FRONT_1]\nNAME=Slick Medium\nSHORT_NAME=M\n\
        [FRONT_2]\nNAME=Slick Hard\nSHORT_NAME=H\n\
        [FRONT_3]\nNAME=Wet\nSHORT_NAME=W\n";
    let acd_bytes = build_synthetic_acd(
        car_model,
        &[("car.ini", b"[INFO]\nSCREEN_NAME=650S\n"), ("tyres.ini", tyres_ini)],
        true,
    );
    let acd_path = car_dir.join("data.acd");
    fs::write(&acd_path, &acd_bytes).unwrap();

    let extracted = extract_acd_file(&acd_path, car_model, "tyres.ini").unwrap();
    assert_eq!(extracted, tyres_ini);

    let discovered = discover_car_compound_entries(dir.to_str().unwrap(), car_model);
    assert_eq!(discovered.quality, DataQuality::Live);
    assert_eq!(
        discovered.entries,
        vec![
            TyreCompoundInfo {
                index: 0,
                name: "Slick Soft".into(),
                short_name: "S".into(),
            },
            TyreCompoundInfo {
                index: 1,
                name: "Slick Medium".into(),
                short_name: "M".into(),
            },
            TyreCompoundInfo {
                index: 2,
                name: "Slick Hard".into(),
                short_name: "H".into(),
            },
            TyreCompoundInfo {
                index: 3,
                name: "Wet".into(),
                short_name: "W".into(),
            },
        ]
    );

    // Edge cases: empty key, zero-divisor bytes, truncated buffer, oversized name_len, oversized file_len
    assert!(extract_acd_file_from_bytes(&acd_bytes, "", "tyres.ini").is_none());
    let zero_div = extract_acd_file_from_bytes(&acd_bytes, "\0\0\0\0", "tyres.ini");
    if let Some(raw) = zero_div {
        assert_ne!(raw, tyres_ini);
    }
    assert!(extract_acd_file_from_bytes(b"bad", car_model, "tyres.ini").is_none());

    let mut oversized_name = Vec::new();
    oversized_name.extend_from_slice(&5000_u32.to_le_bytes());
    assert!(extract_acd_file_from_bytes(&oversized_name, car_model, "tyres.ini").is_none());

    let mut oversized_file = Vec::new();
    oversized_file.extend_from_slice(&9_u32.to_le_bytes());
    oversized_file.extend_from_slice(b"tyres.ini");
    oversized_file.extend_from_slice(&(20_000_000_u32).to_le_bytes());
    assert!(extract_acd_file_from_bytes(&oversized_file, car_model, "tyres.ini").is_none());

    let _ = fs::remove_dir_all(dir);
}

// ============================================================================
// R1: AcQuickPitsExecutor + last.sp + QuickPitsAutomationDriver mock
// ============================================================================

struct MockQuickPitsDriver {
    running: AtomicBool,
    focused: AtomicBool,
    sequences: Mutex<Vec<Vec<QuickPitKeyAction>>>,
}

impl MockQuickPitsDriver {
    fn new(running: bool, focused: bool) -> Self {
        Self {
            running: AtomicBool::new(running),
            focused: AtomicBool::new(focused),
            sequences: Mutex::new(Vec::new()),
        }
    }

    fn take_sequences(&self) -> Vec<Vec<QuickPitKeyAction>> {
        std::mem::take(&mut *self.sequences.lock().unwrap())
    }
}

impl QuickPitsAutomationDriver for MockQuickPitsDriver {
    fn is_ac_window_running(&self) -> bool {
        self.running.load(Ordering::SeqCst)
    }

    fn focus_ac_window_and_verify(&self) -> bool {
        self.focused.load(Ordering::SeqCst)
    }

    fn send_quick_pits_sequence(&self, actions: &[QuickPitKeyAction]) -> Result<(), String> {
        self.sequences.lock().unwrap().push(actions.to_vec());
        Ok(())
    }
}

#[test]
fn r1_quick_pits_confirm_updates_last_sp_dispatches_sequence_and_enforces_guards() {
    let dir = unique_temp_dir("fda_m7_r1_pit");
    let cfg_dir = dir.join("system").join("cfg");
    fs::create_dir_all(&cfg_dir).unwrap();
    fs::write(
        cfg_dir.join("pitstop.ini"),
        "[SETTINGS]\nUSE_MOUSE_PITSTOP=0\nAUTO_APP_ON_PITLANE=1\nPRESETS_COUNT=3\n",
    )
    .unwrap();

    let generic_dir = dir.join("setups").join("ks_mclaren_650_gt3").join("generic");
    fs::create_dir_all(&generic_dir).unwrap();
    let last_sp_path = generic_dir.join("last.sp");
    fs::write(
        &last_sp_path,
        "[PRESET_0]\r\nFUEL=0\r\nCOMPOUND=-1\r\nPRESSURE_LF=26\r\nPRESSURE_RF=27\r\nPRESSURE_LR=25\r\nPRESSURE_RR=25\r\n\
         [PRESET_1]\r\nFUEL=10\r\nCOMPOUND=0\r\n",
    )
    .unwrap();

    let entries = vec![
        TyreCompoundInfo {
            index: 0,
            name: "Soft".into(),
            short_name: "S".into(),
        },
        TyreCompoundInfo {
            index: 1,
            name: "Medium".into(),
            short_name: "M".into(),
        },
        TyreCompoundInfo {
            index: 2,
            name: "Hard".into(),
            short_name: "H".into(),
        },
    ];

    let mut coord = PitStopCoordinator::new(Box::new(AssistedPitStopExecutor));
    let plan = coord
        .prepare_plan_with_entries(
            &PitStopRequest {
                compound: Some("Medium".into()),
                fuel_to_add_liters: Some(32.0),
                change_tyres: true,
                refuel: true,
                target_lap: Some(8),
                repair_bodywork: false,
                origin: "UI".into(),
            },
            None,
            &FuelStrategySnapshot::default(),
            &entries,
            true,
        )
        .unwrap();
    assert_eq!(plan.status, PitStopStatus::AwaitingConfirmation);
    assert_eq!(plan.compound_index, Some(1));
    assert_eq!(plan.execution_mode, PitExecutionMode::QuickPitsExperimental);

    let driver = Arc::new(MockQuickPitsDriver::new(true, true));
    let executor = AcQuickPitsExecutor::with_driver(driver.clone());
    let ctx = PitExecutionContext {
        car_model: "ks_mclaren_650_gt3".into(),
        max_fuel_liters: 100.0,
        total_compounds: 3,
        ac_install_dir: dir.to_string_lossy().into_owned(),
        sim_status: Some(SimStatus::Live),
        is_in_pit: false,
        pitstop_auto_apply: true,
        documents_dir: Some(dir.clone()),
    };

    let (confirmed, result) = coord.confirm_plan_with_executor(&executor, &ctx).unwrap();
    assert_eq!(confirmed.status, PitStopStatus::Confirmed);
    assert!(result.succeeded);
    assert!(result.message.contains("Quick Pits en vivo aplicado"));

    let last_sp_text = fs::read_to_string(&last_sp_path).unwrap();
    assert!(last_sp_text.contains("FUEL=32"));
    assert!(last_sp_text.contains("COMPOUND=1"));
    assert!(last_sp_text.contains("PRESSURE_LF=26"));
    assert!(last_sp_text.contains("PRESSURE_RR=25"));
    assert!(last_sp_text.contains("[PRESET_1]\r\nFUEL=10\r\nCOMPOUND=0"));

    let seqs = driver.take_sequences();
    assert_eq!(seqs.len(), 1);
    let seq = &seqs[0];
    // 18 Up (wake + clamp top), 3 Left (select Preset 1 on horizontal PRESETS row), 1 Down onto ADD LITERS
    assert!(seq[..18].iter().all(|&a| a == QuickPitKeyAction::Up));
    assert_eq!(
        &seq[18..21],
        &[
            QuickPitKeyAction::Left,
            QuickPitKeyAction::Left,
            QuickPitKeyAction::Left
        ]
    );
    assert_eq!(seq[21], QuickPitKeyAction::Down);
    // 100 Left (reset ADD LITERS to +0), then 32 Right (FUEL=32)
    assert!(seq[22..122].iter().all(|&a| a == QuickPitKeyAction::Left));
    assert!(seq[122..154].iter().all(|&a| a == QuickPitKeyAction::Right));
    // 1 Down (COMPOUND), 4 Left (reset to NO CHANGE), 2 Right (index 1 => Medium)
    assert_eq!(seq[154], QuickPitKeyAction::Down);
    assert_eq!(
        &seq[155..159],
        &[
            QuickPitKeyAction::Left,
            QuickPitKeyAction::Left,
            QuickPitKeyAction::Left,
            QuickPitKeyAction::Left,
        ]
    );
    assert_eq!(
        &seq[159..161],
        &[QuickPitKeyAction::Right, QuickPitKeyAction::Right]
    );
    // Parks cursor back on ADD LITERS (18 Up + 1 Down)
    assert!(seq[161..179].iter().all(|&a| a == QuickPitKeyAction::Up));
    assert_eq!(seq[179], QuickPitKeyAction::Down);
    assert_eq!(seq.len(), 180);

    // Guard aborts: paused, in pit box, unfocused -> skip SendInput and report last.sp-only honestly
    let guard_cases = [
        ("paused", PitExecutionContext { sim_status: Some(SimStatus::Pause), ..ctx.clone() }, true, true),
        ("in_pit", PitExecutionContext { is_in_pit: true, ..ctx.clone() }, true, true),
        ("unfocused", ctx.clone(), true, false),
    ];
    for (label, case_ctx, running, focused) in guard_cases {
        driver.running.store(running, Ordering::SeqCst);
        driver.focused.store(focused, Ordering::SeqCst);
        let guard_plan = PitStopPlan {
            plan_id: Some(format!("guard-{label}")),
            status: PitStopStatus::AwaitingConfirmation,
            execution_mode: PitExecutionMode::QuickPitsExperimental,
            compound: Some("Medium".into()),
            compound_index: Some(1),
            is_compound_verified: true,
            fuel_to_add_liters: 32.0,
            projected_fuel_after_stop_liters: Some(60.0),
            change_tyres: true,
            refuel: true,
            repair_bodywork: false,
            target_lap: Some(9),
            checklist: Vec::new(),
            warnings: Vec::new(),
            confirmation_prompt: None,
            execution_note: None,
            updated_at_ms: 1,
        };
        let res = executor.execute_with_context(&guard_plan, &case_ctx);
        assert!(res.succeeded, "case {label}");
        assert!(res.message.contains("last.sp actualizado"), "case {label}: {}", res.message);
        assert!(
            res.message.contains("Quick Pits en vivo no aplicado"),
            "case {label}: {}",
            res.message
        );
        assert!(
            driver.take_sequences().is_empty(),
            "case {label} should not send keys"
        );
    }

    let _ = fs::remove_dir_all(dir);
}

// ============================================================================
// R2: Corner time-loss voice parsing, runtime/store comparison & TTS enqueue
// ============================================================================

fn make_corner_trace(brake_start_m: f32, min_speed_kmh: f32, lap_time_ms: i32) -> Vec<TraceSample> {
    let track_len = 2000.0_f32;
    let step = 5.0_f32;
    let count = (track_len / step) as usize;
    let mut samples = Vec::with_capacity(count);
    let mut elapsed = 0.0_f32;
    for i in 0..count {
        let d = i as f32 * step;
        let in_corner = (350.0..=550.0).contains(&d);
        let corner_center = 450.0_f32;
        let speed = if in_corner {
            let frac = ((d - corner_center).abs() / 100.0).min(1.0);
            min_speed_kmh + (220.0 - min_speed_kmh) * frac
        } else {
            220.0
        };
        let brake = if d >= brake_start_m && d < 445.0 {
            0.9
        } else {
            0.0
        };
        let gas = if brake > 0.0 { 0.0 } else { 1.0 };
        let g_lat = if in_corner { 1.6 } else { 0.05 };
        let dt_ms = (step / (speed / 3.6).max(5.0)) * 1000.0;
        elapsed += dt_ms;
        samples.push(TraceSample {
            distance_m: d,
            normalized_pos: d / track_len,
            lap_time_ms: elapsed.round() as i32,
            speed_kmh: speed,
            gas,
            brake,
            steer_angle: if in_corner { 0.45 } else { 0.0 },
            acc_g_lat: g_lat,
            acc_g_lon: if brake > 0.0 { -1.2 } else { 0.1 },
            slip_front: 0.05,
            slip_rear: 0.04,
            pos_x: d,
            pos_y: 0.0,
            pos_z: if d > 450.0 { d - 450.0 } else { 0.0 },
            gear: if in_corner { 3 } else { 5 },
        });
    }
    if let Some(last) = samples.last_mut() {
        last.lap_time_ms = lap_time_ms;
    }
    samples
}

#[test]
fn r2_parses_corner_time_loss_phrases() {
    for phrase in [
        "¿En qué curva pierdo más tiempo?",
        "¿Dónde estoy perdiendo tiempo?",
        "¿Qué curva me hace perder más tiempo?",
    ] {
        let parsed = parse_driver_message(phrase);
        assert_eq!(parsed.category, MessageCategory::Query, "phrase: {phrase}");
        assert_eq!(
            parsed.intent_type,
            IntentType::CornerTimeLoss,
            "phrase: {phrase}"
        );
    }
}

#[test]
fn r2_runtime_and_store_compare_default_best_and_explicit_fdalap_and_tts() {
    let dir = unique_temp_dir("fda_m7_r2");
    let config_store = ConfigStore::new(dir.join("config")).unwrap();
    let settings = AppSettings {
        simulator_source: "assetto_corsa".into(),
        tts_backend: "disabled".into(),
        tts_muted: true,
        driver_name: "Piloto FDA".into(),
        ..AppSettings::default()
    };
    config_store.save_settings(&settings).unwrap();

    // Seed SQLite SessionStore before initializing EngineerRuntime
    let store = SessionStore::open(dir.join("sessions").join("fda_sessions.db")).unwrap();

    // 1. Faster lap on DIFFERENT car ("other_car") must NOT contaminate ks_ferrari_488_gt3 records
    let other_sid = store
        .start_session("Assetto Corsa (AC1)", "other_car", "monza", "", "RACE")
        .unwrap();
    let other_lap_id = store
        .record_lap(&LapSummary {
            lap_number: 1,
            lap_time_ms: 75_000,
            fuel_start_liters: 40.0,
            fuel_end_liters: 37.5,
            fuel_used_liters: Some(2.5),
            is_valid_for_fuel: true,
            is_valid_for_pace: true,
            is_in_lap: false,
            is_out_lap: false,
            tyre_compound: "Soft".into(),
            avg_wear_pct: None,
            recorded_at_ms: 900,
            ..Default::default()
        })
        .unwrap();
    let live_trace = make_corner_trace(310.0, 115.0, 75_000);
    store.record_lap_trace(other_lap_id, other_sid, 2000.0, &live_trace);

    // 2. LIVE session for ks_ferrari_488_gt3 / monza with Lap 1 (personal best, 330m brake), invalid Lap 2, and Lap 3 (345m brake => -15m)
    let target_sid = store
        .start_session("Assetto Corsa (AC1)", "ks_ferrari_488_gt3", "monza", "", "RACE")
        .unwrap();

    let lap1_id = store
        .record_lap(&LapSummary {
            lap_number: 1,
            lap_time_ms: 88_000,
            fuel_start_liters: 45.0,
            fuel_end_liters: 42.5,
            fuel_used_liters: Some(2.5),
            is_valid_for_fuel: true,
            is_valid_for_pace: true,
            is_in_lap: false,
            is_out_lap: false,
            tyre_compound: "Medium".into(),
            avg_wear_pct: None,
            recorded_at_ms: 1000,
            ..Default::default()
        })
        .unwrap();
    let lap1_trace = make_corner_trace(330.0, 102.0, 88_000);
    store.record_lap_trace(lap1_id, target_sid, 2000.0, &lap1_trace);

    // Invalid cut lap faster than Lap 1: must be ignored by both best & latest queries
    let invalid_lap_id = store
        .record_lap(&LapSummary {
            lap_number: 2,
            lap_time_ms: 82_000,
            fuel_start_liters: 42.5,
            fuel_end_liters: 40.0,
            fuel_used_liters: Some(2.5),
            is_valid_for_fuel: false,
            is_valid_for_pace: false,
            is_in_lap: false,
            is_out_lap: false,
            tyre_compound: "Medium".into(),
            avg_wear_pct: None,
            recorded_at_ms: 1500,
            ..Default::default()
        })
        .unwrap();
    let invalid_trace = make_corner_trace(360.0, 120.0, 82_000);
    store.record_lap_trace(invalid_lap_id, target_sid, 2000.0, &invalid_trace);

    let lap2_id = store
        .record_lap(&LapSummary {
            lap_number: 3,
            lap_time_ms: 88_500,
            fuel_start_liters: 40.0,
            fuel_end_liters: 37.5,
            fuel_used_liters: Some(2.5),
            is_valid_for_fuel: true,
            is_valid_for_pace: true,
            is_in_lap: false,
            is_out_lap: false,
            tyre_compound: "Medium".into(),
            avg_wear_pct: None,
            recorded_at_ms: 2000,
            ..Default::default()
        })
        .unwrap();
    let lap2_trace = make_corner_trace(345.0, 96.0, 88_500);
    store.record_lap_trace(lap2_id, target_sid, 2000.0, &lap2_trace);
    drop(store);

    // Verify comparator arithmetic directly
    let cmp = compare_traces(
        &CompareLapMeta {
            label: "Vuelta 3".into(),
            lap_time_ms: 88_500,
            track_length_m: 2000.0,
        },
        &lap2_trace,
        &CompareLapMeta {
            label: "Vuelta 1".into(),
            lap_time_ms: 88_000,
            track_length_m: 2000.0,
        },
        &lap1_trace,
        CompatibilityReport {
            status: SetupCompatibility::ExactSetupMatch,
            headline: "Best".into(),
            notices: Vec::new(),
        },
    )
    .unwrap();
    assert!(!cmp.corners.is_empty());
    assert_eq!(cmp.corners[0].label, "Curva 1");
    assert_eq!(cmp.corners[0].brake_diff_m, Some(-15.0));

    let rt = EngineerRuntime::initialize_in_dir(&dir).unwrap();
    let running = Arc::new(AtomicBool::new(true));
    let mut snap_raw = make_raw_ac_snapshot(2, 10);
    snap_raw.static_info.car_model = encode_utf16_fixed("ks_ferrari_488_gt3");
    snap_raw.static_info.track = encode_utf16_fixed("monza");
    let mem_state = Arc::new(Mutex::new(MockMemState {
        open: false,
        open_calls: 0,
        close_calls: 0,
        snapshot: Some(snap_raw),
    }));
    let mock_ac = AssettoCorsaAdapter::with_components(
        MockMem {
            state: Arc::clone(&mem_state),
        },
        MockMonitor {
            running: Arc::clone(&running),
        },
    );
    rt.start_polling_with_adapter(Box::new(mock_ac));

    let deadline = Instant::now() + Duration::from_secs(3);
    while Instant::now() < deadline {
        let snap = rt.get_snapshot();
        if snap.connection_state == ConnectionState::Connected && snap.telemetry.is_some() {
            break;
        }
        thread::sleep(Duration::from_millis(25));
    }
    assert!(
        rt.get_snapshot().telemetry.is_some(),
        "AC1 mock adapter should populate active telemetry"
    );

    // Default query compares Lap 3 against own best Lap 1 (filtered by car/track & is_valid_for_pace)
    let default_reply = rt.handle_driver_message("¿En qué curva pierdo más tiempo?", "VOICE");
    assert_eq!(default_reply.intent_type, "CORNER_TIME_LOSS");
    assert!(
        default_reply.reply.contains("Curva 1"),
        "reply: {}",
        default_reply.reply
    );
    assert!(
        default_reply.reply.contains("te pasaste 15 metros de frenada"),
        "reply: {}",
        default_reply.reply
    );

    let radio_history = rt.list_radio_history(10);
    assert!(radio_history.iter().any(|m| {
        m.category == MessageCategory::EngineerReply
            && m.intent_type.as_deref() == Some("CORNER_TIME_LOSS")
            && m.text == default_reply.reply
    }));

    // Explicit .fdalap reference override (braking at 320m => 25m earlier than Lap 3)
    let ext_file = FdaLapFile {
        format_version: FDALAP_FORMAT_VERSION,
        driver_name: "Pro Driver".into(),
        car_model: "ks_ferrari_488_gt3".into(),
        track_name: "monza".into(),
        track_config: String::new(),
        lap_time_ms: 87_000,
        tyre_compound: "Medium".into(),
        road_temp_c: None,
        surface_grip: None,
        setup_name: "Qualy".into(),
        setup_hash: None,
        setup_trim_hash: None,
        setup_parameters: Default::default(),
        track_length_m: 2000.0,
        exported_at_ms: 3000,
        trace: make_corner_trace(320.0, 108.0, 87_000),
    };
    let ext_rec = rt
        .import_reference_fdalap(&serialize_fdalap(&ext_file).unwrap())
        .unwrap();
    rt.set_active_reference_lap(Some(&ext_rec.id)).unwrap();

    let ext_reply = rt.handle_driver_message("¿Dónde estoy perdiendo tiempo?", "VOICE");
    assert!(
        ext_reply.reply.contains("Curva 1")
            && ext_reply.reply.contains("te pasaste 25 metros de frenada"),
        "ext_reply: {}",
        ext_reply.reply
    );

    // Mismatched .fdalap reference falls back to user's own best lap
    let mismatch_file = FdaLapFile {
        car_model: "other_car".into(),
        track_name: "spa".into(),
        setup_name: "Mismatch".into(),
        ..ext_file
    };
    let mismatch_rec = rt
        .import_reference_fdalap(&serialize_fdalap(&mismatch_file).unwrap())
        .unwrap();
    rt.set_active_reference_lap(Some(&mismatch_rec.id)).unwrap();

    let fallback_reply = rt.handle_driver_message("¿Qué curva me hace perder más tiempo?", "VOICE");
    assert!(
        fallback_reply.reply.contains("te pasaste 15 metros de frenada"),
        "fallback_reply: {}",
        fallback_reply.reply
    );

    // Verify VoicePriorityQueue accepts SpeechPriority::Reply utterances
    let events = Arc::new(Mutex::new(Vec::new()));
    let events_cb = Arc::clone(&events);
    let tts_queue = VoicePriorityQueue::new(
        TtsBackend::Disabled,
        false,
        Arc::new(move |speaking| {
            events_cb.lock().unwrap().push(speaking);
        }),
    );
    tts_queue.enqueue(default_reply.reply.clone(), SpeechPriority::Reply);
    assert!(!tts_queue.is_muted());

    rt.stop();
    let _ = fs::remove_dir_all(dir);
}

// ============================================================================
// R3: PttInputListener (keyboard, wheel capture, device_id renumbering, pause, ConfigStore)
// ============================================================================

struct MockHardwareSampler {
    pressed_vks: Mutex<Vec<u16>>,
    controllers: Mutex<Vec<ControllerRawState>>,
}

impl MockHardwareSampler {
    fn new() -> Self {
        Self {
            pressed_vks: Mutex::new(Vec::new()),
            controllers: Mutex::new(Vec::new()),
        }
    }

    fn set_pressed_vks(&self, vks: Vec<u16>) {
        *self.pressed_vks.lock().unwrap() = vks;
    }

    fn set_controllers(&self, states: Vec<ControllerRawState>) {
        *self.controllers.lock().unwrap() = states;
    }
}

impl InputHardwareSampler for MockHardwareSampler {
    fn is_hotkey_pressed(&self, spec: &HotkeySpec) -> bool {
        let pressed = self.pressed_vks.lock().unwrap();
        spec.modifiers.iter().all(|m| pressed.contains(m)) && pressed.contains(&spec.vk)
    }

    fn list_controllers(&self) -> Vec<ControllerDeviceInfo> {
        self.controllers
            .lock()
            .unwrap()
            .iter()
            .map(ControllerDeviceInfo::from)
            .collect()
    }

    fn read_controller_states(&self) -> Vec<ControllerRawState> {
        self.controllers.lock().unwrap().clone()
    }
}

fn g920_state(joy_id: u32, buttons_mask: u32) -> ControllerRawState {
    ControllerRawState {
        device_id: "vid_046d_pid_c262".into(),
        device_name: "Logitech G HUB G920 Driving Force Racing Wheel USB".into(),
        joy_id,
        button_count: 18,
        has_pov: true,
        buttons_mask,
        pov_deg: None,
    }
}

#[test]
fn r3_ptt_keyboard_controller_capture_renumbering_pause_and_config_persistence() {
    let sampler = Arc::new(MockHardwareSampler::new());
    let presses = Arc::new(AtomicUsize::new(0));
    let releases = Arc::new(AtomicUsize::new(0));
    let p_cb = Arc::clone(&presses);
    let r_cb = Arc::clone(&releases);

    let listener = PttInputListener::with_sampler(
        sampler.clone(),
        "f8".into(),
        None,
        Arc::new(move || {
            p_cb.fetch_add(1, Ordering::SeqCst);
        }),
        Arc::new(move || {
            r_cb.fetch_add(1, Ordering::SeqCst);
        }),
        Duration::from_millis(5),
    );

    // 1. Keyboard "f8" press/release
    let f8_vk = parse_hotkey("f8").unwrap().vk;
    sampler.set_pressed_vks(vec![f8_vk]);
    thread::sleep(Duration::from_millis(30));
    assert_eq!(presses.load(Ordering::SeqCst), 1);
    assert_eq!(releases.load(Ordering::SeqCst), 0);

    sampler.set_pressed_vks(Vec::new());
    thread::sleep(Duration::from_millis(30));
    assert_eq!(releases.load(Ordering::SeqCst), 1);

    // 2. Combo "Ctrl+Shift+R" press/release
    let combo = parse_hotkey("Ctrl+Shift+R").unwrap();
    listener.update_bindings("Ctrl+Shift+R".into(), None);
    sampler.set_pressed_vks(vec![combo.modifiers[0], combo.vk]); // missing Shift -> no trigger
    thread::sleep(Duration::from_millis(25));
    assert_eq!(presses.load(Ordering::SeqCst), 1);

    let mut all_combo_vks = combo.modifiers.clone();
    all_combo_vks.push(combo.vk);
    sampler.set_pressed_vks(all_combo_vks);
    thread::sleep(Duration::from_millis(30));
    assert_eq!(presses.load(Ordering::SeqCst), 2);

    sampler.set_pressed_vks(Vec::new());
    thread::sleep(Duration::from_millis(30));
    assert_eq!(releases.load(Ordering::SeqCst), 2);

    // 3. Controller capture ignores baseline-held button 1 and detects 0 -> 1 edge on button 5
    sampler.set_controllers(vec![g920_state(0, 0b0000_0001)]);
    let sampler_bg = Arc::clone(&sampler);
    let changer = thread::spawn(move || {
        thread::sleep(Duration::from_millis(45));
        sampler_bg.set_controllers(vec![g920_state(0, 0b0001_0001)]); // button 1 held, button 5 newly pressed
    });
    let cancel = AtomicBool::new(false);
    let captured = capture_next_button(sampler.as_ref(), &cancel, Duration::from_millis(400))
        .unwrap()
        .expect("should capture button 5");
    changer.join().unwrap();
    assert_eq!(captured.device_id, "vid_046d_pid_c262");
    assert_eq!(captured.button_index, 5);
    assert!(!captured.is_pov);

    // 4. ConfigStore persists and reloads ptt_controller_button
    let cfg_dir = unique_temp_dir("fda_m7_r3_cfg");
    let store = ConfigStore::new(&cfg_dir).unwrap();
    let mut cfg = store.load_settings().unwrap();
    cfg.ptt_controller_button = Some(captured.clone());
    store.save_settings(&cfg).unwrap();
    let reloaded = store.load_settings().unwrap();
    assert_eq!(reloaded.ptt_controller_button, Some(captured.clone()));

    // 5. device_id-first matching survives USB joy_id renumbering (joy_id 0 -> 3)
    sampler.set_controllers(vec![g920_state(3, 0)]);
    listener.update_bindings("f8".into(), Some(captured.clone()));
    assert!(!matches_controller_binding(
        &captured,
        &sampler.read_controller_states()
    ));

    sampler.set_controllers(vec![g920_state(3, 1u32 << 4)]);
    assert!(matches_controller_binding(
        &captured,
        &sampler.read_controller_states()
    ));
    thread::sleep(Duration::from_millis(30));
    assert_eq!(presses.load(Ordering::SeqCst), 3);

    sampler.set_controllers(vec![g920_state(3, 0)]);
    thread::sleep(Duration::from_millis(30));
    assert_eq!(releases.load(Ordering::SeqCst), 3);

    // 6. capture_paused = true suppresses triggers
    listener.set_capture_paused(true);
    sampler.set_pressed_vks(vec![f8_vk]);
    sampler.set_controllers(vec![g920_state(3, 1u32 << 4)]);
    thread::sleep(Duration::from_millis(30));
    assert_eq!(presses.load(Ordering::SeqCst), 3);

    listener.set_capture_paused(false);
    sampler.set_pressed_vks(Vec::new());
    sampler.set_controllers(vec![g920_state(3, 0)]);
    listener.stop();
    let _ = fs::remove_dir_all(cfg_dir);
}

// ============================================================================
// R4: AssettoCorsaAdapter & EngineerRuntime disconnect lifecycle
// ============================================================================

struct MockMonitor {
    running: Arc<AtomicBool>,
}

impl AcProcessMonitor for MockMonitor {
    fn is_sim_running(&self) -> bool {
        self.running.load(Ordering::SeqCst)
    }
}

struct MockMemState {
    open: bool,
    open_calls: usize,
    close_calls: usize,
    snapshot: Option<RawAcSnapshot>,
}

struct MockMem {
    state: Arc<Mutex<MockMemState>>,
}

impl AcMemorySource for MockMem {
    fn open(&mut self) -> bool {
        let mut g = self.state.lock().unwrap();
        g.open_calls += 1;
        g.open = true;
        true
    }

    fn is_open(&self) -> bool {
        self.state.lock().unwrap().open
    }

    fn read(&self) -> Option<RawAcSnapshot> {
        let g = self.state.lock().unwrap();
        if !g.open {
            None
        } else {
            g.snapshot
        }
    }

    fn close(&mut self) {
        let mut g = self.state.lock().unwrap();
        g.close_calls += 1;
        g.open = false;
    }
}

fn make_raw_ac_snapshot(status: i32, packet_id: i32) -> RawAcSnapshot {
    let mut physics: SPageFilePhysics = unsafe { std::mem::zeroed() };
    physics.packet_id = packet_id;
    physics.speed_kmh = 205.0;
    physics.rpms = 7100;
    physics.gear = 4;
    physics.fuel = 35.0;

    let mut graphics: SPageFileGraphic = unsafe { std::mem::zeroed() };
    graphics.status = status;
    graphics.session = 2;
    graphics.completed_laps = 2;
    graphics.number_of_laps = 15;
    graphics.position = 3;
    graphics.tyre_compound = encode_utf16_fixed("Medium");

    let mut static_info: SPageFileStatic = unsafe { std::mem::zeroed() };
    static_info.car_model = encode_utf16_fixed("abarth500");
    static_info.track = encode_utf16_fixed("monza");
    static_info.max_rpm = 7500;
    static_info.max_fuel = 45.0;

    RawAcSnapshot {
        physics,
        graphics,
        static_info,
    }
}

#[test]
fn r4_adapter_lazy_open_pause_ac_off_and_process_exit_disconnect() {
    let running = Arc::new(AtomicBool::new(false));
    let mem_state = Arc::new(Mutex::new(MockMemState {
        open: false,
        open_calls: 0,
        close_calls: 0,
        snapshot: Some(make_raw_ac_snapshot(2, 1)),
    }));
    let mut adapter = AssettoCorsaAdapter::with_components(
        MockMem {
            state: Arc::clone(&mem_state),
        },
        MockMonitor {
            running: Arc::clone(&running),
        },
    );

    // 1. !is_sim_running() prevents lazy open
    assert!(!adapter.connect());
    assert!(adapter.read_frame().is_none());
    assert!(!adapter.is_connected());
    assert_eq!(mem_state.lock().unwrap().open_calls, 0);

    // 2. Running + AC_LIVE connects; AC_PAUSE stays connected
    running.store(true, Ordering::SeqCst);
    let live_frame = adapter.read_frame().expect("should yield live frame");
    assert_eq!(live_frame.sim_status, SimStatus::Live);
    assert!(adapter.is_connected());

    mem_state.lock().unwrap().snapshot = Some(make_raw_ac_snapshot(3, 2)); // AC_PAUSE
    let pause_frame = adapter.read_frame().expect("should yield pause frame");
    assert_eq!(pause_frame.sim_status, SimStatus::Pause);
    assert!(adapter.is_connected());
    assert_eq!(mem_state.lock().unwrap().close_calls, 0);

    // 3. AC_OFF disconnects and closes memory handles immediately
    mem_state.lock().unwrap().snapshot = Some(make_raw_ac_snapshot(0, 3));
    assert!(adapter.read_frame().is_none());
    assert!(!adapter.is_connected());
    assert_eq!(mem_state.lock().unwrap().close_calls, 1);

    // 4. Reconnect, then process exits (is_sim_running -> false) with stale AC_LIVE
    mem_state.lock().unwrap().snapshot = Some(make_raw_ac_snapshot(2, 4));
    assert!(adapter.connect());
    assert!(adapter.read_frame().is_some());
    assert!(adapter.is_connected());

    running.store(false, Ordering::SeqCst);
    assert!(adapter.read_frame().is_none());
    assert!(!adapter.is_connected());
    assert_eq!(mem_state.lock().unwrap().close_calls, 2);
}

#[test]
fn r4_runtime_disconnect_clears_telemetry_corner_feedback_and_session_state() {
    let dir = unique_temp_dir("fda_m7_r4_rt");
    let config_store = ConfigStore::new(dir.join("config")).unwrap();
    config_store
        .save_settings(&AppSettings {
            simulator_source: "assetto_corsa".into(),
            tts_backend: "disabled".into(),
            tts_muted: true,
            ..AppSettings::default()
        })
        .unwrap();

    let running = Arc::new(AtomicBool::new(true));
    let mem_state = Arc::new(Mutex::new(MockMemState {
        open: false,
        open_calls: 0,
        close_calls: 0,
        snapshot: Some(make_raw_ac_snapshot(2, 1)),
    }));
    let mock_ac = AssettoCorsaAdapter::with_components(
        MockMem {
            state: Arc::clone(&mem_state),
        },
        MockMonitor {
            running: Arc::clone(&running),
        },
    );

    let rt = EngineerRuntime::initialize_in_dir(&dir).unwrap();
    rt.start_polling_with_adapter(Box::new(mock_ac));

    let deadline = Instant::now() + Duration::from_secs(3);
    while Instant::now() < deadline {
        let snap = rt.get_snapshot();
        if snap.connection_state == ConnectionState::Connected && snap.telemetry.is_some() {
            break;
        }
        thread::sleep(Duration::from_millis(25));
    }
    let connected_snap = rt.get_snapshot();
    assert_eq!(connected_snap.connection_state, ConnectionState::Connected);
    assert!(connected_snap.telemetry.is_some());

    // Simulate AC1 process exiting -> poller detects disconnect and clears active session state
    running.store(false, Ordering::SeqCst);
    let disconnect_deadline = Instant::now() + Duration::from_secs(2);
    while Instant::now() < disconnect_deadline {
        if rt.get_snapshot().connection_state == ConnectionState::Disconnected {
            break;
        }
        thread::sleep(Duration::from_millis(25));
    }
    let disconnected_snap = rt.get_snapshot();
    assert_eq!(
        disconnected_snap.connection_state,
        ConnectionState::Disconnected
    );
    assert!(disconnected_snap.telemetry.is_none());
    assert!(disconnected_snap.live_corner_feedback.is_none());
    assert!(disconnected_snap.available_compounds.is_empty());
    assert_eq!(disconnected_snap.compounds_source, DataQuality::Unavailable);

    rt.stop();
    let _ = fs::remove_dir_all(dir);
}
