import { useCallback, useMemo } from "react";
import type { ComparisonRefKind } from "../../types/engineer";
import { AnalysisControlHeader } from "./AnalysisControlHeader";
import { CarTrackBenchmarkBar } from "./CarTrackBenchmarkBar";
import { GhostCars3DViewer } from "./GhostCars3DViewer";
import { LivePedalInputWidget } from "./LivePedalInputWidget";
import { RacingLineDiffChart } from "./RacingLineDiffChart";
import { SetupValueComparisonPanel } from "./SetupValueComparisonPanel";
import { SyncedTelemetryCharts } from "./SyncedTelemetryCharts";
import { TimeDeltaDiffChart } from "./TimeDeltaDiffChart";
import { TimeLossCornersPanel } from "./TimeLossCornersPanel";
import { Track3DViewer } from "./Track3DViewer";
import { TrackLineMap } from "./TrackLineMap";
import { useAnalysisSessionData } from "./useAnalysisSessionData";

export function AnalysisWorkspace() {
  const {
    carTrackGroups,
    selectedCarTrackKey,
    setSelectedCarTrackKey,
    sessionKindFilter,
    setSessionKindFilter,
    carTrackOverview,
    isSetupPanelOpen,
    toggleSetupPanel,
    setupDiffReport,
    isDiffLoading,
    loadBenchmarkBestLap,
    pinBaseSetup,
    assignSetupToSelectedSession,
    compareSetupOnTrack,
    inspectSetupDiff,
    clearSetupDiff,
    sessions,
    selectedSession,
    selectedSessionId,
    setSelectedSessionId,
    traceLaps,
    selectedLapId,
    setSelectedLapId,
    refMode,
    setRefMode,
    selectedRefLapId,
    setSelectedRefLapId,
    references,
    selectedExternalId,
    setSelectedExternalId,
    setupFiles,
    selectedSetupHash,
    setSelectedSetupHash,
    setupLabel,
    setSetupLabel,
    comparison,
    selectedCorner,
    isolatedSegmentIndex,
    isolatedSegment,
    selectSegment,
    selectCornerFromMap,
    selectCornerFromPanel,
    zoomToCorner,
    toggleZoom,
    stageMode,
    setStageMode,
    cursorDistanceM,
    setCursorDistanceM,
    statusMsg,
    errorMsg,
    exportCurrentLap,
    importReferenceFile,
    deleteSelectedReference,
  } = useAnalysisSessionData();

  const handleChangeReference = useCallback(
    (mode: ComparisonRefKind, lapId?: number, externalId?: string) => {
      setRefMode(mode);
      if (mode === "lap" && lapId !== undefined) {
        setSelectedRefLapId(lapId);
      } else if (mode === "external" && externalId !== undefined) {
        setSelectedExternalId(externalId);
      }
    },
    [setRefMode, setSelectedRefLapId, setSelectedExternalId],
  );

  const handleCompareTheoretical = useCallback(() => {
    setRefMode("theoretical");
  }, [setRefMode]);

  const handleClearIsolatedSegment = useCallback(() => {
    selectSegment(null);
  }, [selectSegment]);

  const pinnedBaseSetupName = useMemo(() => {
    if (!carTrackOverview?.pinned_base_chassis_hash) return null;
    return (
      carTrackOverview.setup_leaderboard.find(
        (e) => e.chassis_hash === carTrackOverview.pinned_base_chassis_hash,
      )?.setup_name ?? null
    );
  }, [carTrackOverview]);

  return (
    <div className="flex flex-1 flex-col gap-3">
      <CarTrackBenchmarkBar
        groups={carTrackGroups}
        selectedGroupKey={selectedCarTrackKey}
        onSelectGroupKey={setSelectedCarTrackKey}
        sessionKindFilter={sessionKindFilter}
        onChangeSessionKindFilter={setSessionKindFilter}
        activeSummary={carTrackOverview?.summary ?? null}
        activeDetectedSetup={carTrackOverview?.active_detected_setup ?? null}
        pinnedBaseSetupName={pinnedBaseSetupName}
        setupLeaderboardCount={carTrackOverview?.setup_leaderboard.length ?? 0}
        isSetupPanelOpen={isSetupPanelOpen}
        onToggleSetupPanel={toggleSetupPanel}
        onLoadBestLap={loadBenchmarkBestLap}
        onCompareTheoretical={handleCompareTheoretical}
        canCompareTheoretical={selectedLapId !== null && refMode !== "theoretical"}
      />

      {isSetupPanelOpen ? (
        <SetupValueComparisonPanel
          selectedSession={selectedSession}
          setupFiles={setupFiles}
          leaderboard={carTrackOverview?.setup_leaderboard ?? []}
          pinnedBaseChassisHash={carTrackOverview?.pinned_base_chassis_hash ?? null}
          diffReport={setupDiffReport}
          isDiffLoading={isDiffLoading}
          onPinBaseSetup={(hash) => void pinBaseSetup(hash)}
          onAssignSessionSetup={(hash, name) =>
            void assignSetupToSelectedSession(hash, name)
          }
          onCompareSetupOnTrack={compareSetupOnTrack}
          onInspectSetupDiff={(left, right) => void inspectSetupDiff(left, right)}
          onClearDiff={clearSetupDiff}
        />
      ) : null}

      <AnalysisControlHeader
        sessions={sessions}
        selectedSessionId={selectedSessionId}
        onSelectSessionId={setSelectedSessionId}
        traceLaps={traceLaps}
        selectedLapId={selectedLapId}
        onSelectLapId={setSelectedLapId}
        refMode={refMode}
        selectedRefLapId={selectedRefLapId}
        selectedExternalId={selectedExternalId}
        references={references}
        onChangeReference={handleChangeReference}
        onDeleteReference={() => void deleteSelectedReference()}
        setupFiles={setupFiles}
        selectedSetupHash={selectedSetupHash}
        onSelectSetupHash={setSelectedSetupHash}
        setupLabel={setupLabel}
        onChangeSetupLabel={setSetupLabel}
        onExport={() => void exportCurrentLap()}
        onImportFile={(file) => void importReferenceFile(file)}
        comparison={comparison}
        stageMode={stageMode}
        onChangeStageMode={setStageMode}
      />

      {statusMsg ? (
        <div className="rounded-[4px] border border-[#10B981]/30 bg-[#10B981]/10 px-3 py-1.5 text-xs text-[#10B981]">
          {statusMsg}
        </div>
      ) : null}

      {errorMsg ? (
        <div className="rounded-[4px] border border-[#E10600]/40 bg-[#8B0000]/25 px-3 py-1.5 text-xs text-white">
          {errorMsg}
        </div>
      ) : null}

      {!comparison ? (
        <section className="fda-panel flex min-h-[340px] flex-1 flex-col items-center justify-center p-8 text-center">
          <h2 className="text-base font-semibold text-white">
            Sin trazadas grabadas para analizar todavía
          </h2>
          <p className="mt-2 max-w-md text-xs leading-relaxed text-[#A8A8A8]">
            Completa al menos 1 vuelta en Assetto Corsa (Práctica, Clasificación, Hotlap o
            Carrera) para guardar automáticamente la sesión por auto y circuito, validar el
            setup activo y desbloquear los récords históricos, Mejor Teórico y puntos de
            frenada 3D.
          </p>
        </section>
      ) : (
        <div className="grid items-start gap-3.5 lg:grid-cols-[minmax(0,1.42fr)_minmax(420px,1fr)]">
          {/* Left Main Stage: Primary 3D Viewer + Time Delta (Diff vs Ref) + Dual-Ghost 3D Viewer + Telemetry Channels */}
          <div className="flex min-w-0 flex-col gap-3.5">
            {stageMode !== "2d" ? (
              <Track3DViewer
                comparison={comparison}
                selectedCorner={selectedCorner}
                isolatedSegment={isolatedSegment}
                onClearIsolatedSegment={handleClearIsolatedSegment}
                cursorDistanceM={cursorDistanceM}
                onCursorDistanceChange={setCursorDistanceM}
              />
            ) : null}

            <TimeDeltaDiffChart
              bins={comparison.bins}
              selectedCorner={selectedCorner}
              isolatedSegment={isolatedSegment}
              zoomToCorner={zoomToCorner}
              cursorDistanceM={cursorDistanceM}
              onCursorDistanceChange={setCursorDistanceM}
            />

            {stageMode !== "2d" ? (
              <GhostCars3DViewer
                comparison={comparison}
                selectedCorner={selectedCorner}
                isolatedSegment={isolatedSegment}
                cursorDistanceM={cursorDistanceM}
                onCursorDistanceChange={setCursorDistanceM}
              />
            ) : null}

            {stageMode === "2d" ? (
              <TrackLineMap
                bins={comparison.bins}
                trackRibbon={comparison.track_ribbon}
                trackLengthM={comparison.track_length_m}
                corners={comparison.corners}
                segments={comparison.segments}
                selectedCorner={selectedCorner}
                onSelectCorner={selectCornerFromMap}
                isolatedSegmentIndex={isolatedSegmentIndex}
                onSelectSegment={selectSegment}
                zoomToCorner={zoomToCorner}
                onToggleZoom={toggleZoom}
                cursorDistanceM={cursorDistanceM}
                onCursorDistanceChange={setCursorDistanceM}
                expandedStage
              />
            ) : null}

            <SyncedTelemetryCharts
              bins={comparison.bins}
              selectedCorner={selectedCorner}
              isolatedSegment={isolatedSegment}
              zoomToCorner={zoomToCorner}
              cursorDistanceM={cursorDistanceM}
              onCursorDistanceChange={setCursorDistanceM}
            />
          </div>

          {/* Right Column: 2D Segment Navigator + Calibrated Racing-Line Differences + Live Pedals/Wheel + Corner Diagnostics */}
          <div className="flex min-w-0 flex-col gap-3.5">
            {stageMode === "both" ? (
              <TrackLineMap
                bins={comparison.bins}
                trackRibbon={comparison.track_ribbon}
                trackLengthM={comparison.track_length_m}
                corners={comparison.corners}
                segments={comparison.segments}
                selectedCorner={selectedCorner}
                onSelectCorner={selectCornerFromMap}
                isolatedSegmentIndex={isolatedSegmentIndex}
                onSelectSegment={selectSegment}
                zoomToCorner={zoomToCorner}
                onToggleZoom={toggleZoom}
                cursorDistanceM={cursorDistanceM}
                onCursorDistanceChange={setCursorDistanceM}
              />
            ) : null}

            <RacingLineDiffChart
              bins={comparison.bins}
              trackRibbon={comparison.track_ribbon}
              selectedCorner={selectedCorner}
              isolatedSegment={isolatedSegment}
              cursorDistanceM={cursorDistanceM}
              onCursorDistanceChange={setCursorDistanceM}
            />

            <LivePedalInputWidget
              bins={comparison.bins}
              cursorDistanceM={cursorDistanceM}
            />

            <TimeLossCornersPanel
              corners={comparison.corners}
              segments={comparison.segments}
              selectedCornerIndex={selectedCorner?.corner_index ?? null}
              isolatedSegmentIndex={isolatedSegmentIndex}
              onSelectCorner={selectCornerFromPanel}
              onSelectSegment={selectSegment}
              understeerPct={comparison.understeer_pct}
              oversteerPct={comparison.oversteer_pct}
              neutralPct={comparison.neutral_pct}
            />
          </div>
        </div>
      )}
    </div>
  );
}
