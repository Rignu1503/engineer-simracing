import { memo } from "react";
import { usePace, useTelemetry } from "../state/useEngineerStore";
import {
  formatDeltaSeconds,
  formatGear,
  formatLapTime,
  formatTimeRemaining,
  raceFlagMeta,
} from "../utils/formatters";

const TOTAL_SHIFT_LEDS = 20;
const LED_INDICES = Array.from({ length: TOTAL_SHIFT_LEDS }, (_, i) => i);

interface LiveGaugesProps {
  gear: number | undefined;
  speedKmh: number | undefined;
  rpms: number;
  maxRpm: number;
  gas: number;
  brake: number;
  hasTelemetry: boolean;
  flag: string | undefined;
}

const LiveGaugesCluster = memo(function LiveGaugesCluster({
  gear,
  speedKmh,
  rpms,
  maxRpm,
  gas,
  brake,
  hasTelemetry,
  flag,
}: LiveGaugesProps) {
  const rpmRatio = hasTelemetry && maxRpm > 0 ? Math.max(0, Math.min(1, rpms / maxRpm)) : 0;
  const activeLeds = hasTelemetry ? Math.round(rpmRatio * TOTAL_SHIFT_LEDS) : 0;
  const gasPct = hasTelemetry ? Math.round(Math.max(0, Math.min(1, gas)) * 100) : 0;
  const brakePct = hasTelemetry ? Math.round(Math.max(0, Math.min(1, brake)) * 100) : 0;
  const flagMeta = raceFlagMeta(flag);

  return (
    <div className="grid grid-cols-2 items-center gap-3 px-4 py-2 sm:grid-cols-[72px_136px_minmax(150px,1fr)_96px] sm:gap-4 sm:px-[18px]">
      {/* Gear */}
      <div className="border-r border-[rgb(255_255_255/10%)] pr-3">
        <div className="fda-eyebrow">Marcha</div>
        <div className="tabular mt-0.5 text-[40px] leading-none font-bold text-white">
          {formatGear(gear)}
        </div>
      </div>

      {/* Speed */}
      <div>
        <div className="fda-eyebrow">Velocidad</div>
        <div className="mt-0.5 flex items-baseline gap-1">
          <span className="tabular text-[36px] leading-none font-bold tracking-[-0.05em] text-white">
            {hasTelemetry && speedKmh !== undefined ? speedKmh.toFixed(0) : "---"}
          </span>
          <span className="text-xs text-[#a8a8a8]">km/h</span>
        </div>
      </div>

      {/* 20-Segment LED RPM Shift Bar */}
      <div className="col-span-2 flex flex-col gap-1.5 sm:col-span-1">
        <div className="flex items-center justify-between gap-2">
          <span className="fda-eyebrow">RPM</span>
          <div className="flex items-center gap-2">
            {flagMeta ? (
              <span
                className={`rounded border px-1.5 py-0.5 text-[10px] font-semibold ${flagMeta.badgeClass}`}
              >
                {flagMeta.label}
              </span>
            ) : null}
            <span className="tabular text-xs font-semibold text-white">
              {hasTelemetry ? `${rpms.toLocaleString("es-ES")} RPM` : "---- RPM"}
            </span>
          </div>
        </div>
        <div
          className="grid grid-cols-[repeat(20,minmax(0,1fr))] gap-[3px]"
          aria-label="Barra LED de revoluciones"
        >
          {LED_INDICES.map((idx) => {
            const isLit = idx < activeLeds;
            const color = !isLit
              ? "bg-[#2a2a2a]"
              : idx < 12
                ? "bg-[#10b981]"
                : idx < 16
                  ? "bg-[#f59e0b]"
                  : "bg-[#e10600]";
            return <span key={idx} className={`h-3.5 rounded-[1px] ${color}`} />;
          })}
        </div>
      </div>

      {/* Live Vertical Pedals: ACE / FRE */}
      <div className="col-span-2 flex justify-start gap-4 border-t border-[rgb(255_255_255/10%)] pt-2 sm:col-span-1 sm:justify-center sm:gap-3 sm:border-l sm:border-t-0 sm:pl-3 sm:pt-0">
        <div className="flex flex-col items-center">
          <div
            role="meter"
            aria-label="Acelerador"
            aria-valuenow={gasPct}
            aria-valuemin={0}
            aria-valuemax={100}
            className="flex h-[30px] w-2.5 flex-col justify-end overflow-hidden rounded-[2px] bg-[#2a2a2a]"
          >
            <div className="w-full bg-[#10b981]" style={{ height: `${gasPct}%` }} />
          </div>
          <span className="mt-1 text-[10px] font-medium text-[#a8a8a8]">ACE</span>
          <span className="tabular text-[11px] font-semibold text-white">
            {hasTelemetry ? `${gasPct}%` : "--"}
          </span>
        </div>

        <div className="flex flex-col items-center">
          <div
            role="meter"
            aria-label="Freno"
            aria-valuenow={brakePct}
            aria-valuemin={0}
            aria-valuemax={100}
            className="flex h-[30px] w-2.5 flex-col justify-end overflow-hidden rounded-[2px] bg-[#2a2a2a]"
          >
            <div className="w-full bg-[#e10600]" style={{ height: `${brakePct}%` }} />
          </div>
          <span className="mt-1 text-[10px] font-medium text-[#a8a8a8]">FRE</span>
          <span className="tabular text-[11px] font-semibold text-white">
            {hasTelemetry ? `${brakePct}%` : "--"}
          </span>
        </div>
      </div>
    </div>
  );
});

