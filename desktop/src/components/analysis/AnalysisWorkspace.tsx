import { useCallback } from "react";
import type { ComparisonRefKind } from "../../types/engineer";
import { AnalysisControlHeader } from "./AnalysisControlHeader";
import { LivePedalInputWidget } from "./LivePedalInputWidget";
import { SyncedTelemetryCharts } from "./SyncedTelemetryCharts";
import { TimeLossCornersPanel } from "./TimeLossCornersPanel";
import { Track3DViewer } from "./Track3DViewer";
import { TrackLineMap } from "./TrackLineMap";
import { useAnalysisSessionData } from "./useAnalysisSessionData";

export function AnalysisWorkspace() {
  const {
    sessions,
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

  const handleClearIsolatedSegment = useCallback(() => {
    selectSegment(null);
  }, [selectSegment]);

  return (
    <div className="flex flex-1 flex-col gap-3">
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
            Completa al menos 1 vuelta en Assetto Corsa (o activa{" "}
            <strong className="text-white">Modo Replay</strong> en la barra superior
            durante ~15 segundos) para grabar automáticamente la trazada cada 5 metros y
            desbloquear el análisis de segmentos, Mejor Teórico y puntos de frenada 3D.
          </p>
        </section>
      ) : (
        <div className="grid items-start gap-3.5 lg:grid-cols-[minmax(0,1.42fr)_minmax(420px,1fr)]">
          {/* Left Main Stage: Spacious 3D Viewer + Telemetry Trace Charts */}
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

          {/* Right Column: TrackTitan 2D Segment Navigator + Live Pedals/Wheel + Corner/Segment Diagnostics */}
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
