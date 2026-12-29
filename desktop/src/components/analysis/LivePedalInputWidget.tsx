import { memo, useMemo } from "react";
import type { AlignedTraceBin } from "../../types/engineer";
import { findIndexByDistance } from "./track2dProjection";

interface LivePedalInputWidgetProps {
  bins: AlignedTraceBin[];
  cursorDistanceM: number | null;
}

export const LivePedalInputWidget = memo(function LivePedalInputWidget({
  bins,
  cursorDistanceM,
}: LivePedalInputWidgetProps) {
  const activeBin = useMemo(() => {
    if (bins.length === 0) return null;
    if (cursorDistanceM === null) return bins[Math.floor(bins.length / 2)];
    return bins[findIndexByDistance(bins, cursorDistanceM)] ?? null;
  }, [bins, cursorDistanceM]);

  const targetBrakePct = Math.round((activeBin?.target_brake ?? 0) * 100);
  const refBrakePct = Math.round((activeBin?.ref_brake ?? 0) * 100);
  const targetGasPct = Math.round((activeBin?.target_gas ?? 0) * 100);
  const refGasPct = Math.round((activeBin?.ref_gas ?? 0) * 100);

  const steerDeg = Math.max(-135, Math.min(135, (activeBin?.target_steer ?? 0) * 135));
  const refSteerDeg = Math.max(-135, Math.min(135, (activeBin?.ref_steer ?? 0) * 135));

  const gDotX = activeBin
    ? 34 + Math.max(-1, Math.min(1, activeBin.target_g_lat / 2.2)) * 23
    : 34;
  const gDotY = activeBin
    ? 34 - Math.max(-1, Math.min(1, activeBin.target_g_lon / 2.2)) * 23
    : 34;

  return (
    <section
      className="fda-panel flex shrink-0 flex-col gap-2.5 p-3.5"
      aria-label="Comparador de pedales y volante"
    >
      <div className="flex items-center justify-between text-xs">
        <span className="font-semibold text-white">Pedales y Volante en Vivo</span>
        <span className="flex items-center gap-3 text-[11px] text-[#A8A8A8]">
          <span className="inline-flex items-center gap-1">
            <span className="h-2 w-2 rounded-full bg-[#38BDF8]" /> Ref
          </span>
          <span className="inline-flex items-center gap-1">
            <span className="h-2 w-2 rounded-full bg-[#F97316]" /> Tú
          </span>
        </span>
      </div>

      <div className="grid grid-cols-3 items-center gap-3 pt-1">
        {/* Dual Vertical Brake Bars (Ref vs You) */}
        <div className="flex flex-col items-center gap-1.5">
          <div className="flex h-[126px] items-end gap-2.5">
            <div className="flex h-full w-5 flex-col justify-end overflow-hidden rounded-[3px] border border-[#38BDF8]/50 bg-[#0B0D12]">
              <div
                className="w-full bg-[#38BDF8] transition-[height] duration-75"
                style={{ height: `${refBrakePct}%` }}
              />
            </div>
            <div className="flex h-full w-5 flex-col justify-end overflow-hidden rounded-[3px] border border-[#E10600]/60 bg-[#0B0D12]">
              <div
                className="w-full bg-[#E10600] transition-[height] duration-75"
                style={{ height: `${targetBrakePct}%` }}
              />
            </div>
          </div>
          <div className="text-center">
            <div className="text-[11px] font-semibold text-white">Freno</div>
            <div className="font-mono text-[10px] text-[#A8A8A8]">
              <span className="text-[#38BDF8]">{refBrakePct}%</span> ·{" "}
              <span className="text-[#FCA5A5]">{targetBrakePct}%</span>
            </div>
          </div>
        </div>

        {/* Center Steering Wheel + G-Force Circle */}
        <div className="flex flex-col items-center gap-2">
          <svg viewBox="0 0 68 68" className="h-16 w-16">
            <circle
              cx="34"
              cy="34"
              r="27"
              fill="none"
              stroke="rgba(255,255,255,0.14)"
              strokeWidth="4"
            />
            {/* Reference steering indicator */}
            <g transform={`rotate(${refSteerDeg} 34 34)`}>
              <line
                x1="34"
                y1="7"
                x2="34"
                y2="15"
                stroke="#38BDF8"
                strokeWidth="3"
                strokeLinecap="round"
              />
            </g>
            {/* Driver steering indicator */}
            <g transform={`rotate(${steerDeg} 34 34)`}>
              <line
                x1="34"
                y1="6"
                x2="34"
                y2="16"
                stroke="#F97316"
                strokeWidth="3.5"
                strokeLinecap="round"
              />
            </g>
            {/* Inner G-Force radar */}
            <circle
              cx="34"
              cy="34"
              r="14"
              fill="none"
              stroke="rgba(255,255,255,0.09)"
              strokeWidth="1"
            />
            <line
              x1="34"
              y1="18"
              x2="34"
              y2="50"
              stroke="rgba(255,255,255,0.08)"
              strokeWidth="1"
            />
            <line
              x1="18"
              y1="34"
              x2="50"
              y2="34"
              stroke="rgba(255,255,255,0.08)"
              strokeWidth="1"
            />
            <circle cx={gDotX} cy={gDotY} r="3.6" fill="#E10600" />
          </svg>
          <div className="text-center">
            <div className="text-[11px] font-semibold text-white">Volante / G</div>
            <div className="font-mono text-[10px] text-[#A8A8A8]">
              {activeBin
                ? `${activeBin.target_g_lat.toFixed(2)}G · ${activeBin.target_speed_kmh.toFixed(0)} km/h`
                : "--"}
            </div>
          </div>
        </div>

        {/* Dual Vertical Throttle Bars (Ref vs You) */}
        <div className="flex flex-col items-center gap-1.5">
          <div className="flex h-[126px] items-end gap-2.5">
            <div className="flex h-full w-5 flex-col justify-end overflow-hidden rounded-[3px] border border-[#38BDF8]/50 bg-[#0B0D12]">
              <div
                className="w-full bg-[#38BDF8] transition-[height] duration-75"
                style={{ height: `${refGasPct}%` }}
              />
            </div>
            <div className="flex h-full w-5 flex-col justify-end overflow-hidden rounded-[3px] border border-[#10B981]/60 bg-[#0B0D12]">
              <div
                className="w-full bg-[#10B981] transition-[height] duration-75"
                style={{ height: `${targetGasPct}%` }}
              />
            </div>
          </div>
          <div className="text-center">
            <div className="text-[11px] font-semibold text-white">Acelerador</div>
            <div className="font-mono text-[10px] text-[#A8A8A8]">
              <span className="text-[#38BDF8]">{refGasPct}%</span> ·{" "}
              <span className="text-[#6EE7B7]">{targetGasPct}%</span>
            </div>
          </div>
        </div>
      </div>
    </section>
  );
});
