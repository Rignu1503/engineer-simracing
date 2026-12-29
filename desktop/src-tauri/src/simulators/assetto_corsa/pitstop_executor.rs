//! Assetto Corsa (AC1) pit stop execution:
//! - `AssistedPitStopExecutor`: Safe checklist-only fallback.
//! - `AcQuickPitsExecutor`: Two-layer executor (NO in-game AC1 widget per R5):
//!   1. Atomic update of `[PRESET_0]` in `<Documents>\Assetto Corsa\setups\<car_model>\generic\last.sp`.
//!   2. Strictly guarded Win32 `SendInput` Quick Pits macro (`USE_MOUSE_PITSTOP=0`, Live on track, AC window focused).

use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

use crate::core::models::{PitExecutionMode, PitExecutionResult, PitStopPlan, SimStatus};
use crate::simulators::base::PitStopExecutor;

use super::car_data::{read_pitstop_ini, resolve_ac_documents_dir};

pub const AC1_PITSTOP_LIMITATION_NOTE: &str =
    "Assetto Corsa (AC1) no expone una API nativa en Shared Memory, UDP ni Python/CSP \
     para modificar directamente el menú Quick Pits. En el MVP opera en Modo Asistido Seguro: \
     prepara, valida y confirma el plan para que el piloto lo aplique sin pulsaciones a ciegas.";

pub const AC1_QUICK_PITS_NOTE: &str =
    "Actualiza el preset last.sp de Assetto Corsa (FUEL/COMPOUND) y aplica el menú Quick Pits \
     en pista mediante pulsaciones controladas cuando AC1 está activo en primer plano (USE_MOUSE_PITSTOP=0).";

pub struct AssistedPitStopExecutor;

fn build_pit_checklist(plan: &PitStopPlan) -> Vec<String> {
    let mut checklist = Vec::new();
    if let Some(lap) = plan.target_lap {
        checklist.push(format!("Entrar a boxes al final de la vuelta {lap}."));
    } else {
        checklist.push("Entrar a boxes en la próxima vuelta acordada.".to_string());
    }

    if plan.change_tyres {
        if let Some(ref compound) = plan.compound {
            checklist.push(format!("Seleccionar compuesto de neumáticos: {compound}."));
        } else {
            checklist.push("Confirmar cambio de los 4 neumáticos en Quick Pits.".to_string());
        }
    } else {
        checklist.push("Desactivar cambio de neumáticos (solo repostaje).".to_string());
    }

    if plan.refuel {
        checklist.push(format!(
            "Configurar combustible a añadir: {:.1} L.",
            plan.fuel_to_add_liters
        ));
    } else {
        checklist.push("Configurar combustible a añadir: 0.0 L.".to_string());
    }

    if plan.repair_bodywork {
        checklist.push("Activar reparación de carrocería/suspensión si hay daños.".to_string());
    }

    checklist.push("Respetar el limitador de pit lane antes de la línea de entrada.".to_string());
    checklist
}

impl PitStopExecutor for AssistedPitStopExecutor {
    fn mode(&self) -> PitExecutionMode {
        PitExecutionMode::AssistedSafe
    }

