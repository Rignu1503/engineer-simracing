/**
 * Converts a browser KeyboardEvent into a Tauri global-shortcut accelerator string
 * (e.g. "F8", "Ctrl+Shift+R", "Alt+V", "Numpad5"). Returns null for modifier-only presses
 * or keys that the Windows global hotkey API cannot register.
 */
const MODIFIER_KEYS = new Set(["Control", "Shift", "Alt", "Meta", "AltGraph"]);

function mainKeyFromCode(code: string): string | null {
  if (/^F([1-9]|1[0-9]|2[0-4])$/.test(code)) return code;
  if (/^Key[A-Z]$/.test(code)) return code.slice(3);
  if (/^Digit[0-9]$/.test(code)) return code.slice(5);
  if (/^Numpad[0-9]$/.test(code)) return code;
  const named: Record<string, string> = {
    Space: "Space",
    Insert: "Insert",
    Home: "Home",
    End: "End",
    PageUp: "PageUp",
    PageDown: "PageDown",
    Pause: "Pause",
    ScrollLock: "ScrollLock",
    ArrowUp: "ArrowUp",
    ArrowDown: "ArrowDown",
    ArrowLeft: "ArrowLeft",
    ArrowRight: "ArrowRight",
    NumpadAdd: "NumpadAdd",
    NumpadSubtract: "NumpadSubtract",
    NumpadMultiply: "NumpadMultiply",
    NumpadDivide: "NumpadDivide",
    NumpadDecimal: "NumpadDecimal",
    NumpadEnter: "NumpadEnter",
  };
  return named[code] ?? null;
}

export function acceleratorFromKeyboardEvent(event: {
  key: string;
  code: string;
  ctrlKey: boolean;
  shiftKey: boolean;
  altKey: boolean;
}): string | null {
  if (MODIFIER_KEYS.has(event.key)) return null;
  const main = mainKeyFromCode(event.code);
  if (!main) return null;
  const parts: string[] = [];
  if (event.ctrlKey) parts.push("Ctrl");
  if (event.altKey) parts.push("Alt");
  if (event.shiftKey) parts.push("Shift");
  parts.push(main);
  return parts.join("+");
}

/** True when the accelerator is a bare letter/digit/space that would hijack normal typing. */
export function isTypingKey(accelerator: string): boolean {
  return /^([A-Z0-9]|Space)$/.test(accelerator);
}
