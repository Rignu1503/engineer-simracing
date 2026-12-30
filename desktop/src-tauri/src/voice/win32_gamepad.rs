//! Win32 non-invasive keyboard (`GetAsyncKeyState`) and steering-wheel/controller
//! (`winmm` DirectInput + `XInput`) hardware sampler and edge-triggered button capture.

use std::collections::HashMap;
use std::ffi::OsStr;
use std::mem::size_of;
use std::os::windows::ffi::OsStrExt;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use std::thread;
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
use windows_sys::Win32::UI::Input::KeyboardAndMouse::GetAsyncKeyState;
use windows_sys::Win32::UI::Input::XboxController::{
    XInputGetState, XINPUT_GAMEPAD_A, XINPUT_GAMEPAD_B, XINPUT_GAMEPAD_BACK,
    XINPUT_GAMEPAD_DPAD_DOWN, XINPUT_GAMEPAD_DPAD_LEFT, XINPUT_GAMEPAD_DPAD_RIGHT,
    XINPUT_GAMEPAD_DPAD_UP, XINPUT_GAMEPAD_LEFT_SHOULDER, XINPUT_GAMEPAD_LEFT_THUMB,
    XINPUT_GAMEPAD_RIGHT_SHOULDER, XINPUT_GAMEPAD_RIGHT_THUMB, XINPUT_GAMEPAD_START,
    XINPUT_GAMEPAD_X, XINPUT_GAMEPAD_Y, XINPUT_STATE,
};

use crate::core::models::{ControllerButtonBinding, ControllerDeviceInfo};
use crate::voice::hotkey_parser::HotkeySpec;

pub const PTT_POLL_INTERVAL: Duration = Duration::from_millis(20); // 50 Hz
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

fn query_registry_oem_name_in_hive(
    root: HKEY,
    subkey: &[u16],
    value_name: &[u16],
) -> Option<String> {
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
        (!name.is_empty()).then_some(name)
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
