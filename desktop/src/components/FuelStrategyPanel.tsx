import { AlertTriangle, Check, Fuel, Leaf, Wrench } from "lucide-react";
import { useState } from "react";
import { engineerApi } from "../services/api";
import {
  useEngineerStore,
  useFuelTelemetry,
  useStrategy,
  useTelemetry,
} from "../state/useEngineerStore";
import { getCompoundStyle } from "./strategy/compoundColors";

export function FuelStrategyPanel() {
  const strategy = useStrategy();
  const fuelMeta = useFuelTelemetry();
  const telemetry = useTelemetry();
  const setLastError = useEngineerStore((s) => s.setLastError);
  const [isSyncingPit, setIsSyncingPit] = useState(false);

  const handleQuickApplyToPit = async (planId?: string | null) => {
    if (isSyncingPit) return;
    setIsSyncingPit(true);
    setLastError(null);
    try {
      await engineerApi.applyStrategyToPitStop(planId ?? null);
    } catch (err) {
      setLastError(
        err instanceof Error ? err.message : "No se pudo cargar la estrategia en el box.",
      );
    } finally {
      setIsSyncingPit(false);
    }
  };

  const tactical = strategy?.tactical_advice ?? null;

  const metrics = strategy?.fuel_metrics;
  const maxFuel = fuelMeta.maxFuelLiters;
  const currentFuel = fuelMeta.fuelLiters;
  const fuelRatio = maxFuel > 0 ? Math.max(0, Math.min(1, currentFuel / maxFuel)) : 0;

  const reserveLiters =
    metrics?.conservative_per_lap_liters && strategy
      ? metrics.conservative_per_lap_liters * strategy.safety_margin_laps
      : 0;
  const reservePct =
    maxFuel > 0 && reserveLiters > 0
      ? Math.max(5, Math.min(35, (reserveLiters / maxFuel) * 100))
      : 10;

  const isLowFuel =
    strategy?.status === "OK" &&
    strategy.laps_of_fuel_safe !== null &&
    strategy.laps_of_fuel_safe <= 2.0;

  const qualityPill =
    metrics?.quality === "DERIVED"
      ? {
          cls: "border-[#10b981]/25 bg-[#10b981]/10 text-[#10b981]",
          label: `${metrics.sample_laps_count} vueltas limpias`,
          hasCheck: true,
        }
      : metrics?.quality === "MANUAL_PROFILE"
        ? {
            cls: "border-[#f59e0b]/25 bg-[#f59e0b]/10 text-[#f59e0b]",
            label: "Perfil manual",
            hasCheck: false,
          }
        : metrics?.quality === "LIVE"
          ? {
              cls: "border-[#10b981]/25 bg-[#10b981]/10 text-[#10b981]",
              label: "En vivo",
              hasCheck: true,
            }
          : {
              cls: "border-[rgb(255_255_255/10%)] bg-[#1f1f1f] text-[#a8a8a8]",
              label: "Sin vueltas válidas",
              hasCheck: false,
            };

  const totalLaps = telemetry?.total_laps ?? 0;
  const currentLap = telemetry?.completed_laps ?? 0;
  const pitWinStart = strategy?.pit_window_start ?? null;
  const pitWinEnd = strategy?.pit_window_end ?? null;
  const recommendedLap = strategy?.recommended_pit_lap ?? null;

  const showTimeline = totalLaps > 0 && totalLaps <= 30;
  const lapNodes = showTimeline ? Array.from({ length: totalLaps }, (_, i) => i + 1) : [];
  const winLeftPct =
    showTimeline && pitWinStart !== null && pitWinEnd !== null && pitWinEnd >= pitWinStart
      ? ((Math.max(1, pitWinStart) - 1) / totalLaps) * 100
      : 0;
  const winWidthPct =
    showTimeline && pitWinStart !== null && pitWinEnd !== null && pitWinEnd >= pitWinStart
      ? ((Math.min(totalLaps, pitWinEnd) - Math.max(1, pitWinStart) + 1) / totalLaps) * 100
      : 0;

  const preferredOption =
    strategy?.strategy_options.find((o) => o.stops === 1 && o.is_feasible) ??
    strategy?.strategy_options.find((o) => o.is_feasible && o.stops > 0) ??
    strategy?.strategy_options.find((o) => o.is_feasible);

  return (
    <section
      data-testid="fuel-strategy-panel"
      className="fda-panel flex min-h-0 flex-col overflow-hidden"
      aria-label="Combustible y Estrategia"
    >
      {/* Panel Header */}
      <header className="flex min-h-11 shrink-0 flex-wrap items-center justify-between gap-2 border-b border-[rgb(255_255_255/10%)] px-4 py-1.5 sm:px-[18px]">
        <h2 className="flex items-center gap-2.5 text-[15px] leading-tight font-bold text-white">
          <Fuel className="h-4 w-4 text-[#a8a8a8]" strokeWidth={1.5} />
          Combustible y Estrategia
        </h2>
        <span
          className={`inline-flex items-center gap-1 rounded border px-2 py-0.5 text-[11px] font-medium ${qualityPill.cls}`}
        >
          {qualityPill.hasCheck ? <Check className="h-3 w-3" strokeWidth={2} /> : null}
          {qualityPill.label}
        </span>
      </header>

      {/* Body */}
      <div className="flex flex-1 min-h-0 flex-col justify-between gap-2.5 overflow-y-auto px-4 py-2.5 sm:px-[18px]">
        {/* Primary Autonomy KPI + Tank Gauge */}
        <div className="grid items-center gap-3 sm:grid-cols-[0.88fr_1fr] sm:gap-5">
          <div>
            <div className="fda-eyebrow">Autonomía segura</div>
            <div className="mt-0.5 flex items-baseline gap-2 leading-none">
              <strong
                className={`tabular text-[40px] font-bold tracking-[-0.06em] ${
                  isLowFuel ? "text-[#e10600]" : "text-white"
                }`}
              >
                {strategy?.laps_of_fuel_safe !== null && strategy?.laps_of_fuel_safe !== undefined
                  ? strategy.laps_of_fuel_safe.toFixed(1)
                  : "--"}
              </strong>
              <span className="text-base font-medium text-white">vueltas</span>
            </div>
            <div className="mt-1 text-xs text-[#a8a8a8]">
              Margen{" "}
              <span className="tabular text-white">
                {strategy?.safety_margin_laps.toFixed(1) ?? "1.0"}
              </span>{" "}
              vta
              {strategy?.laps_of_fuel_raw !== null && strategy?.laps_of_fuel_raw !== undefined ? (
                <>
                  {" · "}
                  <span className="tabular">{strategy.laps_of_fuel_raw.toFixed(1)}</span> límite
                </>
              ) : null}
            </div>
          </div>

          <div className="rounded-[4px] border border-[rgb(255_255_255/10%)] bg-[#1f1f1f] px-3 py-2">
            <div className="flex flex-wrap items-center justify-between gap-2">
              <span className="fda-eyebrow">Depósito</span>
              <span className="tabular whitespace-nowrap text-[17px] font-semibold text-white">
                {fuelMeta.hasTelemetry ? (
                  <>
                    {currentFuel.toFixed(1)}{" "}
                    <span className="text-xs font-normal text-[#a8a8a8]">
                      / {maxFuel.toFixed(0)} L
                    </span>
                  </>
                ) : (
                  "--"
                )}
              </span>
            </div>
            <div
              role="meter"
              aria-label="Depósito de combustible"
              aria-valuenow={currentFuel}
              aria-valuemin={0}
              aria-valuemax={maxFuel || 100}
              className="relative mt-1.5 h-2.5 rounded-[2px] bg-[#2a2a2a]"
            >
              <div
                className={`h-full rounded-[2px] ${isLowFuel ? "bg-[#e10600]" : "bg-[#10b981]"}`}
                style={{ width: `${(fuelRatio * 100).toFixed(1)}%` }}
              />
              <span
                className="absolute inset-y-[-2px] w-0.5 bg-[#f59e0b]"
                style={{ left: `${reservePct.toFixed(1)}%` }}
              />
            </div>
            <div className="mt-1 flex justify-between text-[11px] text-[#a8a8a8]">
              <span className="text-[#f59e0b]">│ Reserva</span>
              <span className="tabular">{maxFuel > 0 ? `${maxFuel.toFixed(0)} L` : "--"}</span>
            </div>
          </div>
        </div>

        {/* 3 Secondary KPI Cards */}
        <dl className="grid grid-cols-1 gap-2 sm:grid-cols-3">
          <div className="rounded-[4px] border border-[rgb(255_255_255/10%)] bg-[#1f1f1f] px-2.5 py-1.5">
            <dt className="text-xs text-[#a8a8a8]">Consumo medio</dt>
            <dd className="tabular mt-0.5 text-[15px] font-semibold text-white">
              {metrics?.avg_per_lap_liters !== null && metrics?.avg_per_lap_liters !== undefined ? (
                <>
                  <span>{`${metrics.avg_per_lap_liters.toFixed(2)} L`}</span>
                  <span className="text-xs font-normal text-[#a8a8a8]">/vta</span>
                </>
              ) : (
                "--"
              )}
            </dd>
          </div>

          <div className="rounded-[4px] border border-[rgb(255_255_255/10%)] bg-[#1f1f1f] px-2.5 py-1.5">
            <dt className="text-xs text-[#a8a8a8]">Necesario para terminar</dt>
            <dd
              className={`tabular mt-0.5 text-[15px] font-semibold ${
                strategy?.recommended_fuel_to_add_liters !== null &&
                strategy?.recommended_fuel_to_add_liters !== undefined &&
                strategy.recommended_fuel_to_add_liters > 0
                  ? "text-[#f59e0b]"
                  : "text-white"
              }`}
            >
              {strategy?.recommended_fuel_to_add_liters !== null &&
              strategy?.recommended_fuel_to_add_liters !== undefined ? (
                strategy.recommended_fuel_to_add_liters > 0 ? (
                  <>
                    +{strategy.recommended_fuel_to_add_liters.toFixed(1)}
                    <span className="text-xs font-normal text-[#a8a8a8]"> L</span>
                  </>
                ) : (
                  <span className="text-[#10b981]">Cubierto</span>
                )
              ) : (
                "--"
              )}
            </dd>
          </div>

          <div className="rounded-[4px] border border-[rgb(255_255_255/10%)] bg-[#1f1f1f] px-2.5 py-1.5">
            <dt className="text-xs text-[#a8a8a8]">Parada óptima</dt>
            <dd className="tabular mt-0.5 flex items-center justify-between gap-1 text-[15px] font-semibold text-white">
              <span>{recommendedLap !== null ? `Vuelta ${recommendedLap}` : "--"}</span>
              {tactical?.limiting_wheel && tactical.estimated_tyre_laps_left !== null ? (
                <span
                  title="Vida segura restante de la rueda más exigida"
                  className="rounded border border-[rgb(255_255_255/12%)] bg-[#161616] px-1.5 py-0.5 font-mono text-[10px] font-medium text-[#a8a8a8]"
                >
                  {tactical.limiting_wheel} ~{tactical.estimated_tyre_laps_left.toFixed(0)}v
                </span>
              ) : null}
            </dd>
          </div>
        </dl>

        {/* Live Tactical Alerts: Lift & Coast Fuel Save or Real-vs-Practice Wear Drift */}
        {tactical?.fuel_save?.is_viable ? (
          <div
            data-testid="fuel-save-banner"
            className="flex items-start gap-2 rounded-[4px] border border-[#10b981]/35 bg-[#10b981]/10 px-3 py-2 text-xs text-[#d1fae5]"
          >
            <Leaf className="mt-0.5 h-3.5 w-3.5 shrink-0 text-[#10b981]" strokeWidth={1.75} />
            <span>{tactical.fuel_save.summary}</span>
          </div>
        ) : tactical?.wear_drift_warning ? (
          <div
            data-testid="wear-drift-banner"
            className="flex items-start gap-2 rounded-[4px] border border-[#f59e0b]/40 bg-[#f59e0b]/10 px-3 py-2 text-xs text-[#fde68a]"
          >
            <AlertTriangle className="mt-0.5 h-3.5 w-3.5 shrink-0 text-[#f59e0b]" strokeWidth={1.75} />
            <span>{tactical.wear_drift_warning}</span>
          </div>
        ) : null}

        {/* Dynamic Race Timeline */}
        {showTimeline ? (
          <div className="border-t border-[rgb(255_255_255/10%)] pt-2">
            <div className="mb-1 flex flex-wrap items-center justify-between gap-2 text-xs">
              <span className="font-semibold text-white">Cronología de carrera</span>
              {pitWinStart !== null && pitWinEnd !== null && pitWinEnd > 0 ? (
                <span className="flex items-center gap-1.5 text-[11px] text-[#f59e0b]">
                  <span className="h-2 w-2 rounded-[1px] bg-[#f59e0b]/30 ring-1 ring-[#f59e0b]/60" />
                  Ventana de boxes · V{pitWinStart}–V{pitWinEnd}
                </span>
              ) : null}
            </div>

            <div
              className="relative grid pt-4 text-center font-mono text-[11px]"
              style={{ gridTemplateColumns: `repeat(${totalLaps}, minmax(0, 1fr))` }}
              aria-label={`Vuelta actual ${currentLap} de ${totalLaps}`}
            >
              <div className="pointer-events-none absolute inset-x-0 top-[21px] h-px bg-[#535353]" />
              {winWidthPct > 0 ? (
                <div
                  className="pointer-events-none absolute top-[16px] h-3 rounded-[2px] border border-[#f59e0b]/35 bg-[#f59e0b]/15"
                  style={{ left: `${winLeftPct}%`, width: `${winWidthPct}%` }}
                />
              ) : null}

              {lapNodes.map((lap) => {
                const isCurrent = lap === currentLap;
                const isRecommended = lap === recommendedLap;
                return (
                  <div
                    key={lap}
                    className={`relative flex flex-col items-center ${
                      isRecommended
                        ? "font-bold text-[#ff8986]"
                        : isCurrent
                          ? "font-bold text-white"
                          : "text-[#a8a8a8]"
                    }`}
                  >
                    {isRecommended ? (
                      <span className="absolute -top-4 whitespace-nowrap rounded-[2px] bg-[#e10600] px-1 text-[9px] leading-[14px] font-bold text-white">
                        BOX V{lap}
                      </span>
                    ) : null}
                    <span
                      className={`mt-0.5 mb-0.5 h-2 w-2 rounded-full ${
                        isRecommended
                          ? "bg-[#e10600] ring-2 ring-[#e10600]/40"
                          : isCurrent
                            ? "bg-white ring-2 ring-white/30"
                            : "scale-50 bg-[#888888]"
                      }`}
                    />
                    <span>{totalLaps <= 22 || lap === 1 || lap === totalLaps || lap % 5 === 0 || isCurrent || isRecommended ? lap : ""}</span>
                  </div>
                );
              })}
            </div>
          </div>
        ) : null}

        {/* Strategy Comparison Table or Honest Insufficient Data Message */}
        {strategy?.status === "INSUFFICIENT_DATA" ? (
          <div className="flex items-start gap-2 rounded-[4px] border border-[rgb(255_255_255/10%)] bg-[#1f1f1f] px-3 py-2 text-xs text-[#a8a8a8]">
            <AlertTriangle className="mt-0.5 h-3.5 w-3.5 shrink-0 text-[#f59e0b]" strokeWidth={1.75} />
            <span>{strategy.status_reason}</span>
          </div>
        ) : strategy && strategy.strategy_options.length > 0 ? (
          <div className="overflow-hidden rounded-[4px] border border-[rgb(255_255_255/10%)]">
            <table className="w-full text-left text-xs">
              <thead className="bg-[#1f1f1f] text-[#a8a8a8]">
                <tr>
                  <th className="w-[27%] px-2.5 py-1.5 font-medium">Estrategia</th>
                  <th className="w-[26%] px-2.5 py-1.5 font-medium">Vuelta</th>
                  <th className="w-[26%] px-2.5 py-1.5 font-medium">Carga</th>
                  <th className="px-2.5 py-1.5 font-medium">Estado</th>
                </tr>
              </thead>
              <tbody className="divide-y divide-[rgb(255_255_255/7%)]">
                {strategy.strategy_options.map((opt) => {
                  const isPreferred = preferredOption?.stops === opt.stops && opt.is_feasible;
                  const lapCell =
                    opt.pit_laps.length > 0 ? opt.pit_laps.map((l) => `V${l}`).join(", ") : "Sin parada";
                  const fuelCell =
                    opt.fuel_to_add_per_stop_liters.length === 0
                      ? "Sin carga"
                      : opt.fuel_to_add_per_stop_liters.length === 1
                        ? opt.fuel_to_add_per_stop_liters[0] > 0
                          ? `+${opt.fuel_to_add_per_stop_liters[0].toFixed(1)} L`
                          : "Sin carga"
                        : `${opt.fuel_to_add_per_stop_liters[0].toFixed(1)} L c/u`;

                  return (
                    <tr
                      key={opt.plan_id ?? opt.stops}
                      className={
                        isPreferred
                          ? "border-l-2 border-l-[#10b981] bg-[#10b981]/10 font-semibold text-white"
                          : "text-[#a8a8a8]"
                      }
                    >
                      <td className="px-2.5 py-1.5 text-white">
                        <div className="flex flex-wrap items-center gap-1">
                          <span>{opt.label}</span>
                          {opt.compounds_sequence && opt.compounds_sequence.length > 0 ? (
                            <span className="inline-flex items-center gap-0.5">
                              {opt.compounds_sequence.map((c, idx) => {
                                const st = getCompoundStyle(c);
                                return (
                                  <span
                                    key={`${c}-${idx}`}
                                    className={`rounded border px-1 text-[9px] font-bold ${st.badgeBg} ${st.badgeBorder} ${st.badgeText}`}
                                  >
                                    {st.shortCode}
                                  </span>
                                );
                              })}
                            </span>
                          ) : null}
                        </div>
                      </td>
                      <td className="tabular px-2.5 py-1.5 text-white">{lapCell}</td>
                      <td className="tabular px-2.5 py-1.5">{fuelCell}</td>
                      <td className="px-2.5 py-1.5">
                        <div className="flex items-center justify-between gap-1.5">
                          <span
                            className={`tabular font-semibold ${
                              !opt.is_feasible
                                ? "text-[#ff8986]"
                                : opt.delta_vs_best_ms === 0
                                  ? "text-[#10b981]"
                                  : "text-white"
                            }`}
                          >
                            {!opt.is_feasible
                              ? "No viable"
                              : opt.delta_vs_best_ms === 0
                                ? "Óptima"
                                : opt.delta_vs_best_ms !== null &&
                                    opt.delta_vs_best_ms !== undefined
                                  ? `+${(opt.delta_vs_best_ms / 1000).toFixed(1)} s`
                                  : "Viable"}
                          </span>
                          {opt.is_feasible && opt.stops > 0 ? (
                            <button
                              type="button"
                              disabled={isSyncingPit}
                              onClick={() => void handleQuickApplyToPit(opt.plan_id)}
                              title="Precargar parada de esta estrategia en Próxima Parada"
                              className="btn-base btn-secondary min-h-6 gap-1 px-1.5 py-0 text-[10px]"
                            >
                              <Wrench className="h-2.5 w-2.5" strokeWidth={1.7} />
                              <span>Box</span>
                            </button>
                          ) : null}
                        </div>
                      </td>
                    </tr>
                  );
                })}
              </tbody>
            </table>
          </div>
        ) : null}
      </div>
    </section>
  );
}
