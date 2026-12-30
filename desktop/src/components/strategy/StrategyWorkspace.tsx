import { ArrowRight, CheckCircle2, Info } from "lucide-react";
import { useCallback, useEffect, useState } from "react";
import { engineerApi } from "../../services/api";
import { useEngineerStore, useTelemetry } from "../../state/useEngineerStore";
import type {
  CarTrackGroupSummary,
  ManualCompoundOverride,
  RaceRulesConfig,
  StrategyWorkspacePayload,
} from "../../types/engineer";
import { CompoundProfilesStrip } from "./CompoundProfilesStrip";
import { RaceRulesBar } from "./RaceRulesBar";
import { StintDegradationChart } from "./StintDegradationChart";
import { StrategyRankingsTable } from "./StrategyRankingsTable";

interface StrategyWorkspaceProps {
  onNavigateToLive?: () => void;
}

export function StrategyWorkspace({ onNavigateToLive }: StrategyWorkspaceProps) {
  const telemetry = useTelemetry();
  const setLastError = useEngineerStore((s) => s.setLastError);

  const [groups, setGroups] = useState<CarTrackGroupSummary[]>([]);
  const [workspace, setWorkspace] = useState<StrategyWorkspacePayload | null>(null);
  const [useLiveState, setUseLiveState] = useState(true);
  const [selectedPlanId, setSelectedPlanId] = useState<string | null>(null);
  const [isLoading, setIsLoading] = useState(true);
  const [isApplyingPit, setIsApplyingPit] = useState(false);
  const [pitSyncedMessage, setPitSyncedMessage] = useState<string | null>(null);

  const loadWorkspace = useCallback(
    async (carModel?: string, trackName?: string, trackConfig?: string) => {
      setIsLoading(true);
      try {
        const [loadedGroups, ws] = await Promise.all([
          engineerApi.listCarTrackGroups(),
          engineerApi.getStrategyWorkspace({ carModel, trackName, trackConfig }),
        ]);
        setGroups(loadedGroups);
        setWorkspace(ws);
        setUseLiveState(ws.is_live_session_matching);
        setSelectedPlanId((prev) =>
          ws.plans.some((p) => p.id === prev) ? prev : (ws.plans[0]?.id ?? null),
        );
      } catch (err) {
        setLastError(
          err instanceof Error ? err.message : "No se pudo cargar el simulador de estrategia.",
        );
      } finally {
        setIsLoading(false);
      }
    },
    [setLastError],
  );

  useEffect(() => {
    void loadWorkspace();
  }, [loadWorkspace]);

  // If telemetry connects to a new car/track and workspace was empty, auto-load it
  const liveCar = telemetry?.car_model ?? "";
  const liveTrack = telemetry?.track_name ?? "";
  const liveCfg = telemetry?.track_config ?? "";
  useEffect(() => {
    if (liveCar && liveTrack && workspace && !workspace.car_model) {
      void loadWorkspace(liveCar, liveTrack, liveCfg);
    }
  }, [liveCar, liveTrack, liveCfg, workspace, loadWorkspace]);

  const runSimulation = async (
    nextRules: RaceRulesConfig,
    nextUseLive: boolean,
  ) => {
    if (!workspace) return;
    try {
      const updated = await engineerApi.simulateRaceStrategy({
        car_model: workspace.car_model,
        track_name: workspace.track_name,
        track_config: workspace.track_config,
        use_live_state: nextUseLive,
        rules: nextRules,
      });
      setWorkspace(updated);
      setSelectedPlanId((prev) =>
        updated.plans.some((p) => p.id === prev) ? prev : (updated.plans[0]?.id ?? null),
      );
    } catch (err) {
      setLastError(
        err instanceof Error ? err.message : "No se pudo recalcular la estrategia.",
      );
    }
  };

  const handleSaveManualOverride = (override: ManualCompoundOverride) => {
    if (!workspace) return;
    const filtered = workspace.rules.manual_compound_overrides.filter(
      (m) => m.compound.toLowerCase() !== override.compound.toLowerCase(),
    );
    const nextRules: RaceRulesConfig = {
      ...workspace.rules,
      manual_compound_overrides: [...filtered, override],
    };
    void runSimulation(nextRules, useLiveState);
  };

  const handleClearManualOverride = (compound: string) => {
    if (!workspace) return;
    const nextRules: RaceRulesConfig = {
      ...workspace.rules,
      manual_compound_overrides: workspace.rules.manual_compound_overrides.filter(
        (m) => m.compound.toLowerCase() !== compound.toLowerCase(),
      ),
    };
    void runSimulation(nextRules, useLiveState);
  };

  const handleSavePreset = async (name: string) => {
    if (!workspace) return;
    try {
      const saved = await engineerApi.saveRaceRulesPreset({
        name,
        carModel: workspace.car_model,
        trackName: workspace.track_name,
        trackConfig: workspace.track_config,
        rules: workspace.rules,
      });
      await runSimulation(saved.rules, useLiveState);
    } catch (err) {
      setLastError(err instanceof Error ? err.message : "No se pudo guardar el reglamento.");
    }
  };

  const handleDeletePreset = async (presetId: string) => {
    if (!workspace) return;
    try {
      await engineerApi.deleteRaceRulesPreset(presetId);
      await loadWorkspace(
        workspace.car_model,
        workspace.track_name,
        workspace.track_config,
      );
    } catch (err) {
      setLastError(err instanceof Error ? err.message : "No se pudo eliminar el reglamento.");
    }
  };

  const handlePinPlan = async (planId: string | null) => {
    try {
      await engineerApi.pinActiveStrategy(planId);
      setWorkspace((prev) =>
        prev
          ? {
              ...prev,
              pinned_plan_id: planId,
              plans: prev.plans.map((p) => ({ ...p, is_pinned: p.id === planId })),
            }
          : null,
      );
    } catch (err) {
      setLastError(err instanceof Error ? err.message : "No se pudo fijar la estrategia.");
    }
  };

  const handleApplyToPitStop = async (planId: string) => {
    setIsApplyingPit(true);
    setPitSyncedMessage(null);
    try {
      await engineerApi.pinActiveStrategy(planId);
      const pitPlan = await engineerApi.applyStrategyToPitStop(planId);
      setPitSyncedMessage(
        `Parada precargada en Box: ${pitPlan.compound ?? "Compuesto"} · +${pitPlan.fuel_to_add_liters.toFixed(1)} L${pitPlan.target_lap ? ` · Vuelta ${pitPlan.target_lap}` : ""} (pendiente de tu confirmación).`,
      );
    } catch (err) {
      setLastError(
        err instanceof Error ? err.message : "No se pudo enviar la estrategia al box.",
      );
    } finally {
      setIsApplyingPit(false);
    }
  };

  if (isLoading && !workspace) {
    return (
      <div
        data-testid="strategy-workspace-loading"
        className="fda-panel p-6 text-xs text-[#a8a8a8]"
      >
        Cargando optimizador multivariable de estrategias FDA…
      </div>
    );
  }

  if (!workspace) {
    return null;
  }

  const primaryPlan =
    workspace.plans.find((p) => p.id === selectedPlanId) ?? workspace.plans[0] ?? null;
  const comparisonPlan =
    workspace.plans.find((p) => p.is_feasible && p.id !== primaryPlan?.id) ?? null;

  return (
    <div data-testid="strategy-workspace" className="flex flex-col gap-3">
      <RaceRulesBar
        carTrackGroups={groups}
        selectedCarModel={workspace.car_model}
        selectedTrackName={workspace.track_name}
        selectedTrackConfig={workspace.track_config}
        isLiveMatching={workspace.is_live_session_matching}
        useLiveState={useLiveState}
        estimatedTotalLaps={workspace.estimated_total_race_laps}
        rules={workspace.rules}
        presets={workspace.presets}
        pitProfile={workspace.pit_profile}
        onSelectCarTrack={(car, track, cfg) => void loadWorkspace(car, track, cfg)}
        onToggleUseLiveState={(nextLive) => {
          setUseLiveState(nextLive);
          void runSimulation(workspace.rules, nextLive);
        }}
        onChangeRules={(updated) => void runSimulation(updated, useLiveState)}
        onSavePreset={(name) => void handleSavePreset(name)}
        onDeletePreset={(id) => void handleDeletePreset(id)}
      />

      {/* Status / Tactical Banner */}
      <div className="flex flex-wrap items-center justify-between gap-2 rounded-[4px] border border-[rgb(255_255_255/10%)] bg-[#161616] px-3.5 py-2 text-xs">
        <span className="flex items-center gap-2 text-[#d4d4d8]">
          <Info className="h-3.5 w-3.5 shrink-0 text-[#38bdf8]" strokeWidth={1.7} />
          <span>{workspace.status_note}</span>
        </span>
        {workspace.tactical_advice?.fuel_save?.is_viable ? (
          <span className="rounded border border-[#10b981]/35 bg-[#10b981]/12 px-2 py-0.5 font-medium text-[#10b981]">
            {workspace.tactical_advice.fuel_save.summary}
          </span>
        ) : null}
      </div>

      {pitSyncedMessage ? (
        <div
          role="status"
          data-testid="strategy-pit-synced-banner"
          className="flex flex-wrap items-center justify-between gap-2 rounded-[4px] border border-[#10b981]/40 bg-[#10b981]/12 px-3.5 py-2 text-xs text-white"
        >
          <span className="flex items-center gap-2">
            <CheckCircle2 className="h-4 w-4 shrink-0 text-[#10b981]" strokeWidth={1.8} />
            <span>{pitSyncedMessage}</span>
          </span>
          {onNavigateToLive ? (
            <button
              type="button"
              onClick={onNavigateToLive}
              className="btn-base btn-secondary min-h-7 gap-1 px-2.5 text-xs"
            >
              <span>Ver en En Pista</span>
              <ArrowRight className="h-3.5 w-3.5" strokeWidth={1.7} />
            </button>
          ) : null}
        </div>
      ) : null}

      <CompoundProfilesStrip
        profiles={workspace.compound_profiles}
        manualOverrides={workspace.rules.manual_compound_overrides}
        onSaveManualOverride={handleSaveManualOverride}
        onClearManualOverride={handleClearManualOverride}
      />

      <StrategyRankingsTable
        plans={workspace.plans}
        selectedPlanId={primaryPlan?.id ?? null}
        pinnedPlanId={workspace.pinned_plan_id}
        isApplyingToPit={isApplyingPit}
        onSelectPlanForChart={setSelectedPlanId}
        onPinPlan={(pid) => void handlePinPlan(pid)}
        onApplyToPitStop={(pid) => void handleApplyToPitStop(pid)}
      />

      <StintDegradationChart
        primaryPlan={primaryPlan}
        comparisonPlan={comparisonPlan}
      />
    </div>
  );
}
