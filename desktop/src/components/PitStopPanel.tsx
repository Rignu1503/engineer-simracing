import { Check, Shield, Wrench } from "lucide-react";
import { useEffect, useState } from "react";
import { engineerApi } from "../services/api";
import {
  useAvailableCompounds,
  useCapabilities,
  useCompoundsSource,
  useEngineerStore,
  usePitStop,
  useStrategy,
} from "../state/useEngineerStore";

const DEFAULT_COMPOUNDS = ["Soft", "Medium", "Hard"];

function compoundPalette(name: string): { ring: string; tint: string; border: string } {
  const lower = name.toLowerCase();
  if (lower.includes("soft")) {
    return { ring: "#ff6663", tint: "rgba(255, 102, 99, 0.13)", border: "rgba(255, 102, 99, 0.55)" };
  }
  if (lower.includes("medium") || lower.includes("medio")) {
    return { ring: "#f59e0b", tint: "rgba(245, 158, 11, 0.13)", border: "rgba(245, 158, 11, 0.65)" };
  }
  if (lower.includes("hard") || lower.includes("duro")) {
    return { ring: "#ffffff", tint: "rgba(255, 255, 255, 0.12)", border: "rgba(255, 255, 255, 0.55)" };
  }
  if (lower.includes("inter")) {
    return { ring: "#10b981", tint: "rgba(16, 185, 129, 0.13)", border: "rgba(16, 185, 129, 0.6)" };
  }
  if (lower.includes("wet") || lower.includes("lluvia")) {
    return { ring: "#38bdf8", tint: "rgba(56, 189, 248, 0.13)", border: "rgba(56, 189, 248, 0.6)" };
  }
  return { ring: "#a8a8a8", tint: "rgba(168, 168, 168, 0.13)", border: "rgba(168, 168, 168, 0.55)" };
}

interface SwitchPillProps {
  label: string;
  checked: boolean;
  disabled: boolean;
  onToggle: () => void;
}

function SwitchPill({ label, checked, disabled, onToggle }: SwitchPillProps) {
  return (
    <button
      type="button"
      role="switch"
      aria-checked={checked}
      disabled={disabled}
      onClick={onToggle}
      className="flex min-h-8 items-center justify-center gap-2 text-xs font-medium text-white disabled:opacity-45"
    >
      <span
        className={`relative inline-flex h-4 w-7 shrink-0 items-center rounded-full border transition-colors ${
          checked
            ? "border-[#10b981]/70 bg-[#10b981]/20"
            : "border-[#646464] bg-[#2a2a2a]"
        }`}
      >
        <span
          className={`inline-block h-2.5 w-2.5 rounded-full transition-transform ${
            checked ? "translate-x-3.5 bg-[#10b981]" : "translate-x-0.5 bg-[#a8a8a8]"
          }`}
        />
      </span>
      <span>{label}</span>
    </button>
  );
}

