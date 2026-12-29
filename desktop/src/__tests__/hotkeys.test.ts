import { describe, expect, it } from "vitest";
import { acceleratorFromKeyboardEvent, isTypingKey } from "../utils/hotkeys";

function ev(key: string, code: string, mods: Partial<{ ctrlKey: boolean; shiftKey: boolean; altKey: boolean }> = {}) {
  return { key, code, ctrlKey: false, shiftKey: false, altKey: false, ...mods };
}

describe("PTT hotkey capture", () => {
  it("maps function keys, letters, digits and numpad to Tauri accelerators", () => {
    expect(acceleratorFromKeyboardEvent(ev("F8", "F8"))).toBe("F8");
    expect(acceleratorFromKeyboardEvent(ev("r", "KeyR", { ctrlKey: true, shiftKey: true }))).toBe(
      "Ctrl+Shift+R",
    );
    expect(acceleratorFromKeyboardEvent(ev("5", "Numpad5"))).toBe("Numpad5");
    expect(acceleratorFromKeyboardEvent(ev("v", "KeyV", { altKey: true }))).toBe("Alt+V");
  });

  it("ignores modifier-only presses and unsupported keys", () => {
    expect(acceleratorFromKeyboardEvent(ev("Shift", "ShiftLeft", { shiftKey: true }))).toBeNull();
    expect(acceleratorFromKeyboardEvent(ev("Dead", "BracketLeft"))).toBeNull();
  });

  it("flags bare typing keys", () => {
    expect(isTypingKey("V")).toBe(true);
    expect(isTypingKey("F8")).toBe(false);
    expect(isTypingKey("Ctrl+V")).toBe(false);
  });
});