    fn note(&self) -> &'static str {
        AC1_PITSTOP_LIMITATION_NOTE
    }

    fn execute_confirmed_plan(&self, plan: &PitStopPlan) -> PitExecutionResult {
        let checklist = build_pit_checklist(plan);
        PitExecutionResult {
            succeeded: true,
            mode: self.mode(),
            message: "Parada confirmada en Modo Asistido Seguro. Aplica estos ajustes en el menú Quick Pits de Assetto Corsa.".to_string(),
            checklist,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum QuickPitKeyAction {
    Up,
    Down,
    Left,
    Right,
}

pub trait QuickPitsAutomationDriver: Send + Sync {
    fn is_ac_window_running(&self) -> bool;
    fn focus_ac_window_and_verify(&self) -> bool;
    fn send_quick_pits_sequence(&self, actions: &[QuickPitKeyAction]) -> Result<(), String>;
}

#[derive(Debug, Clone)]
pub struct PitExecutionContext {
    pub car_model: String,
    pub max_fuel_liters: f32,
    pub total_compounds: usize,
    pub ac_install_dir: String,
    pub sim_status: Option<SimStatus>,
    pub is_in_pit: bool,
    pub pitstop_auto_apply: bool,
    /// Assetto Corsa documents root (containing `setups/`). Defaults to `resolve_ac_documents_dir()`.
    pub documents_dir: Option<PathBuf>,
}

impl Default for PitExecutionContext {
    fn default() -> Self {
        Self {
            car_model: String::new(),
            max_fuel_liters: 100.0,
            total_compounds: 3,
            ac_install_dir: String::new(),
            sim_status: None,
            is_in_pit: false,
            pitstop_auto_apply: true,
            documents_dir: None,
        }
    }
}

pub struct Win32QuickPitsDriver {
    cancel_flag: Arc<AtomicBool>,
}

impl Default for Win32QuickPitsDriver {
    fn default() -> Self {
        Self {
            cancel_flag: Arc::new(AtomicBool::new(false)),
        }
    }
}

impl Win32QuickPitsDriver {
    pub fn with_cancel_flag(cancel_flag: Arc<AtomicBool>) -> Self {
        Self { cancel_flag }
    }

    #[cfg(windows)]
    fn find_ac_hwnd() -> Option<windows_sys::Win32::Foundation::HWND> {
        use std::collections::HashSet;
        use windows_sys::Win32::Foundation::{CloseHandle, BOOL, HWND, LPARAM};
        use windows_sys::Win32::System::Diagnostics::ToolHelp::{
            CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W,
            TH32CS_SNAPPROCESS,
        };
        use windows_sys::Win32::UI::WindowsAndMessaging::{
            EnumWindows, GetWindow, GetWindowThreadProcessId, IsWindowVisible, GW_OWNER,
        };

        let mut pids = HashSet::new();
        unsafe {
            let snap = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
            if snap != windows_sys::Win32::Foundation::INVALID_HANDLE_VALUE && !snap.is_null() {
                let mut entry: PROCESSENTRY32W = std::mem::zeroed();
                entry.dwSize = std::mem::size_of::<PROCESSENTRY32W>() as u32;
                if Process32FirstW(snap, &mut entry) != 0 {
                    loop {
                        let len = entry
                            .szExeFile
                            .iter()
                            .position(|&c| c == 0)
                            .unwrap_or(entry.szExeFile.len());
                        let name = String::from_utf16_lossy(&entry.szExeFile[..len]);
                        if name.eq_ignore_ascii_case("acs.exe")
                            || name.eq_ignore_ascii_case("acs_x86.exe")
                        {
                            pids.insert(entry.th32ProcessID);
                        }
                        if Process32NextW(snap, &mut entry) == 0 {
                            break;
                        }
                    }
                }
                CloseHandle(snap);
            }
        }

        if pids.is_empty() {
            return None;
        }

        struct SearchCtx {
            pids: HashSet<u32>,
            found: HWND,
        }

        unsafe extern "system" fn enum_cb(hwnd: HWND, lparam: LPARAM) -> BOOL {
            let ctx = &mut *(lparam as *mut SearchCtx);
            if IsWindowVisible(hwnd) == 0 {
                return 1;
            }
            if !GetWindow(hwnd, GW_OWNER).is_null() {
                return 1;
            }
            let mut pid: u32 = 0;
            GetWindowThreadProcessId(hwnd, &mut pid);
            if ctx.pids.contains(&pid) {
                ctx.found = hwnd;
                return 0;
            }
            1
        }

        let mut ctx = SearchCtx {
            pids,
            found: std::ptr::null_mut(),
        };
        unsafe {
            EnumWindows(Some(enum_cb), &mut ctx as *mut SearchCtx as LPARAM);
        }
        if ctx.found.is_null() {
            None
        } else {
            Some(ctx.found)
        }
    }

    #[cfg(windows)]
    fn send_single_key(vk: u16, key_up: bool) -> Result<(), String> {
        use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
            MapVirtualKeyW, SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT,
            KEYEVENTF_EXTENDEDKEY, KEYEVENTF_KEYUP, MAPVK_VK_TO_VSC,
        };

        let scan = unsafe { MapVirtualKeyW(vk as u32, MAPVK_VK_TO_VSC) as u16 };
        let mut flags = KEYEVENTF_EXTENDEDKEY;
        if key_up {
            flags |= KEYEVENTF_KEYUP;
        }
        let input = INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT {
                    wVk: vk,
                    wScan: scan,
                    dwFlags: flags,
                    time: 0,
                    dwExtraInfo: 0,
                },
            },
        };
        let sent = unsafe { SendInput(1, &input, std::mem::size_of::<INPUT>() as i32) };
        if sent == 0 {
            return Err("Win32 SendInput devolvió 0 eventos enviados.".to_string());
        }
        Ok(())
    }
}