export function PitStopPanel() {
  const pitStop = usePitStop();
  const strategy = useStrategy();
  const availableCompounds = useAvailableCompounds();
  const compoundsSource = useCompoundsSource();
  const capabilities = useCapabilities();
  const setLastError = useEngineerStore((s) => s.setLastError);

  const compoundOptions =
    availableCompounds.length > 0 ? availableCompounds : DEFAULT_COMPOUNDS;

  const [compound, setCompound] = useState("Medium");
  const [fuelText, setFuelText] = useState("");
  const [targetLapText, setTargetLapText] = useState("");
  const [changeTyres, setChangeTyres] = useState(true);
  const [refuel, setRefuel] = useState(true);
  const [repairBodywork, setRepairBodywork] = useState(false);
  const [isBusy, setIsBusy] = useState(false);

  // Keep selected compound valid when compound list refreshes
  useEffect(() => {
    if (compoundOptions.length > 0 && !compoundOptions.includes(compound)) {
      setCompound(compoundOptions.includes("Medium") ? "Medium" : compoundOptions[0]);
    }
  }, [compoundOptions, compound]);

  const isAwaiting = pitStop?.status === "AWAITING_CONFIRMATION";
  const isConfirmed = pitStop?.status === "CONFIRMED";
  const formLocked = isBusy || isAwaiting;
  const hasAutoRecommendation =
    (strategy?.recommended_fuel_to_add_liters !== null &&
      strategy?.recommended_fuel_to_add_liters !== undefined) ||
    (strategy?.recommended_pit_lap !== null && strategy?.recommended_pit_lap !== undefined);

  const statusBadge = isAwaiting
    ? {
        text: "Esperando confirmación",
        cls: "border-[#f59e0b]/30 bg-[#f59e0b]/10 text-[#f59e0b]",
        dot: "bg-[#f59e0b]",
      }
    : isConfirmed
      ? {
          text: "Confirmada",
          cls: "border-[#10b981]/30 bg-[#10b981]/10 text-[#10b981]",
          dot: "bg-[#10b981]",
        }
      : pitStop?.status === "CANCELLED"
        ? {
            text: "Cancelada",
            cls: "border-[rgb(255_255_255/10%)] bg-[#2a2a2a] text-[#a8a8a8]",
            dot: "bg-[#a8a8a8]",
          }
        : {
            text: "Sin parada",
            cls: "border-[rgb(255_255_255/10%)] bg-[#2a2a2a] text-[#a8a8a8]",
            dot: "bg-[#949494]",
          };

  const adjustFuel = (delta: number) => {
    const current = fuelText.trim() !== "" ? Number(fuelText.replace(",", ".")) : 0;
    const base = Number.isNaN(current) ? 0 : current;
    const next = Math.max(0, Math.round((base + delta) * 2) / 2);
    setFuelText(next.toFixed(1));
  };

  const fillRecommended = () => {
    if (
      strategy?.recommended_fuel_to_add_liters !== null &&
      strategy?.recommended_fuel_to_add_liters !== undefined
    ) {
      setFuelText(strategy.recommended_fuel_to_add_liters.toFixed(1));
    }
    if (strategy?.recommended_pit_lap) {
      setTargetLapText(String(strategy.recommended_pit_lap));
    }
  };

  const handlePrepare = async () => {
    setIsBusy(true);
    setLastError(null);
    try {
      const parsedFuel = fuelText.trim() !== "" ? Number(fuelText.replace(",", ".")) : null;
      const parsedLap = targetLapText.trim() !== "" ? Number(targetLapText) : null;
      await engineerApi.preparePitStop({
        compound: changeTyres ? compound : null,
        fuel_to_add_liters:
          refuel && parsedFuel !== null && !Number.isNaN(parsedFuel) ? parsedFuel : null,
        target_lap: parsedLap !== null && !Number.isNaN(parsedLap) ? parsedLap : null,
        change_tyres: changeTyres,
        refuel,
        repair_bodywork: repairBodywork,
        origin: "UI",
      });
    } catch (err) {
      setLastError(err instanceof Error ? err.message : "Error preparando la parada.");
    } finally {
      setIsBusy(false);
    }
  };

  const handleConfirm = async () => {
    setIsBusy(true);
    setLastError(null);
    try {
      await engineerApi.confirmPitStop();
    } catch (err) {
      setLastError(err instanceof Error ? err.message : "Error confirmando la parada.");
    } finally {
      setIsBusy(false);
    }
  };

  const handleCancel = async () => {
    setIsBusy(true);
    setLastError(null);
    try {
      await engineerApi.cancelPitStop();
    } catch (err) {
      setLastError(err instanceof Error ? err.message : "Error cancelando la parada.");
    } finally {
      setIsBusy(false);
    }
  };

  const activeSummaryLine =
    pitStop && pitStop.status !== "IDLE" && pitStop.status !== "CANCELLED"
      ? [
          pitStop.target_lap ? `V${pitStop.target_lap}` : "Próx. vuelta",
          pitStop.change_tyres ? (pitStop.compound ?? "Gomas") : "Sin cambio de gomas",
          pitStop.refuel ? `${pitStop.fuel_to_add_liters.toFixed(1)} L` : "0.0 L",
          pitStop.repair_bodywork ? "Reparar daños" : "Sin reparación",
        ].join(" · ")
      : null;

  return (
    <section
      data-testid="pit-stop-panel"
      className="fda-panel flex shrink-0 flex-col overflow-hidden"
      aria-label="Próxima Parada (Pit Stop)"
    >
      <header className="flex min-h-11 flex-wrap items-center justify-between gap-2 border-b border-[rgb(255_255_255/10%)] px-4 py-1.5 sm:px-[18px]">
        <h2 className="flex items-center gap-2.5 text-[15px] leading-tight font-bold text-white">
          <Wrench className="h-4 w-4 text-[#a8a8a8]" strokeWidth={1.5} />
          Próxima Parada (Pit Stop)
        </h2>
        <span
          className={`inline-flex items-center gap-1.5 rounded border px-2 py-0.5 text-[11px] font-medium ${statusBadge.cls}`}
        >
          <span className={`inline-block h-1.5 w-1.5 rounded-full ${statusBadge.dot}`} />
          {statusBadge.text}
        </span>
      </header>

      <div className="space-y-2.5 px-4 py-2.5 sm:px-[18px]">
        {/* Visual Compound Pill Selector */}
        <div>
          <div className="mb-1.5 flex items-center justify-between text-xs text-[#a8a8a8]">
            <span>Compuesto de neumáticos</span>
            {compoundsSource === "UNAVAILABLE" ? (
              <span className="text-[11px] text-[#949494]">(manual)</span>
            ) : null}
          </div>
          <div className="grid grid-cols-3 gap-2">
            {compoundOptions.map((item) => {
              const selected = compound === item;
              const palette = compoundPalette(item);
              return (
                <button
                  key={item}
                  type="button"
                  disabled={formLocked || !changeTyres}
                  aria-pressed={selected}
                  onClick={() => setCompound(item)}
                  className="btn-base min-h-10 rounded-[4px] border bg-[#1f1f1f] px-2 text-xs font-semibold text-white"
                  style={
                    selected
                      ? { backgroundColor: palette.tint, borderColor: palette.border }
                      : { borderColor: "rgb(255 255 255 / 10%)" }
                  }
                >
                  <span
                    className="h-2.5 w-2.5 shrink-0 rounded-full border-2"
                    style={{ borderColor: palette.ring }}
                  />
                  <span className="truncate">{item}</span>
                  {selected ? <Check className="h-3.5 w-3.5 shrink-0" strokeWidth={2} /> : null}
                </button>
              );
            })}
          </div>
        </div>

        {/* Fuel Stepper + Target Lap */}
        <div className="grid grid-cols-[minmax(0,1fr)_96px] items-end gap-2 border-t border-[rgb(255_255_255/10%)] pt-2.5">
          <div>
            <label htmlFor="pit-fuel" className="mb-1 block text-xs text-[#a8a8a8]">
              Litros a añadir
            </label>
            <div className="flex items-stretch gap-1.5">
              <input
                id="pit-fuel"
                type="number"
                min={0}
                step="0.5"
                disabled={formLocked || !refuel}
                placeholder="Auto"
                value={fuelText}
                onChange={(e) => setFuelText(e.target.value)}
                className="fda-input tabular min-h-10 text-base font-semibold"
              />
              <button
                type="button"
                disabled={formLocked || !refuel}
                onClick={() => adjustFuel(-5)}
                className="btn-base btn-secondary min-h-10 px-2.5 font-mono text-xs"
              >
                −5
              </button>
              <button
                type="button"
                disabled={formLocked || !refuel}
                onClick={() => adjustFuel(5)}
                className="btn-base btn-secondary min-h-10 px-2.5 font-mono text-xs"
              >
                +5
              </button>
              <button
                type="button"
                disabled={formLocked || !refuel || !hasAutoRecommendation}
                onClick={fillRecommended}
                className="btn-base btn-secondary min-h-10 px-2.5 text-xs"
              >
                Auto
              </button>
            </div>
          </div>

          <div>
            <label htmlFor="pit-lap" className="mb-1 block text-xs text-[#a8a8a8]">
              Vuelta objetivo
            </label>
            <input
              id="pit-lap"
              type="number"
              min={1}
              disabled={formLocked}
              placeholder="Auto"
              value={targetLapText}
              onChange={(e) => setTargetLapText(e.target.value)}
              className="fda-input tabular min-h-10 text-base font-semibold"
            />
          </div>
        </div>

        {/* Service Pill Switch Toggles */}
        <div className="grid grid-cols-3 gap-1.5 rounded-[4px] border border-[rgb(255_255_255/10%)] bg-[#1f1f1f] px-2 py-1">
          <SwitchPill
            label="Gomas"
            checked={changeTyres}
            disabled={formLocked}
            onToggle={() => setChangeTyres((v) => !v)}
          />
          <SwitchPill
            label="Gasolina"
            checked={refuel}
            disabled={formLocked}
            onToggle={() => setRefuel((v) => !v)}
          />
          <SwitchPill
            label="Daños"
            checked={repairBodywork}
            disabled={formLocked}
            onToggle={() => setRepairBodywork((v) => !v)}
          />
        </div>

        {/* Explicit Two-Step Confirmation Actions */}
        <div className="grid grid-cols-[1fr_auto] gap-2">
          {isAwaiting ? (
            <>
              <button
                type="button"
                disabled={isBusy}
                onClick={() => void handleConfirm()}
                className="btn-base btn-primary min-h-10 px-4 text-sm font-bold"
              >
                <Check className="h-4 w-4" strokeWidth={2} />
                Confirmar parada
              </button>
              <button
                type="button"
                disabled={isBusy}
                onClick={() => void handleCancel()}
                className="btn-base btn-secondary min-h-10 px-3.5 text-sm"
              >
                Cancelar
              </button>
            </>
          ) : (
            <>
              <button
                type="button"
                disabled={isBusy}
                onClick={() => void handlePrepare()}
                className="btn-base btn-primary min-h-10 px-4 text-sm font-bold"
              >
                Preparar parada
              </button>
              {isConfirmed ? (
                <button
                  type="button"
                  disabled={isBusy}
                  onClick={() => void handleCancel()}
                  className="btn-base btn-secondary min-h-10 px-3.5 text-sm"
                >
                  Cancelar
                </button>
              ) : null}
            </>
          )}
        </div>

        {/* Summary & Honest AC1 Safe-Mode Note */}
        <div className="rounded-[4px] border border-[rgb(255_255_255/10%)] bg-[#0b0b0b] px-2.5 py-2 text-xs">
          {activeSummaryLine ? (
            <div className="mb-1 flex items-center gap-1.5 font-mono text-[#10b981]">
              <Check className="h-3.5 w-3.5 shrink-0" strokeWidth={2} />
              <span className="truncate">{activeSummaryLine}</span>
            </div>
          ) : null}
          {isAwaiting && pitStop?.confirmation_prompt ? (
            <p className="mb-1 text-[#f59e0b]">{pitStop.confirmation_prompt}</p>
          ) : null}
          {pitStop && pitStop.warnings.length > 0 && pitStop.status !== "IDLE" && pitStop.status !== "CANCELLED" ? (
            <ul className="mb-1 space-y-0.5 text-[11px] text-[#f59e0b]">
              {pitStop.warnings.map((warn, idx) => (
                <li key={idx}>{warn}</li>
              ))}
            </ul>
          ) : null}
          {isConfirmed && pitStop?.execution_note ? (
            <p className="mb-1 text-[11px] text-[#d4d4d4]">{pitStop.execution_note}</p>
          ) : null}
          <div className="flex items-start gap-1.5 text-[11px] leading-relaxed text-[#a8a8a8]">
            <Shield className="mt-0.5 h-3.5 w-3.5 shrink-0 text-[#a8a8a8]" strokeWidth={1.5} />
            <span>
              {capabilities?.supports_pitstop_write === false
                ? "Modo Asistido Seguro — aplica el ajuste en Quick Pits al entrar."
                : capabilities?.pitstop_limitation_note ??
                  "Modo Asistido Seguro — aplica el ajuste en Quick Pits al entrar."}
            </span>
          </div>
        </div>
      </div>
    </section>
  );
}