interface TimingProps {
  lapLabel: string;
  lapText: string;
  currentLapMs: number | undefined;
  bestLapMs: number | null | undefined;
  deltaMs: number | null | undefined;
}

const TimingReadoutCluster = memo(function TimingReadoutCluster({
  lapLabel,
  lapText,
  currentLapMs,
  bestLapMs,
  deltaMs,
}: TimingProps) {
  const deltaClass =
    deltaMs === null || deltaMs === undefined
      ? "text-[#a8a8a8]"
      : deltaMs <= -50
        ? "text-[#10b981]"
        : deltaMs >= 300
          ? "text-[#e10600]"
          : "text-[#f59e0b]";

  return (
    <div className="grid grid-cols-2 divide-x divide-[rgb(255_255_255/10%)] border-t border-[rgb(255_255_255/10%)] sm:grid-cols-4 lg:border-l lg:border-t-0">
      <div className="flex flex-col justify-center px-3 py-2 sm:px-4">
        <div className="fda-eyebrow">{lapLabel}</div>
        <div className="tabular mt-0.5 text-[clamp(17px,1.45vw,22px)] leading-tight font-semibold tracking-[-0.04em] text-white">
          {lapText}
        </div>
      </div>
      <div className="flex flex-col justify-center px-3 py-2 sm:px-4">
        <div className="fda-eyebrow">Actual</div>
        <div className="tabular mt-0.5 text-[clamp(17px,1.45vw,22px)] leading-tight font-semibold tracking-[-0.04em] text-white">
          {formatLapTime(currentLapMs)}
        </div>
      </div>
      <div className="flex flex-col justify-center border-t border-[rgb(255_255_255/10%)] px-3 py-2 sm:border-t-0 sm:px-4">
        <div className="fda-eyebrow">Mejor</div>
        <div className="tabular mt-0.5 text-[clamp(17px,1.45vw,22px)] leading-tight font-semibold tracking-[-0.04em] text-[#10b981]">
          {formatLapTime(bestLapMs)}
        </div>
      </div>
      <div className="flex flex-col justify-center border-t border-[rgb(255_255_255/10%)] px-3 py-2 sm:border-t-0 sm:px-4">
        <div className="fda-eyebrow">Delta ritmo</div>
        <div
          className={`tabular mt-0.5 text-[clamp(17px,1.45vw,22px)] leading-tight font-semibold tracking-[-0.04em] ${deltaClass}`}
        >
          {formatDeltaSeconds(deltaMs)}
        </div>
      </div>
    </div>
  );
});

export function TelemetryStrip() {
  const telemetry = useTelemetry();
  const pace = usePace();

  const isTimed = Boolean(telemetry?.is_timed_race);
  const lapLabel = isTimed ? "Tiempo" : "Vuelta";
  const lapText = isTimed
    ? formatTimeRemaining(telemetry?.session_time_left_s)
    : telemetry && telemetry.total_laps > 0
      ? `${telemetry.completed_laps}/${telemetry.total_laps}`
      : telemetry
        ? String(telemetry.completed_laps)
        : "--";

  return (
    <section
      data-testid="telemetry-strip"
      className="fda-panel shrink-0 overflow-hidden"
      aria-label="Telemetría en vivo"
    >
      <div className="grid items-stretch lg:grid-cols-[1.16fr_1fr]">
        <LiveGaugesCluster
          gear={telemetry?.gear}
          speedKmh={telemetry?.speed_kmh}
          rpms={telemetry?.rpms ?? 0}
          maxRpm={telemetry?.max_rpm ?? 0}
          gas={telemetry?.gas ?? 0}
          brake={telemetry?.brake ?? 0}
          hasTelemetry={telemetry !== null}
          flag={telemetry?.flag}
        />
        <TimingReadoutCluster
          lapLabel={lapLabel}
          lapText={lapText}
          currentLapMs={telemetry?.current_lap_ms}
          bestLapMs={pace?.best_lap_ms ?? telemetry?.best_lap_ms}
          deltaMs={pace?.delta_vs_rolling_ms}
        />
      </div>
    </section>
  );
}
