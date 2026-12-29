import { useCallback, useEffect, useMemo, useState } from "react";
import { engineerApi } from "../../services/api";
import type {
  AcSetupFileInfo,
  ComparisonRefKind,
  CornerLossInsight,
  LapComparisonResult,
  ReferenceLapRecord,
  SessionRecord,
  StoredLapRecord,
  TrackSegmentAnalysis,
} from "../../types/engineer";
import { formatLapTime } from "../../utils/formatters";

export type VisualStageMode = "both" | "3d" | "2d";

export function useAnalysisSessionData() {
  const [sessions, setSessions] = useState<SessionRecord[]>([]);
  const [selectedSessionId, setSelectedSessionId] = useState<number | null>(null);
  const [sessionLaps, setSessionLaps] = useState<StoredLapRecord[]>([]);
  const [selectedLapId, setSelectedLapId] = useState<number | null>(null);
  const [refMode, setRefMode] = useState<ComparisonRefKind>("best");
  const [selectedRefLapId, setSelectedRefLapId] = useState<number | null>(null);
  const [references, setReferences] = useState<ReferenceLapRecord[]>([]);
  const [selectedExternalId, setSelectedExternalId] = useState<string>("");
  const [setupFiles, setSetupFiles] = useState<AcSetupFileInfo[]>([]);
  const [selectedSetupHash, setSelectedSetupHash] = useState<string>("");
  const [setupLabel, setSetupLabel] = useState<string>("");
  const [comparison, setComparison] = useState<LapComparisonResult | null>(null);
  const [selectedCorner, setSelectedCorner] = useState<CornerLossInsight | null>(null);
  const [isolatedSegmentIndex, setIsolatedSegmentIndex] = useState<number | null>(null);
  const [zoomToCorner, setZoomToCorner] = useState(false);
  const [stageMode, setStageMode] = useState<VisualStageMode>("both");
  const [cursorDistanceM, setCursorDistanceM] = useState<number | null>(null);
  const [statusMsg, setStatusMsg] = useState<string | null>(null);
  const [errorMsg, setErrorMsg] = useState<string | null>(null);

  const loadSessionsAndRefs = useCallback(async () => {
    try {
      const [sessList, refList] = await Promise.all([
        engineerApi.listSessions(50),
        engineerApi.listReferenceLaps(),
      ]);
      setSessions(sessList);
      setReferences(refList);
      if (sessList.length > 0) {
        setSelectedSessionId((prev) => (prev === null ? sessList[0].id : prev));
      }
      if (refList.length > 0) {
        setSelectedExternalId((prev) => (prev ? prev : refList[0].id));
      }
    } catch (err) {
      setErrorMsg(
        err instanceof Error ? err.message : "No se pudieron cargar las sesiones.",
      );
    }
  }, []);

  useEffect(() => {
    void loadSessionsAndRefs();
  }, [loadSessionsAndRefs]);

  useEffect(() => {
    if (selectedSessionId === null) {
      setSessionLaps([]);
      setSelectedLapId(null);
      setSelectedRefLapId(null);
      return;
    }
    let cancelled = false;
    engineerApi
      .listSessionLaps(selectedSessionId)
      .then((laps) => {
        if (cancelled) return;
        setSessionLaps(laps);
        const withTrace = laps.filter((l) => l.has_trace);
        if (withTrace.length > 0) {
          setSelectedLapId(withTrace[withTrace.length - 1].id);
          setSelectedRefLapId(withTrace[0].id);
        } else {
          setSelectedLapId(null);
          setSelectedRefLapId(null);
        }
      })
      .catch(() => {
        if (!cancelled) setSessionLaps([]);
      });
    return () => {
      cancelled = true;
    };
  }, [selectedSessionId]);

  const selectedSession = useMemo(
    () => sessions.find((s) => s.id === selectedSessionId) ?? null,
    [sessions, selectedSessionId],
  );
  const selectedCarModel = selectedSession?.car_model ?? null;
  const selectedTrackName = selectedSession?.track_name ?? null;

  useEffect(() => {
    if (!selectedCarModel || !selectedTrackName) {
      setSetupFiles([]);
      return;
    }
    let cancelled = false;
    engineerApi
      .listAcSetups(selectedCarModel, selectedTrackName)
      .then((files) => {
        if (!cancelled) setSetupFiles(files);
      })
      .catch(() => {
        if (!cancelled) setSetupFiles([]);
      });
    return () => {
      cancelled = true;
    };
  }, [selectedCarModel, selectedTrackName]);

  const runComparison = useCallback(async () => {
    if (selectedLapId === null) {
      setComparison(null);
      return;
    }
    setErrorMsg(null);
    try {
      const res = await engineerApi.compareLaps({
        targetLapId: selectedLapId,
        refKind: refMode,
        refLapId: refMode === "lap" ? selectedRefLapId : null,
        refExternalId: refMode === "external" ? selectedExternalId : null,
        targetSetupHash: selectedSetupHash || null,
      });
      setComparison(res);
      setSelectedCorner(res.corners[0] ?? null);
      setIsolatedSegmentIndex((prev) =>
        prev !== null && res.segments?.some((s) => s.segment_index === prev)
          ? prev
          : null,
      );
      if (refMode === "external" && selectedExternalId) {
        void engineerApi.setActiveReferenceLap(selectedExternalId);
      } else {
        void engineerApi.setActiveReferenceLap(null);
      }
    } catch (err) {
      setComparison(null);
      setErrorMsg(
        err instanceof Error ? err.message : "No se pudieron comparar las vueltas.",
      );
    }
  }, [
    selectedLapId,
    refMode,
    selectedRefLapId,
    selectedExternalId,
    selectedSetupHash,
  ]);

  useEffect(() => {
    void runComparison();
  }, [runComparison]);

  const isolatedSegment: TrackSegmentAnalysis | null = useMemo(() => {
    if (isolatedSegmentIndex === null || !comparison?.segments) return null;
    return (
      comparison.segments.find((s) => s.segment_index === isolatedSegmentIndex) ??
      null
    );
  }, [isolatedSegmentIndex, comparison]);

  const selectSegment = useCallback(
    (segmentIndex: number | null) => {
      setIsolatedSegmentIndex(segmentIndex);
      if (segmentIndex === null) {
        setZoomToCorner(false);
        return;
      }
      const seg = comparison?.segments?.find(
        (s) => s.segment_index === segmentIndex,
      );
      if (seg) {
        setCursorDistanceM(seg.start_m);
        if (seg.corner_index != null) {
          const matchCorner = comparison?.corners.find(
            (c) => c.corner_index === seg.corner_index,
          );
          if (matchCorner) setSelectedCorner(matchCorner);
        }
      }
    },
    [comparison],
  );

  const selectCornerFromMap = useCallback((corner: CornerLossInsight) => {
    setSelectedCorner(corner);
    setCursorDistanceM(Math.max(0, corner.apex_m - 140));
  }, []);

  const selectCornerFromPanel = useCallback(
    (corner: CornerLossInsight) => {
      setSelectedCorner(corner);
      setCursorDistanceM(Math.max(0, corner.apex_m - 140));
      setZoomToCorner(true);
      const owning = comparison?.segments?.find(
        (s) => s.corner_index === corner.corner_index,
      );
      if (owning) {
        setIsolatedSegmentIndex(owning.segment_index);
      }
    },
    [comparison],
  );

  const toggleZoom = useCallback(() => {
    setZoomToCorner((z) => !z);
  }, []);

  const exportCurrentLap = useCallback(async () => {
    if (selectedLapId === null) return;
    setErrorMsg(null);
    setStatusMsg(null);
    try {
      const chosenSetup = setupFiles.find(
        (f) => f.sha256_hash === selectedSetupHash,
      );
      const label = setupLabel.trim() || chosenSetup?.name || "Setup sin etiqueta";
      const json = await engineerApi.exportLapFdalap(
        selectedLapId,
        label,
        selectedSetupHash || null,
      );
      const blob = new Blob([json], { type: "application/json" });
      const url = URL.createObjectURL(blob);
      const a = document.createElement("a");
      a.href = url;
      a.download = `fda-lap-${selectedLapId}.fdalap`;
      a.click();
      URL.revokeObjectURL(url);
      setStatusMsg(`Vuelta exportada como .fdalap (${label}).`);
    } catch (err) {
      setErrorMsg(err instanceof Error ? err.message : "Error exportando .fdalap.");
    }
  }, [selectedLapId, setupFiles, selectedSetupHash, setupLabel]);

  const importReferenceFile = useCallback(async (file: File) => {
    setErrorMsg(null);
    setStatusMsg(null);
    try {
      const text = await file.text();
      const imported = await engineerApi.importReferenceFdalap(text);
      const updated = await engineerApi.listReferenceLaps();
      setReferences(updated);
      setSelectedExternalId(imported.id);
      setRefMode("external");
      await engineerApi.setActiveReferenceLap(imported.id);
      setStatusMsg(
        `Referencia importada: ${imported.driver_name} (${formatLapTime(imported.lap_time_ms)}).`,
      );
    } catch (err) {
      setErrorMsg(err instanceof Error ? err.message : "Archivo .fdalap inválido.");
    }
  }, []);

  const deleteSelectedReference = useCallback(async () => {
    if (!selectedExternalId) return;
    try {
      await engineerApi.deleteReferenceLap(selectedExternalId);
      const updated = await engineerApi.listReferenceLaps();
      setReferences(updated);
      setSelectedExternalId(updated[0]?.id ?? "");
      if (updated.length === 0) setRefMode("best");
      setStatusMsg("Referencia eliminada.");
    } catch (err) {
      setErrorMsg(
        err instanceof Error ? err.message : "Error eliminando referencia.",
      );
    }
  }, [selectedExternalId]);

  const traceLaps = useMemo(
    () => sessionLaps.filter((l) => l.has_trace),
    [sessionLaps],
  );

  return {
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
  };
}
