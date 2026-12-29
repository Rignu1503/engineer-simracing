import { Disc3 } from "lucide-react";
import { useTelemetry } from "../state/useEngineerStore";
import { tempColorClass, wearBarColorClass } from "../utils/formatters";

interface WheelSlot {
  key: "fl" | "fr" | "rl" | "rr";
  id: string;
  position: string;
}

const LEFT_WHEELS: WheelSlot[] = [
  { key: "fl", id: "FL", position: "Delantera izq." },
  { key: "rl", id: "RL", position: "Trasera izq." },
];

const RIGHT_WHEELS: WheelSlot[] = [
  { key: "fr", id: "FR", position: "Delantera der." },
  { key: "rr", id: "RR", position: "Trasera der." },
];

function compoundRingColor(compound: string): string {
  const lower = compound.toLowerCase();
  if (lower.includes("soft")) return "#ff6663";
  if (lower.includes("medium") || lower.includes("medio")) return "#f59e0b";
  if (lower.includes("hard") || lower.includes("duro")) return "#ffffff";
  if (lower.includes("inter")) return "#10b981";
  if (lower.includes("wet") || lower.includes("lluvia")) return "#38bdf8";
  return "#a8a8a8";
}

function zoneBandClass(temp: number | null): string {
  if (temp === null) return "border-[rgb(255_255_255/12%)] bg-[#2a2a2a]/40";
  if (temp >= 102) return "border-[#e10600]/80 bg-[#e10600]/12";
  if (temp >= 90 || temp < 68) return "border-[#f59e0b]/75 bg-[#f59e0b]/10";
  return "border-[#10b981]/80 bg-[#10b981]/12";
}

function CarDiagram() {
  return (
    <svg
      role="img"
      aria-label="Vista cenital de un GT3"
      viewBox="0 0 176 218"
      className="h-[154px] w-full"
      fill="none"
    >
      <g stroke="#343434" strokeWidth="1" strokeDasharray="3 4">
        <path d="M0 51h176M0 167h176M88 0v218" />
      </g>
      <g stroke="#676767" strokeWidth="1.1" strokeLinejoin="round">
        <path
          fill="#111"
          d="M39 44h18v36H39zM119 44h18v36h-18zM39 146h18v37H39zM119 146h18v37h-18z"
        />
        <path
          fill="#222"
          d="M58 27q30-12 60 0l10 13 2 31-7 26v31l7 25-2 31-11 14H59l-11-14-2-31 7-25V97l-7-26 2-31Z"
        />
        <path fill="#141414" d="M51 30q37-16 74 0l2 8q-39-10-78 0Z" />
        <path d="m51 42 15-4-4 13-13 6m76-15-15-4 4 13 13 6M56 60l13-12h38l13 12M70 52l-6 16m42-16 6 16" />
        <path fill="#111" d="M65 75q23-11 46 0l8 20q-31-8-62 0Z" />
        <path fill="#292929" d="M66 96q22-6 44 0l1 39q-23 6-46 0Z" />
        <path
          fill="#141414"
          d="m54 102 9-5-2 39-6 9zm68 0-9-5 2 39 6 9zM62 143q26 6 52 0l6 17H56Z"
        />
        <path d="m62 165-4 12m56-12 4 12m-47-13h34m-34 5h34m-34 5h34M55 93l-12 5v5l11-2m67-8 12 5v5l-11-2" />
        <path fill="#141414" d="M42 182h92v9H42zM49 180v13m78-13v13M67 191v7m42-7v7" />
      </g>
      <path d="m119 170 7-3m-69 3-7-3" stroke="#9a3936" strokeWidth="2" />
      <g fill="#777">
        <circle cx="14" cy="51" r="2" />
        <circle cx="162" cy="51" r="2" />
        <circle cx="14" cy="167" r="2" />
        <circle cx="162" cy="167" r="2" />
      </g>
    </svg>
  );
}

