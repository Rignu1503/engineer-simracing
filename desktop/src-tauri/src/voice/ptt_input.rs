//! Unified Push-to-Talk input listener (Win32 keyboard polling + winmm/XInput controllers).
//!
//! Never uses `RegisterHotKey`, so keys like `F8` remain available to Assetto Corsa.

use std::collections::HashMap;
use std::ffi::OsStr;
use std::mem::size_of;
use std::os::windows::ffi::OsStrExt;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, RwLock};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use windows_sys::Win32::Foundation::ERROR_SUCCESS;
use windows_sys::Win32::Media::Multimedia::{
    joyGetDevCapsW, joyGetPosEx, JOYCAPS_HASPOV, JOYCAPSW, JOYERR_NOERROR, JOYINFOEX,
    JOY_RETURNBUTTONS, JOY_RETURNPOV,
};
use windows_sys::Win32::System::Registry::{
    RegCloseKey, RegOpenKeyExW, RegQueryValueExW, HKEY, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE,
    KEY_READ, REG_SZ,
};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, VK_ADD, VK_BACK, VK_CAPITAL, VK_CONTROL, VK_DECIMAL, VK_DELETE, VK_DIVIDE,
    VK_DOWN, VK_END, VK_ESCAPE, VK_F1, VK_HOME, VK_INSERT, VK_LEFT, VK_MENU, VK_MULTIPLY, VK_NEXT,
    VK_NUMLOCK, VK_NUMPAD0, VK_OEM_1, VK_OEM_2, VK_OEM_3, VK_OEM_4, VK_OEM_5, VK_OEM_6, VK_OEM_7,
    VK_OEM_COMMA, VK_OEM_MINUS, VK_OEM_PERIOD, VK_OEM_PLUS, VK_PAUSE, VK_PRIOR, VK_RETURN,
    VK_RIGHT, VK_SCROLL, VK_SHIFT, VK_SPACE, VK_SUBTRACT, VK_TAB, VK_UP,
};
use windows_sys::Win32::UI::Input::XboxController::{
    XInputGetState, XINPUT_GAMEPAD_A, XINPUT_GAMEPAD_B, XINPUT_GAMEPAD_BACK,
    XINPUT_GAMEPAD_DPAD_DOWN, XINPUT_GAMEPAD_DPAD_LEFT, XINPUT_GAMEPAD_DPAD_RIGHT,
    XINPUT_GAMEPAD_DPAD_UP, XINPUT_GAMEPAD_LEFT_SHOULDER, XINPUT_GAMEPAD_LEFT_THUMB,
    XINPUT_GAMEPAD_RIGHT_SHOULDER, XINPUT_GAMEPAD_RIGHT_THUMB, XINPUT_GAMEPAD_START,
    XINPUT_GAMEPAD_X, XINPUT_GAMEPAD_Y, XINPUT_STATE,
};

use crate::core::models::{ControllerButtonBinding, ControllerDeviceInfo};

const PTT_POLL_INTERVAL: Duration = Duration::from_millis(20); // 50 Hz
const MAX_WINMM_JOYSTICKS: u32 = 16;
const MAX_XINPUT_SLOTS: u32 = 4;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ControllerRawState {
    pub device_id: String,
    pub device_name: String,
    pub joy_id: u32,
    pub button_count: u32,
    pub has_pov: bool,
    pub buttons_mask: u32,
    pub pov_deg: Option<u32>,
}

