//! Win32 virtual-key parser for Push-to-Talk keyboard hotkeys and modifier combinations.

use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    VK_ADD, VK_BACK, VK_CAPITAL, VK_CONTROL, VK_DECIMAL, VK_DELETE, VK_DIVIDE, VK_DOWN, VK_END,
    VK_ESCAPE, VK_F1, VK_HOME, VK_INSERT, VK_LEFT, VK_MENU, VK_MULTIPLY, VK_NEXT, VK_NUMLOCK,
    VK_NUMPAD0, VK_OEM_1, VK_OEM_2, VK_OEM_3, VK_OEM_4, VK_OEM_5, VK_OEM_6, VK_OEM_7,
    VK_OEM_COMMA, VK_OEM_MINUS, VK_OEM_PERIOD, VK_OEM_PLUS, VK_PAUSE, VK_PRIOR, VK_RETURN,
    VK_RIGHT, VK_SCROLL, VK_SHIFT, VK_SPACE, VK_SUBTRACT, VK_TAB, VK_UP,
};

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

#[cfg(test)]
mod tests {
    use super::*;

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
}