interface WheelCardProps {
  slot: WheelSlot;
  core: number | null;
  inner: number | null;
  mid: number | null;
  outer: number | null;
  pressure: number | null;
  wear: number | null;
}

function WheelCard({ slot, core, inner, mid, outer, pressure, wear }: WheelCardProps) {
  const zones: Array<{ label: string; value: number | null }> = [
    { label: "I", value: inner },
    { label: "M", value: mid },
    { label: "O", value: outer },
  ];

  return (
    <div className="rounded-[4px] border border-[rgb(255_255_255/10%)] bg-[#1f1f1f] px-2.5 py-1.5 sm:px-3">
      <div className="flex flex-wrap items-center justify-between gap-x-1">
        <span className="text-xs font-semibold text-white">
          <span className="mr-1.5 font-mono text-[#a8a8a8]">{slot.id}</span>
          <span className="hidden min-[460px]:inline">{slot.position}</span>
        </span>
        <strong className={`tabular whitespace-nowrap text-[18px] leading-tight ${tempColorClass(core)}`}>
          {core !== null ? (
            <>
              {core.toFixed(0)}{" "}
              <span className="text-xs font-normal text-[#a8a8a8]">°C</span>
            </>
          ) : (
            <span className="text-sm font-medium text-[#949494]">N/D</span>
          )}
        </strong>
      </div>

      {/* 3-Zone Thermal Band (I / M / O) */}
      <div
        className="mt-1 grid grid-cols-3 gap-1 font-mono text-[11px]"
        aria-label={`Temperaturas de banda ${slot.id}: interior, medio y exterior`}
      >
        {zones.map((z) => (
          <span
            key={z.label}
            className={`border-t-2 py-px text-center text-white ${zoneBandClass(z.value)}`}
          >
            <span className="mr-1 text-[#a8a8a8]">{z.label}</span>
            {z.value !== null ? `${z.value.toFixed(0)}°` : "--"}
          </span>
        ))}
      </div>

      {/* Pressure + Wear Bar */}
      <div className="mt-1 flex flex-wrap items-center justify-between gap-x-2 font-mono text-[11px]">
        <span className="text-white">
          {pressure !== null && pressure > 0 ? (
            <>
              {pressure.toFixed(1)} <span className="text-[#a8a8a8]">psi</span>
            </>
          ) : (
            <span className="text-[#949494]">N/D</span>
          )}
        </span>
        <div className="flex items-center gap-1.5">
          <span
            role="meter"
            aria-label={`Vida de rueda ${slot.id}`}
            aria-valuenow={wear ?? 0}
            aria-valuemin={0}
            aria-valuemax={100}
            className="h-1.5 w-9 overflow-hidden rounded-sm bg-[#2a2a2a] sm:w-12"
          >
            <span
              className={`block h-full rounded-sm ${wearBarColorClass(wear)}`}
              style={{ width: wear !== null ? `${Math.max(0, Math.min(100, wear))}%` : "0%" }}
            />
          </span>
          <span className={wear !== null ? "text-white" : "text-[#949494]"}>
            {wear !== null ? `${wear.toFixed(0)}%` : "N/D"}
          </span>
        </div>
      </div>
    </div>
  );
}