impl QuickPitsAutomationDriver for Win32QuickPitsDriver {
    fn is_ac_window_running(&self) -> bool {
        #[cfg(windows)]
        {
            Self::find_ac_hwnd().is_some()
        }
        #[cfg(not(windows))]
        {
            false
        }
    }

    fn focus_ac_window_and_verify(&self) -> bool {
        #[cfg(windows)]
        {
            use windows_sys::Win32::UI::WindowsAndMessaging::{
                GetForegroundWindow, IsIconic, SetForegroundWindow, ShowWindow, SW_RESTORE,
            };

            let Some(hwnd) = Self::find_ac_hwnd() else {
                return false;
            };
            unsafe {
                if GetForegroundWindow() == hwnd {
                    return true;
                }
                if IsIconic(hwnd) != 0 {
                    ShowWindow(hwnd, SW_RESTORE);
                }
                SetForegroundWindow(hwnd);
            }
            thread::sleep(Duration::from_millis(65));
            unsafe { GetForegroundWindow() == hwnd }
        }
        #[cfg(not(windows))]
        {
            false
        }
    }

    fn send_quick_pits_sequence(&self, actions: &[QuickPitKeyAction]) -> Result<(), String> {
        #[cfg(windows)]
        {
            use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
                VK_DOWN, VK_LEFT, VK_RIGHT, VK_UP,
            };

            for action in actions {
                if self.cancel_flag.load(Ordering::SeqCst) {
                    return Err("Secuencia Quick Pits cancelada por el piloto.".to_string());
                }
                let vk = match action {
                    QuickPitKeyAction::Up => VK_UP,
                    QuickPitKeyAction::Down => VK_DOWN,
                    QuickPitKeyAction::Left => VK_LEFT,
                    QuickPitKeyAction::Right => VK_RIGHT,
                };
                Self::send_single_key(vk, false)?;
                thread::sleep(Duration::from_millis(18));
                Self::send_single_key(vk, true)?;
                thread::sleep(Duration::from_millis(14));
            }
            Ok(())
        }
        #[cfg(not(windows))]
        {
            let _ = actions;
            Err("SendInput solo está disponible en Windows.".to_string())
        }
    }
}

pub struct AcQuickPitsExecutor {
    driver: Arc<dyn QuickPitsAutomationDriver>,
    in_flight: Mutex<()>,
    cancel_flag: Arc<AtomicBool>,
}

impl Default for AcQuickPitsExecutor {
    fn default() -> Self {
        Self::new_win32()
    }
}

impl AcQuickPitsExecutor {
    pub fn new_win32() -> Self {
        let cancel_flag = Arc::new(AtomicBool::new(false));
        let driver = Arc::new(Win32QuickPitsDriver::with_cancel_flag(Arc::clone(
            &cancel_flag,
        )));
        Self {
            driver,
            in_flight: Mutex::new(()),
            cancel_flag,
        }
    }

    pub fn with_driver(driver: Arc<dyn QuickPitsAutomationDriver>) -> Self {
        Self {
            driver,
            in_flight: Mutex::new(()),
            cancel_flag: Arc::new(AtomicBool::new(false)),
        }
    }

    pub fn cancel_active(&self) {
        self.cancel_flag.store(true, Ordering::SeqCst);
    }

