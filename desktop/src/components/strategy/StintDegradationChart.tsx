import { TrendingUp } from "lucide-react";
import type { OptimizedStrategyPlan } from "../../types/engineer";
import { formatLapMsPrecise } from "./compoundColors";

interface StintDegradationChartProps {
  primaryPlan: OptimizedStrategyPlan | null;
  comparisonPlan: OptimizedStrategyPlan | null;
}

export function StintDegradationChart({
  primaryPlan,
  comparisonPlan,
}: StintDegradationChartProps) {
  if (!primaryPlan || primaryPlan.lap_projections.length < 2) {
    return null;
  }

  const ptsA = primaryPlan.lap_projections;
  const ptsB =
    comparisonPlan && comparisonPlan.id !== primaryPlan.id
      ? comparisonPlan.lap_projections
      : [];

  const allTimes = [
    ...ptsA.map((p) => p.projected_lap_ms),
    ...ptsB.map((p) => p.projected_lap_ms),
  ];
  const minMs = Math.min(...allTimes) - 250;
  const maxMs = Math.max(...allTimes) + 350;
  const spanMs = Math.max(500, maxMs - minMs);

  const minLap = ptsA[0].lap;
  const maxLap = Math.max(
    ptsA[ptsA.length - 1].lap,
    ptsB.length > 0 ? ptsB[ptsB.length - 1].lap : minLap + 1,
  );
  const lapSpan = Math.max(1, maxLap - minLap);

  const W = 760;
  const H = 205;
  const padL = 56;
  const padR = 18;
  const padT = 16;
  const padB = 28;
  const plotW = W - padL - padR;
  const plotH = H - padT - padB;

  const toX = (lap: number) => padL + ((lap - minLap) / lapSpan) * plotW;
  const toYTime = (ms: number) => padT + (1 - (ms - minMs) / spanMs) * plotH;
  const toYWear = (pct: number) => padT + (1 - Math.max(0, Math.min(100, pct)) / 100) * plotH;

  const buildPath = (pts: typeof ptsA) =>
    pts
      .map((p, idx) => `${idx === 0 ? "M" : "L"}${toX(p.lap).toFixed(1)},${toYTime(p.projected_lap_ms).toFixed(1)}`)
      .join(" ");

  const wearPts = ptsA.filter((p) => p.projected_wear_pct !== null);
  const wearPath =
    wearPts.length >= 2
      ? wearPts
          .map(
            (p, idx) =>
              `${idx === 0 ? "M" : "L"}${toX(p.lap).toFixed(1)},${toYWear(p.projected_wear_pct ?? 100).toFixed(1)}`,
          )
          .join(" ")
      : null;

  return (
    <section
      data-testid="stint-degradation-chart"
      className="fda-panel p-3.5 sm:px-4"
      aria-label="Proyección de ritmo por vuelta y vida de neumático"
    >
      <div className="mb-2 flex flex-wrap items-center justify-between gap-2">
        <h3 className="flex items-center gap-2 text-xs font-semibold text-white">
          <TrendingUp className="h-3.5 w-3.5 text-[#10b981]" strokeWidth={1.6} />
          <span>Evolución Proyectada de Ritmo y Degradación por Vuelta</span>
        </h3>
        <div className="flex flex-wrap items-center gap-3 text-[11px]">
          <span className="inline-flex items-center gap-1.5 text-white">
            <span className="h-0.5 w-3 bg-[#10b981]" />
            {primaryPlan.label}
          </span>
          {ptsB.length >= 2 && comparisonPlan ? (
            <span className="inline-flex items-center gap-1.5 text-[#a8a8a8]">
              <span className="h-0.5 w-3 bg-[#f59e0b]" />
              {comparisonPlan.label}
            </span>
          ) : null}
          {wearPath ? (
            <span className="inline-flex items-center gap-1.5 text-[#7dd3fc]">
              <span className="h-0.5 w-3 border-t border-dashed border-[#38bdf8]" />
              Vida goma (%)
            </span>
          ) : null}
        </div>
      </div>

      <svg
        viewBox={`0 0 ${W} ${H}`}
        className="h-[195px] w-full select-none"
        role="img"
        aria-label={`Gráfica de ritmo proyectado para ${primaryPlan.label}`}
      >
        {/* Horizontal Grid Lines */}
        {[0, 0.5, 1].map((t) => {
          const y = padT + t * plotH;
          const msAtY = maxMs - t * spanMs;
          return (
            <g key={t}>
              <line
                x1={padL}
                y1={y}
                x2={W - padR}
                y2={y}
                stroke="rgba(255,255,255,0.07)"
                strokeWidth="1"
              />
              <text
                x={padL - 6}
                y={y + 3}
                textAnchor="end"
                fill="#a8a8a8"
                fontSize="10"
                fontFamily="JetBrains Mono, monospace"
              >
                {formatLapMsPrecise(msAtY).slice(0, -2)}
              </text>
            </g>
          );
        })}

        {/* Pit Lap Vertical Markers */}
        {primaryPlan.pit_laps.map((pitLap) => {
          const x = toX(pitLap);
          return (
            <g key={pitLap}>
              <line
                x1={x}
                y1={padT}
                x2={x}
                y2={H - padB}
                stroke="#e10600"
                strokeDasharray="3 3"
                strokeWidth="1.2"
              />
              <text
                x={x + 3}
                y={padT + 10}
                fill="#ff8986"
                fontSize="9.5"
                fontFamily="JetBrains Mono, monospace"
              >
                BOX V{pitLap}
              </text>
            </g>
          );
        })}

        {/* Comparison Strategy Pace Curve */}
        {ptsB.length >= 2 ? (
          <path
            d={buildPath(ptsB)}
            fill="none"
            stroke="#f59e0b"
            strokeWidth="1.6"
            strokeOpacity="0.8"
          />
        ) : null}

        {/* Limiting Wheel Remaining Life Dashed Curve */}
        {wearPath ? (
          <path
            d={wearPath}
            fill="none"
            stroke="#38bdf8"
            strokeWidth="1.3"
            strokeDasharray="4 3"
            strokeOpacity="0.75"
          />
        ) : null}

        {/* Selected Primary Strategy Pace Curve */}
        <path
          d={buildPath(ptsA)}
          fill="none"
          stroke="#10b981"
          strokeWidth="2.2"
        />

        {/* X Axis Lap Ticks */}
        {ptsA
          .filter(
            (p, idx) =>
              idx === 0 ||
              idx === ptsA.length - 1 ||
              p.lap % Math.max(2, Math.round(lapSpan / 6)) === 0,
          )
          .map((p) => (
            <text
              key={p.lap}
              x={toX(p.lap)}
              y={H - 8}
              textAnchor="middle"
              fill="#a8a8a8"
              fontSize="10"
              fontFamily="JetBrains Mono, monospace"
            >
              V{p.lap}
            </text>
          ))}
      </svg>
    </section>
  );
}
