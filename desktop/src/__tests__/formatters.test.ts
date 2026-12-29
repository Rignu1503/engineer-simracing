import { describe, expect, it } from "vitest";
import {
  formatDeltaSeconds,
  formatGear,
  formatLapTime,
  formatTimeClock,
  formatTimeRemaining,
  formatTrackName,
  raceFlagMeta,
  tempColorClass,
  wearBarColorClass,
} from "../utils/formatters";

describe("FDA telemetry formatters", () => {
  it("formats lap times accurately", () => {
    expect(formatLapTime(108456)).toBe("1:48.456");
    expect(formatLapTime(0)).toBe("--:--.---");
    expect(formatLapTime(null)).toBe("--:--.---");
  });

  it("formats gears matching canonical contract", () => {
    expect(formatGear(-1)).toBe("R");
    expect(formatGear(0)).toBe("N");
    expect(formatGear(4)).toBe("4");
  });

  it("formats pace deltas with explicit signs", () => {
    expect(formatDeltaSeconds(-320)).toBe("-0.32 s");
    expect(formatDeltaSeconds(450)).toBe("+0.45 s");
    expect(formatDeltaSeconds(null)).toBe("--");
  });

  it("formats remaining race time for MM:SS and H:MM:SS", () => {
    expect(formatTimeRemaining(0)).toBe("00:00");
    expect(formatTimeRemaining(59.9)).toBe("00:59");
    expect(formatTimeRemaining(125)).toBe("02:05");
    expect(formatTimeRemaining(3599)).toBe("59:59");
    expect(formatTimeRemaining(3600)).toBe("1:00:00");
    expect(formatTimeRemaining(5405)).toBe("1:30:05");
    expect(formatTimeRemaining(null)).toBe("--:--");
    expect(formatTimeRemaining(undefined)).toBe("--:--");
    expect(formatTimeRemaining(-10)).toBe("--:--");
    expect(formatTimeRemaining(Number.NaN)).toBe("--:--");
  });

  it("formats track names cleanly", () => {
    expect(formatTrackName("ks_monza")).toBe("ks monza");
    expect(formatTrackName("spa_francorchamps__gp")).toBe("spa francorchamps gp");
    expect(formatTrackName("  mugello_circuit  ")).toBe("mugello circuit");
    expect(formatTrackName("")).toBe("");
    expect(formatTrackName(undefined)).toBe("");
  });

  it("maps tyre temperature to semantic WCAG-compliant color classes", () => {
    expect(tempColorClass(null)).toBe("text-[var(--text-muted)]");
    expect(tempColorClass(67.9)).toBe("text-[#F59E0B]");
    expect(tempColorClass(68)).toBe("text-[#10B981]");
    expect(tempColorClass(85)).toBe("text-[#10B981]");
    expect(tempColorClass(91.9)).toBe("text-[#10B981]");
    expect(tempColorClass(92)).toBe("text-[#F59E0B]");
    expect(tempColorClass(101.9)).toBe("text-[#F59E0B]");
    expect(tempColorClass(102)).toBe("text-[#E10600]");
  });

  it("maps tyre wear percentages to semantic bar color classes", () => {
    expect(wearBarColorClass(null)).toBe("bg-transparent");
    expect(wearBarColorClass(69.9)).toBe("bg-[#E10600]");
    expect(wearBarColorClass(70)).toBe("bg-[#F59E0B]");
    expect(wearBarColorClass(84.9)).toBe("bg-[#F59E0B]");
    expect(wearBarColorClass(85)).toBe("bg-[#10B981]");
    expect(wearBarColorClass(100)).toBe("bg-[#10B981]");
  });

  it("maps race flags to Spanish metadata and ignores NONE/empty", () => {
    expect(raceFlagMeta(undefined)).toBeNull();
    expect(raceFlagMeta("")).toBeNull();
    expect(raceFlagMeta("NONE")).toBeNull();
    expect(raceFlagMeta(" none ")).toBeNull();
    expect(raceFlagMeta("UNKNOWN")).toBeNull();

    expect(raceFlagMeta("BLUE")).toMatchObject({ label: "Bandera Azul" });
    expect(raceFlagMeta(" yellow ")).toMatchObject({ label: "Bandera Amarilla" });
    expect(raceFlagMeta("BLACK")).toMatchObject({ label: "Bandera Negra" });
    expect(raceFlagMeta("WHITE")).toMatchObject({ label: "Bandera Blanca" });
    expect(raceFlagMeta("CHECKERED")).toMatchObject({ label: "Bandera a Cuadros" });
    expect(raceFlagMeta("PENALTY")).toMatchObject({ label: "Penalización" });
  });

  it("formats clock timestamps and guards non-finite inputs", () => {
    const ts = new Date(2026, 0, 15, 14, 5, 9).getTime();
    const expected = new Intl.DateTimeFormat("es-ES", {
      hour: "2-digit",
      minute: "2-digit",
      second: "2-digit",
    }).format(ts);

    expect(formatTimeClock(ts)).toBe(expected);
    expect(formatTimeClock(Number.NaN)).toBe("--:--:--");
    expect(formatTimeClock(Number.POSITIVE_INFINITY)).toBe("--:--:--");
  });
});