    pub fn build_quick_pits_sequence(
        plan: &PitStopPlan,
        ctx: &PitExecutionContext,
        presets_count: u32,
    ) -> Vec<QuickPitKeyAction> {
        let mut actions = Vec::new();

        // Wake Quick Pits (VK_UP) and clamp cursor to the very top row (VK_UP x 17).
        // In AC1 FORM_PITSTOP:
        // - When PRESETS_COUNT > 1 (default 3), all preset tabs [ 1 | 2 | 3 ] live on
        //   ONE single horizontal row (Row 0), NOT `presets_count` vertical rows.
        //   Row 1 is ADD LITERS, Row 2 is COMPOUND, Row 3+ are COLD PRESSURES.
        // - When PRESETS_COUNT <= 1, Row 0 is directly ADD LITERS.
        actions.extend(std::iter::repeat_n(QuickPitKeyAction::Up, 18));

        if presets_count > 1 {
            // Select Preset 1 ([PRESET_0]) deterministically on the horizontal PRESETS row,
            // then step down 1 single row onto ADD LITERS.
            actions.extend(std::iter::repeat_n(
                QuickPitKeyAction::Left,
                presets_count as usize,
            ));
            actions.push(QuickPitKeyAction::Down);
        }

        // Row: ADD LITERS — clamp to +0, then step right to target liters.
        let reset_fuel_steps = ctx.max_fuel_liters.ceil().clamp(10.0, 150.0) as usize;
        actions.extend(std::iter::repeat_n(
            QuickPitKeyAction::Left,
            reset_fuel_steps,
        ));
        let target_liters = if plan.refuel {
            plan.fuel_to_add_liters.round().max(0.0) as usize
        } else {
            0
        };
        actions.extend(std::iter::repeat_n(QuickPitKeyAction::Right, target_liters));

        // Step down 1 row onto COMPOUND, reset to NO CHANGE (-1), then select compound_index.
        actions.push(QuickPitKeyAction::Down);
        let reset_compound_steps = ctx.total_compounds.max(1) + 1;
        actions.extend(std::iter::repeat_n(
            QuickPitKeyAction::Left,
            reset_compound_steps,
        ));
        if plan.change_tyres {
            if let Some(idx) = plan.compound_index {
                actions.extend(std::iter::repeat_n(QuickPitKeyAction::Right, idx + 1));
            }
        }

        // Optional bodywork/suspension/engine repairs at bottom of FORM_PITSTOP.
        if plan.repair_bodywork {
            actions.extend(std::iter::repeat_n(QuickPitKeyAction::Down, 20));
            actions.push(QuickPitKeyAction::Right); // ENGINE -> YES
            actions.push(QuickPitKeyAction::Up);
            actions.push(QuickPitKeyAction::Right); // SUSPENSION -> YES
            actions.push(QuickPitKeyAction::Up);
            actions.push(QuickPitKeyAction::Right); // BODY -> YES
        }

        // Park the cursor back on ADD LITERS so the pilot immediately sees +L and COMPOUND.
        actions.extend(std::iter::repeat_n(QuickPitKeyAction::Up, 18));
        if presets_count > 1 {
            actions.push(QuickPitKeyAction::Down);
        }

        actions
    }

    pub fn update_last_sp_preset(
        plan: &PitStopPlan,
        ctx: &PitExecutionContext,
    ) -> Result<PathBuf, String> {
        let car = ctx.car_model.trim();
        if car.is_empty() || car.contains("..") || car.contains('/') || car.contains('\\') {
            return Err("Modelo de vehículo no válido para escribir last.sp.".to_string());
        }
        let ac_docs = ctx
            .documents_dir
            .clone()
            .or_else(resolve_ac_documents_dir)
            .ok_or_else(|| {
                "No se pudo localizar la carpeta Documentos\\Assetto Corsa.".to_string()
            })?;

        let generic_dir = ac_docs.join("setups").join(car).join("generic");
        fs::create_dir_all(&generic_dir)
            .map_err(|e| format!("No se pudo crear directorio generic para last.sp: {e}"))?;
        let last_sp_path = generic_dir.join("last.sp");

        let fuel_val = if plan.refuel {
            plan.fuel_to_add_liters.round().max(0.0) as i32
        } else {
            0
        };
        let compound_val = if plan.change_tyres {
            plan.compound_index.map(|i| i as i32).unwrap_or(-1)
        } else {
            -1
        };

        let existing = fs::read_to_string(&last_sp_path).ok();
        let updated_ini = render_updated_last_sp(existing.as_deref(), fuel_val, compound_val);

        let tmp_path = generic_dir.join(format!("last.sp.tmp.{}", std::process::id()));
        fs::write(&tmp_path, updated_ini.as_bytes())
            .map_err(|e| format!("No se pudo escribir archivo temporal last.sp: {e}"))?;
        if let Err(e) = fs::rename(&tmp_path, &last_sp_path) {
            let _ = fs::remove_file(&tmp_path);
            return Err(format!("No se pudo reemplazar last.sp atómicamente: {e}"));
        }

        Ok(last_sp_path)
    }

