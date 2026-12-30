import { CircleDot, RotateCcw, SlidersHorizontal } from "lucide-react";
import { useState } from "react";
import type {
  CompoundStintProfile,
  ManualCompoundOverride,
} from "../../types/engineer";
import { formatLapMsPrecise, getCompoundStyle } from "./compoundColors";

interface CompoundProfilesStripProps {
  profiles: CompoundStintProfile[];
  manualOverrides: ManualCompoundOverride[];
  onSaveManualOverride: (override: ManualCompoundOverride) => void;
  onClearManualOverride: (compound: string) => void;
}

export function CompoundProfilesStrip({
  profiles,
  manualOverrides,
  onSaveManualOverride,
  onClearManualOverride,
}: CompoundProfilesStripProps) {
  const [editingCompound, setEditingCompound] = useState<string | null>(null);
  const [draftBaseSec, setDraftBaseSec] = useState("");
  const [draftDegMs, setDraftDegMs] = useState("");
  const [draftWearPct, setDraftWearPct] = useState("");
  const [draftFuelL, setDraftFuelL] = useState("");

  const openEditor = (p: CompoundStintProfile) => {
    setEditingCompound(p.compound);
    setDraftBaseSec(
      p.base_lap_time_ms !== null ? (p.base_lap_time_ms / 1000).toFixed(2) : "",
    );
    setDraftDegMs(
      p.pace_deg_ms_per_lap !== null ? p.pace_deg_ms_per_lap.toFixed(0) : "80",
    );
    setDraftWearPct(
      p.wear_pct_per_lap !== null ? p.wear_pct_per_lap.toFixed(2) : "2.50",
    );
    setDraftFuelL(
      p.fuel_burn_l_per_lap !== null ? p.fuel_burn_l_per_lap.toFixed(2) : "",
    );
  };

  const applyEditor = (compound: string) => {
    const baseSec = Number.parseFloat(draftBaseSec);
    const degMs = Number.parseFloat(draftDegMs);
    const wearPct = Number.parseFloat(draftWearPct);
    const fuelL = Number.parseFloat(draftFuelL);

    onSaveManualOverride({
      compound,
      base_lap_time_ms: Number.isFinite(baseSec) && baseSec > 15 ? baseSec * 1000 : null,
      pace_deg_ms_per_lap: Number.isFinite(degMs) && degMs >= 0 ? degMs : null,
      wear_pct_per_lap: Number.isFinite(wearPct) && wearPct > 0 ? wearPct : null,
      fuel_burn_l_per_lap: Number.isFinite(fuelL) && fuelL > 0 ? fuelL : null,
    });
    setEditingCompound(null);
  };

  if (profiles.length === 0) {
    return (
      <section className="fda-panel p-4">
        <div className="flex items-center gap-2 text-xs text-[#a8a8a8]">
          <CircleDot className="h-4 w-4 text-[#a8a8a8]" strokeWidth={1.5} />
          <span>
            No hay compuestos registrados todavía para este vehículo. Entra a pista o guarda un perfil de vehículo en Configuración.
          </span>
        </div>
      </section>
    );
  }

  return (
    <section
      data-testid="compound-profiles-strip"
      className="fda-panel p-3.5 sm:px-4"
      aria-label="Perfiles reales por compuesto"
    >
      <div className="mb-2.5 flex flex-wrap items-center justify-between gap-2">
        <h3 className="flex items-center gap-2 text-xs font-semibold text-white">
          <CircleDot className="h-3.5 w-3.5 text-[#a8a8a8]" strokeWidth={1.6} />
          <span>Modelos de degradación y consumo por compuesto (SQLite + Vivo)</span>
        </h3>
        <span className="text-[11px] text-[#a8a8a8]">
          Cero datos inventados: los compuestos sin rodaje se marcan explícitamente
        </span>
      </div>

      <div className="grid grid-cols-1 gap-2.5 md:grid-cols-2 xl:grid-cols-3">
        {profiles.map((p) => {
          const style = getCompoundStyle(p.compound);
          const hasManual = manualOverrides.some(
            (m) => m.compound.toLowerCase() === p.compound.toLowerCase(),
          );
          const isEditing = editingCompound === p.compound;
          const qualityBadge =
            p.quality === "LIVE"
              ? { text: `${p.sample_laps} vtas (en vivo)`, cls: "border-[#10b981]/30 bg-[#10b981]/10 text-[#10b981]" }
              : p.quality === "DERIVED"
                ? { text: `${p.sample_laps} vtas SQLite`, cls: "border-[#10b981]/25 bg-[#10b981]/10 text-[#10b981]" }
                : p.quality === "MANUAL_PROFILE"
                  ? { text: "Estimación manual", cls: "border-[#f59e0b]/35 bg-[#f59e0b]/12 text-[#fcd34d]" }
                  : { text: "Sin datos de práctica", cls: "border-[rgb(255_255_255/12%)] bg-[#161616] text-[#a8a8a8]" };

          return (
            <div
              key={p.compound}
              className="flex flex-col justify-between rounded-[4px] border border-[rgb(255_255_255/10%)] bg-[#1b1b1e] p-3"
            >
              <div>
                <div className="flex items-center justify-between gap-2">
                  <span
                    className={`inline-flex items-center gap-1.5 rounded border px-2 py-0.5 text-xs font-semibold ${style.badgeBg} ${style.badgeBorder} ${style.badgeText}`}
                  >
                    <span className={`h-2 w-2 rounded-full ${style.barFill}`} />
                    {p.compound}
                  </span>
                  <span
                    className={`rounded border px-1.5 py-0.5 text-[10px] font-medium ${qualityBadge.cls}`}
                  >
                    {qualityBadge.text}
                  </span>
                </div>

                {isEditing ? (
                  <div className="mt-2.5 grid grid-cols-2 gap-2 text-[11px]">
                    <label className="flex flex-col gap-0.5 text-[#a8a8a8]">
                      <span>Ritmo base (seg)</span>
                      <input
                        type="number"
                        step="0.05"
                        value={draftBaseSec}
                        onChange={(e) => setDraftBaseSec(e.target.value)}
                        placeholder="90.50"
                        className="fda-input min-h-7 px-2 py-1 text-xs"
                      />
                    </label>
                    <label className="flex flex-col gap-0.5 text-[#a8a8a8]">
                      <span>Degradación (ms/vta)</span>
                      <input
                        type="number"
                        step="5"
                        value={draftDegMs}
                        onChange={(e) => setDraftDegMs(e.target.value)}
                        placeholder="110"
                        className="fda-input min-h-7 px-2 py-1 text-xs"
                      />
                    </label>
                    <label className="flex flex-col gap-0.5 text-[#a8a8a8]">
                      <span>Desgaste (%/vta)</span>
                      <input
                        type="number"
                        step="0.1"
                        value={draftWearPct}
                        onChange={(e) => setDraftWearPct(e.target.value)}
                        placeholder="2.8"
                        className="fda-input min-h-7 px-2 py-1 text-xs"
                      />
                    </label>
                    <label className="flex flex-col gap-0.5 text-[#a8a8a8]">
                      <span>Consumo (L/vta)</span>
                      <input
                        type="number"
                        step="0.05"
                        value={draftFuelL}
                        onChange={(e) => setDraftFuelL(e.target.value)}
                        placeholder="2.60"
                        className="fda-input min-h-7 px-2 py-1 text-xs"
                      />
                    </label>
                    <div className="col-span-2 flex justify-end gap-1.5 pt-1">
                      <button
                        type="button"
                        onClick={() => setEditingCompound(null)}
                        className="btn-base btn-ghost min-h-7 px-2 text-xs"
                      >
                        Cancelar
                      </button>
                      <button
                        type="button"
                        onClick={() => applyEditor(p.compound)}
                        className="btn-base btn-primary min-h-7 px-2.5 text-xs"
                      >
                        Aplicar al simulador
                      </button>
                    </div>
                  </div>
                ) : (
                  <dl className="mt-2.5 grid grid-cols-2 gap-x-3 gap-y-1.5 text-xs">
                    <div>
                      <dt className="text-[11px] text-[#a8a8a8]">Ritmo base (seco fuel)</dt>
                      <dd className="tabular font-semibold text-white">
                        {formatLapMsPrecise(p.base_lap_time_ms)}
                      </dd>
                    </div>
                    <div>
                      <dt className="text-[11px] text-[#a8a8a8]">Caída por vuelta</dt>
                      <dd className="tabular font-semibold text-white">
                        {p.pace_deg_ms_per_lap !== null
                          ? `+${(p.pace_deg_ms_per_lap / 1000).toFixed(3)} s/vta`
                          : "N/D"}
                      </dd>
                    </div>
                    <div>
                      <dt className="text-[11px] text-[#a8a8a8]">Rueda limitante</dt>
                      <dd className="tabular font-semibold text-white">
                        {p.wear_pct_per_lap !== null
                          ? `${p.limiting_wheel ?? "Min"} · ${p.wear_pct_per_lap.toFixed(2)}%/vta`
                          : "N/D"}
                      </dd>
                    </div>
                    <div>
                      <dt className="text-[11px] text-[#a8a8a8]">Stint seguro / Cliff</dt>
                      <dd className="tabular font-semibold text-white">
                        {p.estimated_max_stint_laps !== null
                          ? `${p.estimated_max_stint_laps} vtas${p.cliff_lap ? ` (cliff V${p.cliff_lap})` : ""}`
                          : "N/D"}
                      </dd>
                    </div>
                  </dl>
                )}
              </div>

              {!isEditing ? (
                <div className="mt-2.5 flex items-center justify-between gap-2 border-t border-[rgb(255_255_255/8%)] pt-2">
                  <span className="truncate text-[11px] text-[#a8a8a8]" title={p.notes}>
                    {p.notes}
                  </span>
                  <div className="flex shrink-0 items-center gap-1">
                    {hasManual ? (
                      <button
                        type="button"
                        onClick={() => onClearManualOverride(p.compound)}
                        title="Volver a datos reales SQLite"
                        className="btn-base btn-ghost min-h-6 gap-1 px-1.5 text-[11px] text-[#fcd34d]"
                      >
                        <RotateCcw className="h-3 w-3" strokeWidth={1.6} />
                        <span>SQLite</span>
                      </button>
                    ) : null}
                    <button
                      type="button"
                      onClick={() => openEditor(p)}
                      className="btn-base btn-secondary min-h-6 gap-1 px-2 text-[11px]"
                    >
                      <SlidersHorizontal className="h-3 w-3" strokeWidth={1.6} />
                      <span>Estimar</span>
                    </button>
                  </div>
                </div>
              ) : null}
            </div>
          );
        })}
      </div>
    </section>
  );
}
