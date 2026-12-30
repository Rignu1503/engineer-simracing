//! Unified Push-to-Talk input listener orchestrating non-invasive keyboard and steering-wheel polling.
//!
//! Never uses `RegisterHotKey`, so keys like `F8` remain available to Assetto Corsa.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, RwLock};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use crate::core::models::ControllerButtonBinding;

pub use crate::voice::hotkey_parser::{parse_hotkey, HotkeySpec};
pub use crate::voice::win32_gamepad::{
    capture_next_button, matches_controller_binding, ControllerRawState, InputHardwareSampler,
    Win32InputSampler, PTT_POLL_INTERVAL,
};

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
    use crate::core::models::ControllerDeviceInfo;
    use crate::voice::win32_gamepad::capture_next_button_with_interval;
    use std::sync::atomic::AtomicUsize;
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{VK_CONTROL, VK_F1, VK_SHIFT};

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
        sampler.set_pressed_vks(vec![VK_CONTROL, u16::from(b'R')]);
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
        sampler.set_controllers(vec![g920_state(0, 1 << 1, None)]);

        let cancel = Arc::new(AtomicBool::new(false));
        let sampler_bg = Arc::clone(&sampler);
        let updater = thread::spawn(move || {
            thread::sleep(Duration::from_millis(15));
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

        let renumbered = vec![g920_state(3, 1 << 4, None)];
        assert!(matches_controller_binding(&binding, &renumbered));

        let wrong_btn = vec![g920_state(3, 1 << 2, None)];
        assert!(!matches_controller_binding(&binding, &wrong_btn));

        let two_identical = vec![g920_state(0, 0, None), g920_state(1, 1 << 4, None)];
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