    pub fn execute_with_context(
        &self,
        plan: &PitStopPlan,
        ctx: &PitExecutionContext,
    ) -> PitExecutionResult {
        let _flight_guard = self
            .in_flight
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        self.cancel_flag.store(false, Ordering::SeqCst);

        let checklist = build_pit_checklist(plan);
        let mode = if ctx.pitstop_auto_apply {
            PitExecutionMode::QuickPitsExperimental
        } else {
            PitExecutionMode::AssistedSafe
        };

        let fuel_int = if plan.refuel {
            plan.fuel_to_add_liters.round().max(0.0) as i32
        } else {
            0
        };
        let compound_int = if plan.change_tyres {
            plan.compound_index.map(|i| i as i32).unwrap_or(-1)
        } else {
            -1
        };

        let last_sp_result = Self::update_last_sp_preset(plan, ctx);
        let last_sp_summary = match &last_sp_result {
            Ok(_) => format!("Preset last.sp actualizado (FUEL={fuel_int}, COMPOUND={compound_int})"),
            Err(err) => format!("No se pudo escribir last.sp ({err})"),
        };

        if !ctx.pitstop_auto_apply {
            return PitExecutionResult {
                succeeded: true,
                mode,
                message: format!(
                    "{last_sp_summary}. Modo Asistido Seguro activo: aplica estos ajustes en Quick Pits."
                ),
                checklist,
            };
        }

        let pit_ini = read_pitstop_ini(&ctx.ac_install_dir);
        if pit_ini.use_mouse_pitstop == Some(true) {
            return PitExecutionResult {
                succeeded: true,
                mode,
                message: format!(
                    "{last_sp_summary}. Quick Pits en vivo no aplicado porque USE_MOUSE_PITSTOP=1 en pitstop.ini."
                ),
                checklist,
            };
        }

        if ctx.sim_status != Some(SimStatus::Live) || ctx.is_in_pit {
            return PitExecutionResult {
                succeeded: true,
                mode,
                message: format!(
                    "{last_sp_summary}. Quick Pits en vivo no aplicado porque AC1 no estaba en pista en vivo (pausa o dentro del box)."
                ),
                checklist,
            };
        }

        if !self.driver.is_ac_window_running() {
            return PitExecutionResult {
                succeeded: true,
                mode,
                message: format!(
                    "{last_sp_summary}. Quick Pits en vivo no aplicado porque la ventana de Assetto Corsa no está abierta."
                ),
                checklist,
            };
        }

        if !self.driver.focus_ac_window_and_verify() {
            return PitExecutionResult {
                succeeded: true,
                mode,
                message: format!(
                    "{last_sp_summary}. Quick Pits en vivo no aplicado porque no se pudo verificar Assetto Corsa en primer plano."
                ),
                checklist,
            };
        }

        let presets_count = pit_ini.effective_presets_count();
        let actions = Self::build_quick_pits_sequence(plan, ctx, presets_count);
        match self.driver.send_quick_pits_sequence(&actions) {
            Ok(()) => {
                let comp_label = if plan.change_tyres {
                    plan.compound.as_deref().unwrap_or("sin especificar")
                } else {
                    "NO CHANGE"
                };
                PitExecutionResult {
                    succeeded: true,
                    mode,
                    message: format!(
                        "{last_sp_summary}. Quick Pits en vivo aplicado en Assetto Corsa (+{fuel_int} L, {comp_label})."
                    ),
                    checklist,
                }
            }
            Err(err) => PitExecutionResult {
                succeeded: true,
                mode,
                message: format!(
                    "{last_sp_summary}. Quick Pits en vivo interrumpido ({err})."
                ),
                checklist,
            },
        }
    }
}