export function TyresConditionsPanel() {
  const telemetry = useTelemetry();
  const tyres = telemetry?.tyres;
  const env = telemetry?.environment;

  const hasTemps = tyres?.temp_quality === "LIVE";
  const hasWear = tyres?.wear_quality === "LIVE";
  const compoundName = tyres?.compound || "";

  const renderSlot = (slot: WheelSlot) => (
    <WheelCard
      key={slot.key}
      slot={slot}
      core={hasTemps ? tyres?.core_temp_c[slot.key] ?? null : null}
      inner={hasTemps ? tyres?.temp_inner_c[slot.key] ?? null : null}
      mid={hasTemps ? tyres?.temp_middle_c[slot.key] ?? null : null}
      outer={hasTemps ? tyres?.temp_outer_c[slot.key] ?? null : null}
      pressure={tyres?.pressure_psi[slot.key] ?? null}
      wear={hasWear ? tyres?.wear_pct[slot.key] ?? null : null}
    />
  );

  return (
    <section
      data-testid="tyres-conditions-panel"
      className="fda-panel flex min-h-0 flex-col overflow-hidden"
      aria-label="Neumáticos y Condiciones de Pista"
    >
      <header className="flex min-h-11 shrink-0 flex-wrap items-center justify-between gap-2 border-b border-[rgb(255_255_255/10%)] px-4 py-1.5 sm:px-[18px]">
        <h2 className="flex items-center gap-2.5 text-[15px] leading-tight font-bold text-white">
          <Disc3 className="h-4 w-4 text-[#a8a8a8]" strokeWidth={1.5} />
          Neumáticos y Condiciones de Pista
        </h2>
        <span className="inline-flex items-center gap-1.5 rounded border border-[rgb(255_255_255/10%)] bg-[#1f1f1f] px-2 py-0.5 text-xs text-white">
          <span
            className="h-2.5 w-2.5 rounded-full border-2"
            style={{ borderColor: compoundRingColor(compoundName) }}
          />
          <span className="text-[#a8a8a8]">Compuesto:</span>
          <strong>{compoundName || "N/D"}</strong>
        </span>
      </header>

      <div className="grid flex-1 min-h-0 grid-cols-[1fr_0.45fr_1fr] items-center gap-1.5 overflow-y-auto px-3 py-2 sm:grid-cols-[1fr_0.62fr_1fr] sm:gap-2.5 sm:px-[18px]">
        <div className="grid gap-2">{LEFT_WHEELS.map(renderSlot)}</div>
        <CarDiagram />
        <div className="grid gap-2">{RIGHT_WHEELS.map(renderSlot)}</div>
      </div>

      <footer className="flex shrink-0 flex-wrap items-center justify-between gap-x-3 gap-y-1 border-t border-[rgb(255_255_255/10%)] px-4 py-2 text-xs sm:px-[18px]">
        <span className="flex items-center gap-1.5 whitespace-nowrap">
          <span className="text-[#a8a8a8]">Aire</span>
          <span className="tabular font-medium text-white">
            {env?.air_temp_c !== null && env?.air_temp_c !== undefined
              ? `${env.air_temp_c.toFixed(1)} °C`
              : "N/D"}
          </span>
        </span>
        <span className="flex items-center gap-1.5 whitespace-nowrap">
          <span className="text-[#a8a8a8]">Pista</span>
          <span className="tabular font-medium text-white">
            {env?.road_temp_c !== null && env?.road_temp_c !== undefined
              ? `${env.road_temp_c.toFixed(1)} °C`
              : "N/D"}
          </span>
        </span>
        <span className="flex items-center gap-1.5 whitespace-nowrap">
          <span className="text-[#a8a8a8]">Grip</span>
          <span className="tabular font-medium text-white">
            {env?.surface_grip !== null && env?.surface_grip !== undefined
              ? `${(env.surface_grip * 100).toFixed(1)}%`
              : "N/D"}
          </span>
        </span>
        <span className="flex items-center gap-1.5 whitespace-nowrap">
          <span className="text-[#a8a8a8]">Viento</span>
          <span className="tabular font-medium text-white">
            {env?.wind_speed_kmh !== null && env?.wind_speed_kmh !== undefined
              ? `${env.wind_speed_kmh.toFixed(1)} km/h`
              : "N/D"}
          </span>
        </span>
        {!hasWear && telemetry ? (
          <span className="w-full text-[11px] text-[#949494]">
            AC1 no reporta desgaste activo en esta sesión.
          </span>
        ) : null}
      </footer>
    </section>
  );
}
