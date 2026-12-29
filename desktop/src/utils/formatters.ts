const TIME_CLOCK_FORMATTER = new Intl.DateTimeFormat("es-ES", {
  hour: "2-digit",
  minute: "2-digit",
  second: "2-digit",
});

const SESSION_LABELS: Record<string, string> = {
  PRACTICE: "Entrenamiento",
  QUALIFY: "Clasificación",
  RACE: "Carrera",
  HOTLAP: "Hotlap",
  TIME_ATTACK: "Time Attack",
  DRIFT: "Drift",
  DRAG: "Drag",
};

export interface RaceFlagMeta {
  label: string;
  badgeClass: string;
}

const RACE_FLAG_META: Record<string, RaceFlagMeta> = {
  BLUE: {
    label: "Bandera Azul",
    badgeClass: "bg-[#2563EB]/20 text-[#93C5FD] border-[#3B82F6]/40",
  },
  YELLOW: {
    label: "Bandera Amarilla",
    badgeClass: "bg-[#F59E0B]/20 text-[#FBBF24] border-[#F59E0B]/40",
  },
  BLACK: {
    label: "Bandera Negra",
    badgeClass: "bg-[#E10600]/20 text-[#FCA5A5] border-[#E10600]/50",
  },
  WHITE: {
    label: "Bandera Blanca",
    badgeClass: "bg-white/15 text-white border-white/30",
  },
  CHECKERED: {
    label: "Bandera a Cuadros",
    badgeClass: "bg-white/15 text-white border-white/30",
  },
  PENALTY: {
    label: "Penalización",
    badgeClass: "bg-[#E10600]/20 text-[#FCA5A5] border-[#E10600]/50",
  },
};

export function formatLapTime(ms: number | null | undefined): string {
  if (!ms || ms <= 0) return "--:--.---";
  const totalSeconds = ms / 1000;
  const minutes = Math.floor(totalSeconds / 60);
  const seconds = totalSeconds - minutes * 60;
  return `${minutes}:${seconds.toFixed(3).padStart(6, "0")}`;
}

export function formatGear(gear: number | undefined): string {
  if (gear === undefined) return "-";
  if (gear < 0) return "R";
  if (gear === 0) return "N";
  return String(gear);
}

export function formatDeltaSeconds(ms: number | null | undefined): string {
  if (ms === null || ms === undefined) return "--";
  const sign = ms > 0 ? "+" : "";
  return `${sign}${(ms / 1000).toFixed(2)} s`;
}

export function formatSessionLabel(sessionType: string | undefined): string {
  if (!sessionType) return "En espera";
  return SESSION_LABELS[sessionType] ?? sessionType;
}

export function formatTimeClock(timestampMs: number): string {
  if (!Number.isFinite(timestampMs)) return "--:--:--";
  return TIME_CLOCK_FORMATTER.format(timestampMs);
}

export function formatTimeRemaining(seconds: number | null | undefined): string {
  if (seconds === null || seconds === undefined || !Number.isFinite(seconds) || seconds < 0) {
    return "--:--";
  }
  const totalWholeSeconds = Math.floor(seconds);
  const hours = Math.floor(totalWholeSeconds / 3600);
  const minutes = Math.floor((totalWholeSeconds % 3600) / 60);
  const secs = totalWholeSeconds % 60;

  if (hours > 0) {
    return `${hours}:${String(minutes).padStart(2, "0")}:${String(secs).padStart(2, "0")}`;
  }
  return `${String(minutes).padStart(2, "0")}:${String(secs).padStart(2, "0")}`;
}

export function formatTrackName(trackName: string | undefined): string {
  if (!trackName) return "";
  return trackName.replace(/_+/g, " ").replace(/\s+/g, " ").trim();
}

export function tempColorClass(tempC: number | null): string {
  if (tempC === null) return "text-[var(--text-muted)]";
  if (tempC >= 102) return "text-[#E10600]";
  if (tempC >= 92 || tempC < 68) return "text-[#F59E0B]";
  return "text-[#10B981]";
}

export function wearBarColorClass(wearPct: number | null): string {
  if (wearPct === null) return "bg-transparent";
  if (wearPct < 70) return "bg-[#E10600]";
  if (wearPct < 85) return "bg-[#F59E0B]";
  return "bg-[#10B981]";
}

export function raceFlagMeta(flag: string | undefined): RaceFlagMeta | null {
  if (!flag) return null;
  const normalized = flag.trim().toUpperCase();
  if (!normalized || normalized === "NONE") return null;
  return RACE_FLAG_META[normalized] ?? null;
}