impl From<&ControllerRawState> for ControllerDeviceInfo {
    fn from(raw: &ControllerRawState) -> Self {
        Self {
            device_id: raw.device_id.clone(),
            device_name: raw.device_name.clone(),
            joy_id: raw.joy_id,
            button_count: raw.button_count,
            has_pov: raw.has_pov,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HotkeySpec {
    pub modifiers: Vec<u16>,
    pub vk: u16,
}

fn parse_modifier_vk(token: &str) -> Option<u16> {
    match token.to_ascii_lowercase().as_str() {
        "ctrl" | "control" | "commandorcontrol" | "cmdorctrl" => Some(VK_CONTROL),
        "alt" | "option" => Some(VK_MENU),
        "shift" => Some(VK_SHIFT),
        _ => None,
    }
}

fn parse_main_vk(token: &str) -> Option<u16> {
    let lower = token.to_ascii_lowercase();
    if let Some(rest) = lower.strip_prefix('f') {
        if let Ok(num) = rest.parse::<u16>() {
            if (1..=24).contains(&num) {
                return Some(VK_F1 + (num - 1));
            }
        }
    }

    if lower.len() == 1 {
        let ch = lower.as_bytes()[0];
        if ch.is_ascii_lowercase() {
            return Some(u16::from(ch.to_ascii_uppercase()));
        }
        if ch.is_ascii_digit() {
            return Some(u16::from(ch));
        }
    }

    if let Some(rest) = lower.strip_prefix("key") {
        if rest.len() == 1 {
            let ch = rest.as_bytes()[0];
            if ch.is_ascii_lowercase() {
                return Some(u16::from(ch.to_ascii_uppercase()));
            }
        }
    }

    if let Some(rest) = lower.strip_prefix("digit") {
        if rest.len() == 1 {
            let ch = rest.as_bytes()[0];
            if ch.is_ascii_digit() {
                return Some(u16::from(ch));
            }
        }
    }

    if let Some(rest) = lower.strip_prefix("numpad") {
        if rest.len() == 1 {
            let ch = rest.as_bytes()[0];
            if ch.is_ascii_digit() {
                return Some(VK_NUMPAD0 + u16::from(ch - b'0'));
            }
        }
    }

    match lower.as_str() {
        "space" | "spacebar" => Some(VK_SPACE),
        "insert" | "ins" => Some(VK_INSERT),
        "home" => Some(VK_HOME),
        "end" => Some(VK_END),
        "pageup" | "pgup" | "prior" => Some(VK_PRIOR),
        "pagedown" | "pgdn" | "next" => Some(VK_NEXT),
        "delete" | "del" => Some(VK_DELETE),
        "pause" | "break" => Some(VK_PAUSE),
        "scrolllock" | "scroll" => Some(VK_SCROLL),
        "capslock" => Some(VK_CAPITAL),
        "numlock" => Some(VK_NUMLOCK),
        "arrowup" | "up" => Some(VK_UP),
        "arrowdown" | "down" => Some(VK_DOWN),
        "arrowleft" | "left" => Some(VK_LEFT),
        "arrowright" | "right" => Some(VK_RIGHT),
        "numpadadd" => Some(VK_ADD),
        "numpadsubtract" => Some(VK_SUBTRACT),
        "numpadmultiply" => Some(VK_MULTIPLY),
        "numpaddivide" => Some(VK_DIVIDE),
        "numpaddecimal" => Some(VK_DECIMAL),
        "numpadenter" | "enter" | "return" => Some(VK_RETURN),
        "tab" => Some(VK_TAB),
        "backspace" => Some(VK_BACK),
        "escape" | "esc" => Some(VK_ESCAPE),
        "minus" | "-" => Some(VK_OEM_MINUS),
        "equal" | "=" => Some(VK_OEM_PLUS),
        "bracketleft" | "[" => Some(VK_OEM_4),
        "bracketright" | "]" => Some(VK_OEM_6),
        "semicolon" | ";" => Some(VK_OEM_1),
        "quote" | "'" => Some(VK_OEM_7),
        "backquote" | "`" => Some(VK_OEM_3),
        "backslash" | "\\" => Some(VK_OEM_5),
        "comma" | "," => Some(VK_OEM_COMMA),
        "period" | "." => Some(VK_OEM_PERIOD),
        "slash" | "/" => Some(VK_OEM_2),
        _ => None,
    }
}

pub fn parse_hotkey(s: &str) -> Result<HotkeySpec, String> {
    let trimmed = s.trim();
    if trimmed.is_empty() {
        return Err("La tecla Push-to-Talk no puede estar vacía.".to_string());
    }

    let tokens: Vec<&str> = trimmed.split('+').map(str::trim).collect();
    if tokens.iter().any(|t| t.is_empty()) {
        return Err(format!("La tecla «{trimmed}» no es válida para Push-to-Talk."));
    }

    let (mod_tokens, key_token) = tokens.split_at(tokens.len() - 1);
    let mut modifiers = Vec::with_capacity(mod_tokens.len());
    for token in mod_tokens {
        let Some(vk) = parse_modifier_vk(token) else {
            return Err(format!(
                "Modificador desconocido «{token}» en la tecla «{trimmed}»."
            ));
        };
        if !modifiers.contains(&vk) {
            modifiers.push(vk);
        }
    }

    let main = key_token[0];
    let Some(vk) = parse_main_vk(main) else {
        return Err(format!("La tecla «{trimmed}» no es válida para Push-to-Talk."));
    };

    Ok(HotkeySpec { modifiers, vk })
}

pub trait InputHardwareSampler: Send + Sync {
    fn is_hotkey_pressed(&self, spec: &HotkeySpec) -> bool;
    fn list_controllers(&self) -> Vec<ControllerDeviceInfo>;
    fn read_controller_states(&self) -> Vec<ControllerRawState>;
}

#[derive(Default)]
pub struct Win32InputSampler {
    oem_name_cache: Mutex<HashMap<(u16, u16), Option<String>>>,
}

impl Win32InputSampler {
    pub fn new() -> Self {
        Self::default()
    }

    fn resolve_oem_name(&self, vid: u16, pid: u16) -> Option<String> {
        if let Ok(cache) = self.oem_name_cache.lock() {
            if let Some(cached) = cache.get(&(vid, pid)) {
                return cached.clone();
            }
        }

        let resolved = query_registry_oem_name(vid, pid);
        if let Ok(mut cache) = self.oem_name_cache.lock() {
            if cache.len() >= 32 {
                cache.clear();
            }
            cache.insert((vid, pid), resolved.clone());
        }
        resolved
    }
}

fn to_wide_null(s: &str) -> Vec<u16> {
    OsStr::new(s).encode_wide().chain(std::iter::once(0)).collect()
}

fn utf16_slice_to_string(buf: &[u16]) -> String {
    let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    String::from_utf16_lossy(&buf[..end]).trim().to_string()
}

fn query_registry_oem_name_in_hive(root: HKEY, subkey: &[u16], value_name: &[u16]) -> Option<String> {
    unsafe {
        let mut hkey: HKEY = std::ptr::null_mut();
        if RegOpenKeyExW(root, subkey.as_ptr(), 0, KEY_READ, &mut hkey) != ERROR_SUCCESS {
            return None;
        }

        let mut reg_type: u32 = 0;
        let mut cb_data: u32 = 0;
        let query_len = RegQueryValueExW(
            hkey,
            value_name.as_ptr(),
            std::ptr::null(),
            &mut reg_type,
            std::ptr::null_mut(),
            &mut cb_data,
        );
        if query_len != ERROR_SUCCESS || reg_type != REG_SZ || cb_data == 0 {
            RegCloseKey(hkey);
            return None;
        }

        let word_len = (cb_data as usize).div_ceil(2) + 1;
        let mut buf = vec![0u16; word_len];
        let mut actual_bytes = cb_data;
        let query_val = RegQueryValueExW(
            hkey,
            value_name.as_ptr(),
            std::ptr::null(),
            &mut reg_type,
            buf.as_mut_ptr() as *mut u8,
            &mut actual_bytes,
        );
        RegCloseKey(hkey);

        if query_val != ERROR_SUCCESS || reg_type != REG_SZ {
            return None;
        }

        let name = utf16_slice_to_string(&buf);
        if name.is_empty() {
            None
        } else {
            Some(name)
        }
    }
}

fn query_registry_oem_name(vid: u16, pid: u16) -> Option<String> {
    if vid == 0 && pid == 0 {
        return None;
    }
    let subkey = format!(
        "System\\CurrentControlSet\\Control\\MediaProperties\\PrivateProperties\\Joystick\\OEM\\VID_{vid:04X}&PID_{pid:04X}"
    );
    let subkey_wide = to_wide_null(&subkey);
    let value_wide = to_wide_null("OEMName");

    query_registry_oem_name_in_hive(HKEY_CURRENT_USER, &subkey_wide, &value_wide)
        .or_else(|| query_registry_oem_name_in_hive(HKEY_LOCAL_MACHINE, &subkey_wide, &value_wide))
}

fn quantize_pov_deg(dw_pov: u32) -> u32 {
    (((dw_pov + 4500) / 9000) % 4) * 9000
}

fn xinput_state_to_raw(slot: u32, state: &XINPUT_STATE) -> ControllerRawState {
    let buttons = state.Gamepad.wButtons;
    let mut mask = 0u32;
    let mappings = [
        (XINPUT_GAMEPAD_A, 0),
        (XINPUT_GAMEPAD_B, 1),
        (XINPUT_GAMEPAD_X, 2),
        (XINPUT_GAMEPAD_Y, 3),
        (XINPUT_GAMEPAD_LEFT_SHOULDER, 4),
        (XINPUT_GAMEPAD_RIGHT_SHOULDER, 5),
        (XINPUT_GAMEPAD_BACK, 6),
        (XINPUT_GAMEPAD_START, 7),
        (XINPUT_GAMEPAD_LEFT_THUMB, 8),
        (XINPUT_GAMEPAD_RIGHT_THUMB, 9),
    ];
    for (flag, bit) in mappings {
        if (buttons & flag) != 0 {
            mask |= 1u32 << bit;
        }
    }

    let pov_deg = if (buttons & XINPUT_GAMEPAD_DPAD_UP) != 0 {
        Some(0)
    } else if (buttons & XINPUT_GAMEPAD_DPAD_RIGHT) != 0 {
        Some(9000)
    } else if (buttons & XINPUT_GAMEPAD_DPAD_DOWN) != 0 {
        Some(18000)
    } else if (buttons & XINPUT_GAMEPAD_DPAD_LEFT) != 0 {
        Some(27000)
    } else {
        None
    };

    ControllerRawState {
        device_id: format!("xinput_{slot}"),
        device_name: format!("Controlador XInput {}", slot + 1),
        joy_id: slot,
        button_count: 10,
        has_pov: true,
        buttons_mask: mask,
        pov_deg,
    }
}

impl InputHardwareSampler for Win32InputSampler {
    fn is_hotkey_pressed(&self, spec: &HotkeySpec) -> bool {
        unsafe {
            for &modifier in &spec.modifiers {
                if (GetAsyncKeyState(i32::from(modifier)) as u16 & 0x8000) == 0 {
                    return false;
                }
            }
            (GetAsyncKeyState(i32::from(spec.vk)) as u16 & 0x8000) != 0
        }
    }

    fn list_controllers(&self) -> Vec<ControllerDeviceInfo> {
        self.read_controller_states()
            .iter()
            .map(ControllerDeviceInfo::from)
            .collect()
    }

    fn read_controller_states(&self) -> Vec<ControllerRawState> {
        let mut states = Vec::new();

        for joy_id in 0..MAX_WINMM_JOYSTICKS {
            let mut caps: JOYCAPSW = unsafe { std::mem::zeroed() };
            let caps_res = unsafe {
                joyGetDevCapsW(joy_id as usize, &mut caps, size_of::<JOYCAPSW>() as u32)
            };
            if caps_res != JOYERR_NOERROR {
                continue;
            }

            let mut info: JOYINFOEX = unsafe { std::mem::zeroed() };
            info.dwSize = size_of::<JOYINFOEX>() as u32;
            info.dwFlags = (JOY_RETURNBUTTONS | JOY_RETURNPOV) as u32;
            let pos_res = unsafe { joyGetPosEx(joy_id, &mut info) };
            if pos_res != JOYERR_NOERROR {
                continue;
            }

            let w_mid = caps.wMid;
            let w_pid = caps.wPid;
            let sz_pname = caps.szPname;
            let w_num_buttons = caps.wNumButtons;
            let w_caps = caps.wCaps;
            let dw_buttons = info.dwButtons;
            let dw_pov = info.dwPOV;

            let device_id = format!("vid_{w_mid:04x}_pid_{w_pid:04x}");
            let device_name = self.resolve_oem_name(w_mid, w_pid).unwrap_or_else(|| {
                let pname = utf16_slice_to_string(&sz_pname);
                if pname.is_empty() {
                    format!("Controlador {joy_id}")
                } else {
                    pname
                }
            });
            let has_pov = (w_caps & JOYCAPS_HASPOV) != 0;
            let pov_deg = if has_pov && dw_pov != 0xFFFF && dw_pov < 36000 {
                Some(quantize_pov_deg(dw_pov))
            } else {
                None
            };

            states.push(ControllerRawState {
                device_id,
                device_name,
                joy_id,
                button_count: w_num_buttons.min(32),
                has_pov,
                buttons_mask: dw_buttons,
                pov_deg,
            });
        }

        // Fallback for XInput-only controllers not exposed by winmm.dll.
        if states.is_empty() {
            for slot in 0..MAX_XINPUT_SLOTS {
                let mut xstate: XINPUT_STATE = unsafe { std::mem::zeroed() };
                if unsafe { XInputGetState(slot, &mut xstate) } == ERROR_SUCCESS {
                    states.push(xinput_state_to_raw(slot, &xstate));
                }
            }
        }

        states
    }
}

/// Matches a controller binding by `device_id` first, using `joy_id` only to disambiguate
/// multiple identical devices (so bindings survive USB port / index renumbering).
pub fn matches_controller_binding(
    binding: &ControllerButtonBinding,
    states: &[ControllerRawState],
) -> bool {
    let matched_state = if !binding.device_id.is_empty() {
        let mut by_id = states.iter().filter(|s| s.device_id == binding.device_id);
        let first = by_id.next();
        let second = by_id.next();
        match (first, second) {
            (None, _) => None,
            (Some(only), None) => Some(only),
            (Some(first_match), Some(_)) => states
                .iter()
                .find(|s| s.device_id == binding.device_id && s.joy_id == binding.joy_id)
                .or(Some(first_match)),
        }
    } else {
        states.iter().find(|s| s.joy_id == binding.joy_id)
    };

    let Some(state) = matched_state else {
        return false;
    };

    if binding.is_pov {
        state.pov_deg.is_some() && state.pov_deg == binding.pov_value
    } else {
        binding.button_index >= 1
            && binding.button_index <= 32
            && (state.buttons_mask & (1u32 << (binding.button_index - 1))) != 0
    }
}

/// Polls controller states every 20 ms for a newly pressed button (`0 -> 1`) or neutral-to-cardinal
/// POV edge, ignoring buttons that were already held on entry.
pub fn capture_next_button(
    sampler: &dyn InputHardwareSampler,
    cancel_flag: &AtomicBool,
    timeout: Duration,
) -> Result<Option<ControllerButtonBinding>, String> {
    capture_next_button_with_interval(sampler, cancel_flag, timeout, PTT_POLL_INTERVAL)
}

pub(crate) fn capture_next_button_with_interval(
    sampler: &dyn InputHardwareSampler,
    cancel_flag: &AtomicBool,
    timeout: Duration,
    poll_interval: Duration,
) -> Result<Option<ControllerButtonBinding>, String> {
    let mut baselines: HashMap<(String, u32), (u32, Option<u32>)> = sampler
        .read_controller_states()
        .into_iter()
        .map(|s| ((s.device_id, s.joy_id), (s.buttons_mask, s.pov_deg)))
        .collect();

    let start = Instant::now();
    loop {
        if cancel_flag.load(Ordering::Relaxed) {
            return Ok(None);
        }

        let states = sampler.read_controller_states();
        for state in states {
            let key = (state.device_id.clone(), state.joy_id);
            let (prev_mask, prev_pov) = baselines.get(&key).copied().unwrap_or((0, None));

            let newly_pressed = state.buttons_mask & !prev_mask;
            if newly_pressed != 0 {
                let bit = newly_pressed.trailing_zeros();
                return Ok(Some(ControllerButtonBinding {
                    device_id: state.device_id,
                    device_name: state.device_name,
                    joy_id: state.joy_id,
                    button_index: bit + 1,
                    is_pov: false,
                    pov_value: None,
                }));
            }

            if prev_pov.is_none() {
                if let Some(pov) = state.pov_deg {
                    return Ok(Some(ControllerButtonBinding {
                        device_id: state.device_id,
                        device_name: state.device_name,
                        joy_id: state.joy_id,
                        button_index: 0,
                        is_pov: true,
                        pov_value: Some(pov),
                    }));
                }
            }

            baselines.insert(key, (state.buttons_mask, state.pov_deg));
        }

        if start.elapsed() >= timeout {
            return Ok(None);
        }
        thread::sleep(poll_interval);
    }
}

struct ListenerBindings {
    hotkey: Option<HotkeySpec>,
    controller: Option<ControllerButtonBinding>,
}

pub struct PttInputListener {
    sampler: Arc<dyn InputHardwareSampler>,
    bindings: Arc<RwLock<ListenerBindings>>,
    capture_paused: Arc<AtomicBool>,
    capture_cancel: Mutex<Option<Arc<AtomicBool>>>,
    stop_flag: Arc<AtomicBool>,
    worker: Mutex<Option<JoinHandle<()>>>,
}

impl PttInputListener {
    pub fn new(
        hotkey: String,
        controller: Option<ControllerButtonBinding>,
        on_press: Arc<dyn Fn() + Send + Sync>,
        on_release: Arc<dyn Fn() + Send + Sync>,
    ) -> Self {
        Self::with_sampler(
            Arc::new(Win32InputSampler::new()),
            hotkey,
            controller,
            on_press,
            on_release,
            PTT_POLL_INTERVAL,
        )
    }

    pub fn with_sampler(
        sampler: Arc<dyn InputHardwareSampler>,
        hotkey: String,
        controller: Option<ControllerButtonBinding>,
        on_press: Arc<dyn Fn() + Send + Sync>,
        on_release: Arc<dyn Fn() + Send + Sync>,
        poll_interval: Duration,
    ) -> Self {
        let bindings = Arc::new(RwLock::new(ListenerBindings {
            hotkey: parse_hotkey(&hotkey).ok(),
            controller,
        }));
        let capture_paused = Arc::new(AtomicBool::new(false));
        let stop_flag = Arc::new(AtomicBool::new(false));

        let sampler_bg = Arc::clone(&sampler);
        let bindings_bg = Arc::clone(&bindings);
        let paused_bg = Arc::clone(&capture_paused);
        let stop_bg = Arc::clone(&stop_flag);

        let worker = thread::Builder::new()
            .name("fda-ptt-input".into())
            .spawn(move || {
                let mut active_ptt = false;
                while !stop_bg.load(Ordering::Relaxed) {
                    if paused_bg.load(Ordering::Relaxed) {
                        if active_ptt {
                            active_ptt = false;
                            (on_release)();
                        }
                        thread::sleep(poll_interval);
                        continue;
                    }

                    let (hotkey_spec, controller_binding) = match bindings_bg.read() {
                        Ok(g) => (g.hotkey.clone(), g.controller.clone()),
                        Err(_) => (None, None),
                    };

                    let keyboard_down = hotkey_spec
                        .as_ref()
                        .is_some_and(|spec| sampler_bg.is_hotkey_pressed(spec));

                    let controller_down = if let Some(ref binding) = controller_binding {
                        let states = sampler_bg.read_controller_states();
                        matches_controller_binding(binding, &states)
                    } else {
                        false
                    };

                    let next_active = keyboard_down || controller_down;
                    if !active_ptt && next_active {
                        active_ptt = true;
                        (on_press)();
                    } else if active_ptt && !next_active {
                        active_ptt = false;
                        (on_release)();
                    }

                    thread::sleep(poll_interval);
                }
            })
            .ok();

        Self {
            sampler,
            bindings,
            capture_paused,
            capture_cancel: Mutex::new(None),
            stop_flag,
            worker: Mutex::new(worker),
        }
    }

    pub fn update_bindings(&self, hotkey: String, controller: Option<ControllerButtonBinding>) {
        if let Ok(mut guard) = self.bindings.write() {
            guard.hotkey = parse_hotkey(&hotkey).ok();
            guard.controller = controller;
        }
    }

    pub fn set_capture_paused(&self, paused: bool) {
        self.capture_paused.store(paused, Ordering::SeqCst);
    }

    pub fn capture_controller_button(
        &self,
        timeout: Duration,
    ) -> Result<Option<ControllerButtonBinding>, String> {
        let cancel_flag = Arc::new(AtomicBool::new(false));
        if let Ok(mut slot) = self.capture_cancel.lock() {
            if let Some(prev) = slot.replace(Arc::clone(&cancel_flag)) {
                prev.store(true, Ordering::SeqCst);
            }
        }
        capture_next_button(self.sampler.as_ref(), &cancel_flag, timeout)
    }

    pub fn cancel_controller_capture(&self) {
        if let Ok(slot) = self.capture_cancel.lock() {
            if let Some(flag) = slot.as_ref() {
                flag.store(true, Ordering::SeqCst);
            }
        }
    }

    pub fn stop(&self) {
        self.stop_flag.store(true, Ordering::SeqCst);
        self.cancel_controller_capture();
        if let Ok(mut slot) = self.worker.lock() {
            if let Some(handle) = slot.take() {
                let _ = handle.join();
            }
        }
    }
}

impl Drop for PttInputListener {
    fn drop(&mut self) {
        self.stop();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicUsize;

    struct MockSampler {
        pressed_vks: Mutex<Vec<u16>>,
        controllers: Mutex<Vec<ControllerRawState>>,
    }

    impl MockSampler {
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

    impl InputHardwareSampler for MockSampler {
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

    fn g920_state(joy_id: u32, buttons_mask: u32, pov_deg: Option<u32>) -> ControllerRawState {
        ControllerRawState {
            device_id: "vid_046d_pid_c262".to_string(),
            device_name: "Logitech G HUB G920 Driving Force Racing Wheel USB".to_string(),
            joy_id,
            button_count: 18,
            has_pov: true,
            buttons_mask,
            pov_deg,
        }
    }

    #[test]
    fn parses_case_insensitive_hotkeys_and_rejects_invalid_strings() {
        let f8_lower = parse_hotkey("f8").unwrap();
        let f8_upper = parse_hotkey("F8").unwrap();
        assert_eq!(f8_lower, f8_upper);
        assert_eq!(f8_lower.modifiers, Vec::<u16>::new());
        assert_eq!(f8_lower.vk, VK_F1 + 7);

        let combo = parse_hotkey("ctrl+shift+r").unwrap();
        assert_eq!(combo.modifiers, vec![VK_CONTROL, VK_SHIFT]);
        assert_eq!(combo.vk, u16::from(b'R'));

        assert_eq!(
            parse_hotkey("Alt+V").unwrap(),
            HotkeySpec {
                modifiers: vec![VK_MENU],
                vk: u16::from(b'V')
            }
        );
        assert_eq!(parse_hotkey("Space").unwrap().vk, VK_SPACE);
        assert_eq!(parse_hotkey("Numpad5").unwrap().vk, VK_NUMPAD0 + 5);
        assert_eq!(parse_hotkey("KeyV").unwrap().vk, u16::from(b'V'));
        assert_eq!(parse_hotkey("Digit1").unwrap().vk, u16::from(b'1'));
        assert_eq!(parse_hotkey("1").unwrap().vk, u16::from(b'1'));
        assert_eq!(parse_hotkey("ArrowUp").unwrap().vk, VK_UP);
        assert_eq!(parse_hotkey("Insert").unwrap().vk, VK_INSERT);
        assert_eq!(parse_hotkey("Home").unwrap().vk, VK_HOME);
        assert_eq!(parse_hotkey("End").unwrap().vk, VK_END);
        assert_eq!(parse_hotkey("PageUp").unwrap().vk, VK_PRIOR);
        assert_eq!(parse_hotkey("PageDown").unwrap().vk, VK_NEXT);
        assert_eq!(parse_hotkey("Pause").unwrap().vk, VK_PAUSE);
        assert_eq!(parse_hotkey("ScrollLock").unwrap().vk, VK_SCROLL);

        assert!(parse_hotkey("").is_err());
        assert!(parse_hotkey("Ctrl+").is_err());
        assert!(parse_hotkey("Ctrl+Shift").is_err());
        assert!(parse_hotkey("UnknownKey").is_err());
    }

    #[test]
    fn listener_fires_rising_and_falling_edges_for_keyboard_and_combos() {
        let sampler = Arc::new(MockSampler::new());
        let presses = Arc::new(AtomicUsize::new(0));
        let releases = Arc::new(AtomicUsize::new(0));

        let presses_cb = Arc::clone(&presses);
        let releases_cb = Arc::clone(&releases);
        let listener = PttInputListener::with_sampler(
            sampler.clone(),
            "f8".to_string(),
            None,
            Arc::new(move || {
                presses_cb.fetch_add(1, Ordering::SeqCst);
            }),
            Arc::new(move || {
                releases_cb.fetch_add(1, Ordering::SeqCst);
            }),
            Duration::from_millis(2),
        );

        sampler.set_pressed_vks(vec![VK_F1 + 7]);
        thread::sleep(Duration::from_millis(20));
        assert_eq!(presses.load(Ordering::SeqCst), 1);
        assert_eq!(releases.load(Ordering::SeqCst), 0);

        sampler.set_pressed_vks(vec![]);
        thread::sleep(Duration::from_millis(20));
        assert_eq!(presses.load(Ordering::SeqCst), 1);
        assert_eq!(releases.load(Ordering::SeqCst), 1);

        listener.update_bindings("Ctrl+Shift+R".to_string(), None);
        sampler.set_pressed_vks(vec![VK_CONTROL, u16::from(b'R')]); // Missing Shift
        thread::sleep(Duration::from_millis(20));
        assert_eq!(presses.load(Ordering::SeqCst), 1);

        sampler.set_pressed_vks(vec![VK_CONTROL, VK_SHIFT, u16::from(b'R')]);
        thread::sleep(Duration::from_millis(20));
        assert_eq!(presses.load(Ordering::SeqCst), 2);

        sampler.set_pressed_vks(vec![]);
        thread::sleep(Duration::from_millis(20));
        assert_eq!(releases.load(Ordering::SeqCst), 2);
    }

    #[test]
    fn listener_suppresses_triggers_when_capture_paused() {
        let sampler = Arc::new(MockSampler::new());
        let presses = Arc::new(AtomicUsize::new(0));
        let releases = Arc::new(AtomicUsize::new(0));

        let presses_cb = Arc::clone(&presses);
        let releases_cb = Arc::clone(&releases);
        let listener = PttInputListener::with_sampler(
            sampler.clone(),
            "F8".to_string(),
            None,
            Arc::new(move || {
                presses_cb.fetch_add(1, Ordering::SeqCst);
            }),
            Arc::new(move || {
                releases_cb.fetch_add(1, Ordering::SeqCst);
            }),
            Duration::from_millis(2),
        );

        listener.set_capture_paused(true);
        sampler.set_pressed_vks(vec![VK_F1 + 7]);
        thread::sleep(Duration::from_millis(20));
        assert_eq!(presses.load(Ordering::SeqCst), 0);

        sampler.set_pressed_vks(vec![]);
        listener.set_capture_paused(false);
        thread::sleep(Duration::from_millis(10));
        sampler.set_pressed_vks(vec![VK_F1 + 7]);
        thread::sleep(Duration::from_millis(20));
        assert_eq!(presses.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn capture_next_button_ignores_baseline_held_buttons_and_detects_new_edge() {
        let sampler = Arc::new(MockSampler::new());
        // Button 2 (bit 1) is already held down on entry (e.g., toggle switch)
        sampler.set_controllers(vec![g920_state(0, 1 << 1, None)]);

        let cancel = Arc::new(AtomicBool::new(false));
        let sampler_bg = Arc::clone(&sampler);
        let updater = thread::spawn(move || {
            thread::sleep(Duration::from_millis(15));
            // Keep button 2 held AND press button 5 (bit 4)
            sampler_bg.set_controllers(vec![g920_state(0, (1 << 1) | (1 << 4), None)]);
        });

        let captured = capture_next_button_with_interval(
            sampler.as_ref(),
            &cancel,
            Duration::from_millis(300),
            Duration::from_millis(2),
        )
        .unwrap()
        .expect("should capture button 5");
        updater.join().unwrap();

        assert_eq!(captured.device_id, "vid_046d_pid_c262");
        assert_eq!(captured.button_index, 5);
        assert!(!captured.is_pov);
        assert_eq!(captured.display_label(), "Logitech G HUB G · Botón 5");
    }

    #[test]
    fn matches_controller_binding_by_device_id_across_joy_id_renumbering() {
        let binding = ControllerButtonBinding {
            device_id: "vid_046d_pid_c262".to_string(),
            device_name: "Logitech G HUB G920 Driving Force Racing Wheel USB".to_string(),
            joy_id: 0,
            button_index: 5,
            is_pov: false,
            pov_value: None,
        };

        // Reconnected on joy_id = 3 after USB port change
        let renumbered = vec![g920_state(3, 1 << 4, None)];
        assert!(matches_controller_binding(&binding, &renumbered));

        // Wrong button pressed on renumbered device
        let wrong_btn = vec![g920_state(3, 1 << 2, None)];
        assert!(!matches_controller_binding(&binding, &wrong_btn));

        // Two identical devices: disambiguate using joy_id
        let two_identical = vec![
            g920_state(0, 0, None),
            g920_state(1, 1 << 4, None),
        ];
        assert!(!matches_controller_binding(&binding, &two_identical));
    }

    #[test]
    fn listener_fires_on_controller_button_and_pov_hat() {
        let sampler = Arc::new(MockSampler::new());
        let presses = Arc::new(AtomicUsize::new(0));
        let releases = Arc::new(AtomicUsize::new(0));

        let binding = ControllerButtonBinding {
            device_id: "vid_046d_pid_c262".to_string(),
            device_name: "Logitech G HUB G920".to_string(),
            joy_id: 0,
            button_index: 5,
            is_pov: false,
            pov_value: None,
        };

        let presses_cb = Arc::clone(&presses);
        let releases_cb = Arc::clone(&releases);
        let listener = PttInputListener::with_sampler(
            sampler.clone(),
            "F8".to_string(),
            Some(binding),
            Arc::new(move || {
                presses_cb.fetch_add(1, Ordering::SeqCst);
            }),
            Arc::new(move || {
                releases_cb.fetch_add(1, Ordering::SeqCst);
            }),
            Duration::from_millis(2),
        );

        sampler.set_controllers(vec![g920_state(2, 1 << 4, None)]);
        thread::sleep(Duration::from_millis(20));
        assert_eq!(presses.load(Ordering::SeqCst), 1);

        sampler.set_controllers(vec![g920_state(2, 0, None)]);
        thread::sleep(Duration::from_millis(20));
        assert_eq!(releases.load(Ordering::SeqCst), 1);

        listener.update_bindings(
            "F8".to_string(),
            Some(ControllerButtonBinding {
                device_id: "vid_046d_pid_c262".to_string(),
                device_name: "Logitech G HUB G920".to_string(),
                joy_id: 2,
                button_index: 0,
                is_pov: true,
                pov_value: Some(9000),
            }),
        );

        sampler.set_controllers(vec![g920_state(2, 0, Some(9000))]);
        thread::sleep(Duration::from_millis(20));
        assert_eq!(presses.load(Ordering::SeqCst), 2);
    }
}
