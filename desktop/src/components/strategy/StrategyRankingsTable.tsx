import { AlertTriangle, Check, Pin, Trophy, Wrench } from "lucide-react";
import type { OptimizedStrategyPlan } from "../../types/engineer";
import { formatRaceDurationMs, getCompoundStyle } from "./compoundColors";

interface StrategyRankingsTableProps {
  plans: OptimizedStrategyPlan[];
  selectedPlanId: string | null;
  pinnedPlanId: string | null;
  isApplyingToPit: boolean;
  onSelectPlanForChart: (planId: string) => void;
  onPinPlan: (planId: string | null) => void;
  onApplyToPitStop: (planId: string) => void;
}

export function StrategyRankingsTable({
  plans,
  selectedPlanId,
  pinnedPlanId,
  isApplyingToPit,
  onSelectPlanForChart,
  onPinPlan,
  onApplyToPitStop,
}: StrategyRankingsTableProps) {
  if (plans.length === 0) {
    return (
      <section className="fda-panel p-4 text-xs text-[#a8a8a8]">
        No hay estrategias calculables todavía. Rueda un par de vueltas limpias en práctica o usa el botón{" "}
        <strong className="text-white">Estimar</strong> en un compuesto para simular escenarios pre-carrera.
      </section>
    );
  }

  return (
    <section
      data-testid="strategy-rankings-table"
      className="fda-panel overflow-hidden"
      aria-label="Ranking de estrategias por tiempo total"
    >
      <header className="flex flex-wrap items-center justify-between gap-2 border-b border-[rgb(255_255_255/10%)] px-4 py-2.5">
        <h3 className="flex items-center gap-2 text-sm font-bold text-white">
          <Trophy className="h-4 w-4 text-[#10b981]" strokeWidth={1.6} />
          <span>Ranking Multivariable por Tiempo Total a Bandera a Cuadros</span>
        </h3>
        <span className="text-[11px] text-[#a8a8a8]">
          Incluye pérdida por masa de combustible, degradación por vuelta, cliff y servicio en boxes
        </span>
      </header>

      <div className="divide-y divide-[rgb(255_255_255/8%)]">
        {plans.map((plan, index) => {
          const isSelected = selectedPlanId === plan.id;
          const isPinned = pinnedPlanId === plan.id;
          const totalLaps = plan.stints.reduce((acc, s) => acc + Math.max(1, s.laps), 0);

          const deltaBadge =
            !plan.is_feasible
              ? { text: "No viable", cls: "border-[#e10600]/40 bg-[#e10600]/12 text-[#ff8986]" }
              : plan.delta_vs_best_ms === 0 || plan.is_recommended
                ? { text: "Óptima", cls: "border-[#10b981]/40 bg-[#10b981]/15 text-[#10b981]" }
                : plan.delta_vs_best_ms !== null
                  ? {
                      text: `+${(plan.delta_vs_best_ms / 1000).toFixed(1)} s`,
                      cls: "border-[rgb(255_255_255/14%)] bg-[#26262a] text-white",
                    }
                  : { text: "Viable", cls: "border-[#10b981]/30 bg-[#10b981]/10 text-[#10b981]" };

          return (
            <div
              key={plan.id}
              data-testid={`strategy-plan-row-${index}`}
              onClick={() => onSelectPlanForChart(plan.id)}
              className={`cursor-pointer px-4 py-3 transition-colors ${
                isSelected
                  ? "border-l-2 border-l-[#e10600] bg-[#1d1d22]"
                  : plan.is_recommended
                    ? "border-l-2 border-l-[#10b981] bg-[#10b981]/[0.05] hover:bg-[#1b1f1e]"
                    : "hover:bg-[#1a1a1d]"
              }`}
            >
              <div className="flex flex-wrap items-center justify-between gap-3">
                {/* Plan Title & Delta */}
                <div className="flex min-w-0 items-center gap-2.5">
                  <span className="tabular flex h-6 w-6 shrink-0 items-center justify-center rounded bg-[#26262a] text-xs font-bold text-white">
                    #{index + 1}
                  </span>
                  <div className="min-w-0">
                    <div className="flex flex-wrap items-center gap-2">
                      <strong className="text-sm font-bold text-white">{plan.label}</strong>
                      <span
                        className={`tabular rounded border px-1.5 py-0.5 text-[11px] font-semibold ${deltaBadge.cls}`}
                      >
                        {deltaBadge.text}
                      </span>
                      {isPinned ? (
                        <span className="inline-flex items-center gap-1 rounded border border-[#38bdf8]/40 bg-[#082438] px-1.5 py-0.5 text-[10px] font-semibold text-[#7dd3fc]">
                          <Check className="h-2.5 w-2.5" strokeWidth={2} />
                          Plan fijado
                        </span>
                      ) : null}
                    </div>
                    <p className="mt-0.5 text-xs text-[#a8a8a8]">{plan.rationale}</p>
                  </div>
                </div>

                {/* Key Race Numbers + Action Buttons */}
                <div className="flex flex-wrap items-center gap-3">
                  <div className="text-right">
                    <div className="text-[10px] text-[#a8a8a8]">Tiempo total est.</div>
                    <div className="tabular text-sm font-bold text-white">
                      {formatRaceDurationMs(plan.estimated_total_time_ms)}
                    </div>
                  </div>

                  <div className="text-right">
                    <div className="text-[10px] text-[#a8a8a8]">Salida parrilla</div>
                    <div className="tabular text-sm font-semibold text-white">
                      {plan.starting_fuel_liters.toFixed(1)} L
                    </div>
                  </div>

                  <div
                    className="flex items-center gap-1.5"
                    onClick={(e) => e.stopPropagation()}
                  >
                    <button
                      type="button"
                      disabled={!plan.is_feasible}
                      onClick={() => onPinPlan(isPinned ? null : plan.id)}
                      className={`btn-base min-h-8 gap-1 px-2.5 text-xs ${
                        isPinned ? "border border-[#38bdf8]/45 bg-[#082438] text-[#7dd3fc]" : "btn-secondary"
                      }`}
                    >
                      <Pin className="h-3.5 w-3.5" strokeWidth={1.6} />
                      <span>{isPinned ? "Fijado" : "Fijar plan"}</span>
                    </button>

                    {plan.stops > 0 && plan.is_feasible ? (
                      <button
                        type="button"
                        disabled={isApplyingToPit}
                        onClick={() => onApplyToPitStop(plan.id)}
                        data-testid={`apply-pit-btn-${index}`}
                        className="btn-base btn-primary min-h-8 gap-1.5 px-2.5 text-xs"
                      >
                        <Wrench className="h-3.5 w-3.5" strokeWidth={1.6} />
                        <span>Cargar en Box</span>
                      </button>
                    ) : null}
                  </div>
                </div>
              </div>

              {/* Visual Stint Proportion Bar */}
              {plan.stints.length > 0 && totalLaps > 0 ? (
                <div className="mt-2.5 flex w-full overflow-hidden rounded-[3px] border border-[rgb(255_255_255/12%)] bg-[#111113]">
                  {plan.stints.map((stint, sIdx) => {
                    const st = getCompoundStyle(stint.compound);
                    const widthPct = (Math.max(1, stint.laps) / totalLaps) * 100;
                    const fuelAdd =
                      sIdx > 0 ? plan.fuel_to_add_per_stop_liters[sIdx - 1] ?? 0 : null;
                    return (
                      <div
                        key={stint.stint_index}
                        style={{ width: `${widthPct.toFixed(2)}%` }}
                        className={`relative flex min-w-[72px] items-center justify-between gap-1 px-2 py-1 text-[11px] ${
                          sIdx > 0 ? "border-l-2 border-l-[#0b0b0b]" : ""
                        } ${st.badgeBg}`}
                      >
                        <span className={`truncate font-semibold ${st.badgeText}`}>
                          {st.shortCode} · V{stint.start_lap}–V{stint.end_lap} ({stint.laps}v)
                        </span>
                        <span className="tabular shrink-0 text-[10px] text-[#d4d4d8]">
                          {fuelAdd !== null && fuelAdd > 0
                            ? `+${fuelAdd.toFixed(1)}L`
                            : stint.projected_end_wear_pct !== null
                              ? `${stint.projected_end_wear_pct.toFixed(0)}% goma`
                              : `${stint.fuel_start_liters.toFixed(0)}L`}
                        </span>
                      </div>
                    );
                  })}
                </div>
              ) : null}

              {/* Warnings */}
              {plan.warnings.length > 0 ? (
                <div className="mt-2 flex flex-wrap items-center gap-2 text-[11px] text-[#fcd34d]">
                  <AlertTriangle className="h-3.5 w-3.5 shrink-0 text-[#f59e0b]" strokeWidth={1.7} />
                  <span>{plan.warnings.join(" · ")}</span>
                </div>
              ) : null}
            </div>
          );
        })}
      </div>
    </section>
  );
}