impl PitStopExecutor for AcQuickPitsExecutor {
    fn mode(&self) -> PitExecutionMode {
        PitExecutionMode::QuickPitsExperimental
    }

    fn note(&self) -> &'static str {
        AC1_QUICK_PITS_NOTE
    }

    fn execute_confirmed_plan(&self, plan: &PitStopPlan) -> PitExecutionResult {
        self.execute_with_context(plan, &PitExecutionContext::default())
    }
}

fn render_updated_last_sp(existing: Option<&str>, fuel_val: i32, compound_val: i32) -> String {
    let Some(raw) = existing else {
        return format!(
            "[PRESET_0]\r\nFUEL={fuel_val}\r\nCOMPOUND={compound_val}\r\n\
             [PRESET_1]\r\nFUEL=0\r\nCOMPOUND=-1\r\n\
             [PRESET_2]\r\nFUEL=0\r\nCOMPOUND=-1\r\n"
        );
    };

    let line_sep = if raw.contains("\r\n") { "\r\n" } else { "\n" };
    let mut out_lines: Vec<String> = Vec::new();
    let mut in_preset_0 = false;
    let mut saw_preset_0 = false;
    let mut saw_fuel = false;
    let mut saw_compound = false;

    for raw_line in raw.lines() {
        let trimmed = raw_line.trim();
        if trimmed.starts_with('[') && trimmed.ends_with(']') {
            if in_preset_0 {
                if !saw_fuel {
                    out_lines.push(format!("FUEL={fuel_val}"));
                    saw_fuel = true;
                }
                if !saw_compound {
                    out_lines.push(format!("COMPOUND={compound_val}"));
                    saw_compound = true;
                }
            }
            let sec = trimmed[1..trimmed.len() - 1].trim();
            in_preset_0 = sec.eq_ignore_ascii_case("PRESET_0");
            if in_preset_0 {
                saw_preset_0 = true;
            }
            out_lines.push(raw_line.trim_end_matches('\r').to_string());
            continue;
        }

        if in_preset_0 {
            if let Some((key, _)) = trimmed.split_once('=') {
                if key.trim().eq_ignore_ascii_case("FUEL") {
                    out_lines.push(format!("FUEL={fuel_val}"));
                    saw_fuel = true;
                    continue;
                }
                if key.trim().eq_ignore_ascii_case("COMPOUND") {
                    out_lines.push(format!("COMPOUND={compound_val}"));
                    saw_compound = true;
                    continue;
                }
            }
        }

        out_lines.push(raw_line.trim_end_matches('\r').to_string());
    }

    if in_preset_0 {
        if !saw_fuel {
            out_lines.push(format!("FUEL={fuel_val}"));
        }
        if !saw_compound {
            out_lines.push(format!("COMPOUND={compound_val}"));
        }
    }

    if !saw_preset_0 {
        let mut prefix = vec![
            "[PRESET_0]".to_string(),
            format!("FUEL={fuel_val}"),
            format!("COMPOUND={compound_val}"),
        ];
        prefix.extend(out_lines);
        out_lines = prefix;
    }

    let mut joined = out_lines.join(line_sep);
    joined.push_str(line_sep);
    joined
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::models::PitStopStatus;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn unique_temp_dir(prefix: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("{prefix}_{nanos}"));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    struct MockQuickPitsDriver {
        running: bool,
        focused: bool,
        sent_sequences: Mutex<Vec<Vec<QuickPitKeyAction>>>,
    }

    impl MockQuickPitsDriver {
        fn new(running: bool, focused: bool) -> Self {
            Self {
                running,
                focused,
                sent_sequences: Mutex::new(Vec::new()),
            }
        }
    }

    impl QuickPitsAutomationDriver for MockQuickPitsDriver {
        fn is_ac_window_running(&self) -> bool {
            self.running
        }

        fn focus_ac_window_and_verify(&self) -> bool {
            self.focused
        }

        fn send_quick_pits_sequence(&self, actions: &[QuickPitKeyAction]) -> Result<(), String> {
            self.sent_sequences
                .lock()
                .unwrap()
                .push(actions.to_vec());
            Ok(())
        }
    }

    fn sample_plan(compound: &str, compound_index: Option<usize>, fuel: f32) -> PitStopPlan {
        PitStopPlan {
            plan_id: Some("p1".into()),
            status: PitStopStatus::AwaitingConfirmation,
            execution_mode: PitExecutionMode::QuickPitsExperimental,
            compound: Some(compound.into()),
            compound_index,
            is_compound_verified: true,
            fuel_to_add_liters: fuel,
            projected_fuel_after_stop_liters: Some(50.0),
            change_tyres: true,
            refuel: true,
            repair_bodywork: false,
            target_lap: Some(10),
            checklist: Vec::new(),
            warnings: Vec::new(),
            confirmation_prompt: None,
            execution_note: None,
            updated_at_ms: 1,
        }
    }

    #[test]
    fn updates_last_sp_atomically_preserving_other_presets_and_pressures() {
        let root = unique_temp_dir("fda_last_sp");
        let generic = root.join("setups/abarth500/generic");
        fs::create_dir_all(&generic).unwrap();
        let last_sp = generic.join("last.sp");
        fs::write(
            &last_sp,
            "[PRESET_0]\r\nFUEL=0\r\nCOMPOUND=-1\r\nPRESSURE_LF=32\r\nPRESSURE_RF=32\r\nPRESSURE_LR=30\r\nPRESSURE_RR=30\r\n\
             [PRESET_1]\r\nFUEL=15\r\nCOMPOUND=0\r\nPRESSURE_LF=31\r\n\
             [PRESET_2]\r\nFUEL=0\r\nCOMPOUND=-1\r\n",
        )
        .unwrap();

        let driver = Arc::new(MockQuickPitsDriver::new(true, true));
        let executor = AcQuickPitsExecutor::with_driver(driver.clone());
        let plan = sample_plan("Medium", Some(1), 32.0);
        let ctx = PitExecutionContext {
            car_model: "abarth500".into(),
            max_fuel_liters: 45.0,
            total_compounds: 3,
            ac_install_dir: root.to_string_lossy().into_owned(),
            sim_status: Some(SimStatus::Live),
            is_in_pit: false,
            pitstop_auto_apply: true,
            documents_dir: Some(root.clone()),
        };

        let result = executor.execute_with_context(&plan, &ctx);
        assert!(result.succeeded);
        assert_eq!(result.mode, PitExecutionMode::QuickPitsExperimental);
        assert!(result.message.contains("Quick Pits en vivo aplicado"));

        let updated = fs::read_to_string(&last_sp).unwrap();
        assert!(updated.contains("[PRESET_0]\r\nFUEL=32\r\nCOMPOUND=1\r\nPRESSURE_LF=32"));
        assert!(updated.contains("[PRESET_1]\r\nFUEL=15\r\nCOMPOUND=0\r\nPRESSURE_LF=31"));
        assert!(updated.contains("[PRESET_2]\r\nFUEL=0\r\nCOMPOUND=-1"));

        // Verify deterministic Quick Pits key sequence
        let seqs = driver.sent_sequences.lock().unwrap();
        assert_eq!(seqs.len(), 1);
        let seq = &seqs[0];
        // Starts with 18 Up (wake + top clamp), 3 Left (select Preset 1 on horizontal PRESETS row),
        // then 1 SINGLE Down onto ADD LITERS (NOT 3 Down, which previously landed on COLD PRESSURE LF!).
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
        // 45 Left to reset ADD LITERS, then 32 Right
        assert!(seq[22..67].iter().all(|&a| a == QuickPitKeyAction::Left));
        assert!(seq[67..99].iter().all(|&a| a == QuickPitKeyAction::Right));
        // 1 Down to COMPOUND, 4 Left to NO CHANGE, 2 Right to index 1
        assert_eq!(seq[99], QuickPitKeyAction::Down);
        assert!(seq[100..104].iter().all(|&a| a == QuickPitKeyAction::Left));
        assert_eq!(
            &seq[104..106],
            &[QuickPitKeyAction::Right, QuickPitKeyAction::Right]
        );
        // Parks cursor back on ADD LITERS (18 Up + 1 Down)
        assert!(seq[106..124].iter().all(|&a| a == QuickPitKeyAction::Up));
        assert_eq!(seq[124], QuickPitKeyAction::Down);
        assert_eq!(seq.len(), 125);

        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn aborts_send_input_when_paused_in_pit_unfocused_or_mouse_pitstop() {
        let root = unique_temp_dir("fda_pit_guards");
        let cfg_dir = root.join("system/cfg");
        fs::create_dir_all(&cfg_dir).unwrap();
        fs::write(
            cfg_dir.join("pitstop.ini"),
            "[SETTINGS]\nUSE_MOUSE_PITSTOP=0\nPRESETS_COUNT=3\n",
        )
        .unwrap();

        let plan = sample_plan("Soft", Some(0), 18.0);

        // 1. Paused -> aborts SendInput, writes last.sp, honest message
        let driver = Arc::new(MockQuickPitsDriver::new(true, true));
        let executor = AcQuickPitsExecutor::with_driver(driver.clone());
        let res_paused = executor.execute_with_context(
            &plan,
            &PitExecutionContext {
                car_model: "gt3".into(),
                sim_status: Some(SimStatus::Pause),
                documents_dir: Some(root.clone()),
                ac_install_dir: root.to_string_lossy().into_owned(),
                ..Default::default()
            },
        );
        assert!(driver.sent_sequences.lock().unwrap().is_empty());
        assert!(res_paused.message.contains("last.sp actualizado"));
        assert!(res_paused.message.contains("no aplicado"));

        // 2. In pit box -> aborts SendInput
        let res_in_pit = executor.execute_with_context(
            &plan,
            &PitExecutionContext {
                car_model: "gt3".into(),
                sim_status: Some(SimStatus::Live),
                is_in_pit: true,
                documents_dir: Some(root.clone()),
                ac_install_dir: root.to_string_lossy().into_owned(),
                ..Default::default()
            },
        );
        assert!(driver.sent_sequences.lock().unwrap().is_empty());
        assert!(res_in_pit.message.contains("no aplicado"));

        // 3. Cannot focus AC1 -> aborts SendInput
        let unfocused_driver = Arc::new(MockQuickPitsDriver::new(true, false));
        let unfocused_exec = AcQuickPitsExecutor::with_driver(unfocused_driver.clone());
        let res_unfocused = unfocused_exec.execute_with_context(
            &plan,
            &PitExecutionContext {
                car_model: "gt3".into(),
                sim_status: Some(SimStatus::Live),
                is_in_pit: false,
                documents_dir: Some(root.clone()),
                ac_install_dir: root.to_string_lossy().into_owned(),
                ..Default::default()
            },
        );
        assert!(unfocused_driver.sent_sequences.lock().unwrap().is_empty());
        assert!(res_unfocused.message.contains("primer plano"));

        // 4. USE_MOUSE_PITSTOP=1 -> aborts SendInput
        fs::write(
            cfg_dir.join("pitstop.ini"),
            "[SETTINGS]\nUSE_MOUSE_PITSTOP=1\nPRESETS_COUNT=3\n",
        )
        .unwrap();
        let res_mouse = executor.execute_with_context(
            &plan,
            &PitExecutionContext {
                car_model: "gt3".into(),
                sim_status: Some(SimStatus::Live),
                is_in_pit: false,
                documents_dir: Some(root.clone()),
                ac_install_dir: root.to_string_lossy().into_owned(),
                ..Default::default()
            },
        );
        assert!(driver.sent_sequences.lock().unwrap().is_empty());
        assert!(res_mouse.message.contains("USE_MOUSE_PITSTOP=1"));

        let _ = fs::remove_dir_all(root);
    }
}
