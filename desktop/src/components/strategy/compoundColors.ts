export interface CompoundVisualStyle {
  badgeBg: string;
  badgeBorder: string;
  badgeText: string;
  barFill: string;
  strokeHex: string;
  shortCode: string;
}

export function getCompoundStyle(compound: string): CompoundVisualStyle {
  const norm = compound.trim().toLowerCase();
  if (norm.includes("soft") || norm.includes("blando") || norm === "s" || norm === "ss") {
    return {
      badgeBg: "bg-[#e10600]/15",
      badgeBorder: "border-[#e10600]/45",
      badgeText: "text-[#ff8986]",
      barFill: "bg-[#e10600]",
      strokeHex: "#e10600",
      shortCode: norm.includes("super") ? "SS" : "S",
    };
  }
  if (norm.includes("med") || norm === "m") {
    return {
      badgeBg: "bg-[#f59e0b]/15",
      badgeBorder: "border-[#f59e0b]/45",
      badgeText: "text-[#fcd34d]",
      barFill: "bg-[#f59e0b]",
      strokeHex: "#f59e0b",
      shortCode: "M",
    };
  }
  if (norm.includes("hard") || norm.includes("duro") || norm === "h") {
    return {
      badgeBg: "bg-white/12",
      badgeBorder: "border-white/35",
      badgeText: "text-white",
      barFill: "bg-[#d4d4d8]",
      strokeHex: "#e4e4e7",
      shortCode: "H",
    };
  }
  if (norm.includes("wet") || norm.includes("lluvia") || norm.includes("mojado")) {
    return {
      badgeBg: "bg-[#38bdf8]/15",
      badgeBorder: "border-[#38bdf8]/45",
      badgeText: "text-[#7dd3fc]",
      barFill: "bg-[#38bdf8]",
      strokeHex: "#38bdf8",
      shortCode: "W",
    };
  }
  if (norm.includes("inter")) {
    return {
      badgeBg: "bg-[#10b981]/15",
      badgeBorder: "border-[#10b981]/45",
      badgeText: "text-[#6ee7b7]",
      barFill: "bg-[#10b981]",
      strokeHex: "#10b981",
      shortCode: "I",
    };
  }
  return {
    badgeBg: "bg-[#2a2a2a]",
    badgeBorder: "border-[rgb(255_255_255/18%)]",
    badgeText: "text-[#e5e5e5]",
    barFill: "bg-[#71717a]",
    strokeHex: "#a1a1aa",
    shortCode: compound.trim().slice(0, 2).toUpperCase() || "G",
  };
}

export function formatRaceDurationMs(ms: number | null | undefined): string {
  if (ms === null || ms === undefined || ms <= 0) return "--:--.-";
  const totalSec = ms / 1000;
  const hours = Math.floor(totalSec / 3600);
  const mins = Math.floor((totalSec % 3600) / 60);
  const secs = totalSec % 60;
  if (hours > 0) {
    return `${hours}:${String(mins).padStart(2, "0")}:${secs.toFixed(1).padStart(4, "0")}`;
  }
  return `${mins}:${secs.toFixed(1).padStart(4, "0")}`;
}

export function formatLapMsPrecise(ms: number | null | undefined): string {
  if (ms === null || ms === undefined || ms <= 0) return "--:--.---";
  const totalSec = ms / 1000;
  const mins = Math.floor(totalSec / 60);
  const secs = totalSec % 60;
  return `${mins}:${secs.toFixed(3).padStart(6, "0")}`;
}
