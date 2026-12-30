import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { engineerApi } from "../../services/api";
import type {
  AcSetupFileInfo,
  CarTrackGroupSummary,
  CarTrackOverview,
  ComparisonRefKind,
  CornerLossInsight,
  LapComparisonResult,
  ReferenceLapRecord,
  SessionKindFilter,
  SessionRecord,
  SetupDiffReport,
  StoredLapRecord,
  TrackSegmentAnalysis,
} from "../../types/engineer";
import { formatLapTime } from "../../utils/formatters";
import { makeCarTrackKey } from "./CarTrackBenchmarkBar";

export type VisualStageMode = "both" | "3d" | "2d";

export function useAnalysisSessionData() {
  const [carTrackGroups, setCarTrackGroups] = useState<CarTrackGroupSummary[]>([]);
  const [selectedCarTrackKey, setSelectedCarTrackKey] = useState<string>("");
  const [sessionKindFilter, setSessionKindFilter] = useState<SessionKindFilter>("ALL");
  const [carTrackOverview, setCarTrackOverview] = useState<CarTrackOverview | null>(null);
  const [isSetupPanelOpen, setIsSetupPanelOpen] = useState<boolean>(false);
  const [setupDiffReport, setSetupDiffReport] = useState<SetupDiffReport | null>(null);
  const [isDiffLoading, setIsDiffLoading] = useState<boolean>(false);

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

  const skipNextSessionAutoLapRef = useRef(false);

  const loadSessionsAndRefs = useCallback(async () => {
    try {
      const [groupsRes, sessListRes, refListRes] = await Promise.all([
        engineerApi.listCarTrackGroups().catch(() => [] as CarTrackGroupSummary[]),
        engineerApi.listSessions(50),
        engineerApi.listReferenceLaps(),
      ]);
      const groups = Array.isArray(groupsRes) ? groupsRes : [];
      const sessList = Array.isArray(sessListRes) ? sessListRes : [];
      const refList = Array.isArray(refListRes) ? refListRes : [];

      setCarTrackGroups(groups);
      setReferences(refList);

      if (groups.length > 0) {
        setSelectedCarTrackKey((prev) => {
          const exists = groups.some(
            (g) => makeCarTrackKey(g.car_model, g.track_name, g.track_config) === prev,
          );
          return exists
            ? prev
            : makeCarTrackKey(groups[0].car_model, groups[0].track_name, groups[0].track_config);
        });
      } else {
        setSessions(sessList);
        if (sessList.length > 0) {
          setSelectedSessionId((prev) => (prev === null ? sessList[0].id : prev));
        }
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

  const activeCarTrackGroup = useMemo(
    () =>
      carTrackGroups.find(
        (g) =>
          makeCarTrackKey(g.car_model, g.track_name, g.track_config) === selectedCarTrackKey,
      ) ?? null,
    [carTrackGroups, selectedCarTrackKey],
  );

  const refreshActiveOverview = useCallback(
    async (group: CarTrackGroupSummary, filter: SessionKindFilter) => {
      try {
        const overview = await engineerApi.getCarTrackOverview({
          carModel: group.car_model,
          trackName: group.track_name,
          trackConfig: group.track_config,
          sessionKindFilter: filter,
        });
        if (!overview) return;
        setCarTrackOverview(overview);
        setSessions(overview.sessions);
        setSelectedSessionId((prev) => {
          if (prev !== null && overview.sessions.some((s) => s.id === prev)) {
            return prev;
          }
          return overview.sessions[0]?.id ?? null;
        });
      } catch (err) {
        setErrorMsg(
          err instanceof Error
            ? err.message
            : "No se pudo cargar el historial del auto y circuito.",
        );
      }
    },
    [],
  );

  useEffect(() => {
    if (!activeCarTrackGroup) {
      setCarTrackOverview(null);
      return;
    }
    setSetupDiffReport(null);
    void refreshActiveOverview(activeCarTrackGroup, sessionKindFilter);
  }, [activeCarTrackGroup, sessionKindFilter, refreshActiveOverview]);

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
        const safeLaps = Array.isArray(laps) ? laps : [];
        setSessionLaps(safeLaps);
        if (skipNextSessionAutoLapRef.current) {
          skipNextSessionAutoLapRef.current = false;
          return;
        }
        const withTrace = safeLaps.filter((l) => l.has_trace);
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
  const selectedCarModel =
    selectedSession?.car_model ?? activeCarTrackGroup?.car_model ?? null;
  const selectedTrackName =
    selectedSession?.track_name ?? activeCarTrackGroup?.track_name ?? null;

  useEffect(() => {
    if (!selectedCarModel || !selectedTrackName) {
      setSetupFiles([]);
      return;
    }
    let cancelled = false;
    engineerApi
      .listAcSetups(selectedCarModel, selectedTrackName)
      .then((files) => {
        if (!cancelled) setSetupFiles(Array.isArray(files) ? files : []);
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
      setSelectedCorner(res?.corners[0] ?? null);
      setIsolatedSegmentIndex((prev) =>
        prev !== null && res?.segments?.some((s) => s.segment_index === prev)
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

  const toggleSetupPanel = useCallback(() => {
    setIsSetupPanelOpen((open) => !open);
  }, []);

  const loadBenchmarkBestLap = useCallback((bestLapId: number) => {
    setSelectedLapId(bestLapId);
    setRefMode("theoretical");
    setStatusMsg("Mejor registro histórico cargado frente al Mejor Teórico.");
  }, []);

  const pinBaseSetup = useCallback(
    async (chassisHash: string | null) => {
      if (!activeCarTrackGroup) return;
      setErrorMsg(null);
      try {
        await engineerApi.pinCarTrackBaseSetup({
          carModel: activeCarTrackGroup.car_model,
          trackName: activeCarTrackGroup.track_name,
          trackConfig: activeCarTrackGroup.track_config,
          chassisHash,
        });
        await refreshActiveOverview(activeCarTrackGroup, sessionKindFilter);
        setStatusMsg(
          chassisHash
            ? "Setup Base FDA fijado para calcular ganancias por setup."
            : "Setup Base FDA restablecido al más rápido automático.",
        );
      } catch (err) {
        setErrorMsg(
          err instanceof Error ? err.message : "No se pudo fijar el Setup Base.",
        );
      }
    },
    [activeCarTrackGroup, refreshActiveOverview, sessionKindFilter],
  );

  const assignSetupToSelectedSession = useCallback(
    async (setupHash: string | null, customName: string | null) => {
      if (!selectedSession) return;
      setErrorMsg(null);
      try {
        await engineerApi.assignSessionSetup({
          sessionId: selectedSession.id,
          carModel: selectedSession.car_model,
          trackName: selectedSession.track_name,
          setupHash,
          customName,
        });
        await loadSessionsAndRefs();
        if (activeCarTrackGroup) {
          await refreshActiveOverview(activeCarTrackGroup, sessionKindFilter);
        }
        setStatusMsg(`Setup asignado a la sesión #${selectedSession.id}.`);
      } catch (err) {
        setErrorMsg(
          err instanceof Error ? err.message : "No se pudo asignar el setup a la sesión.",
        );
      }
    },
    [
      selectedSession,
      loadSessionsAndRefs,
      activeCarTrackGroup,
      refreshActiveOverview,
      sessionKindFilter,
    ],
  );

  const compareSetupOnTrack = useCallback(
    (targetLapId: number, referenceLapId: number) => {
      setSelectedLapId(targetLapId);
      setSelectedRefLapId(referenceLapId);
      setRefMode("lap");
      setStatusMsg("Comparando en 3D y telemetría la mejor vuelta de ambos setups.");
    },
    [],
  );

  const inspectSetupDiff = useCallback(
    async (leftChassisHash: string, rightChassisHash: string) => {
      if (!selectedCarModel || !selectedTrackName) return;
      setIsDiffLoading(true);
      setErrorMsg(null);
      try {
        const diff = await engineerApi.compareSetupsDiff({
          carModel: selectedCarModel,
          trackName: selectedTrackName,
          leftChassisHash,
          rightChassisHash,
        });
        setSetupDiffReport(diff);
      } catch (err) {
        setErrorMsg(
          err instanceof Error
            ? err.message
            : "No se pudieron comparar los parámetros de ambos setups.",
        );
      } finally {
        setIsDiffLoading(false);
      }
    },
    [selectedCarModel, selectedTrackName],
  );

  const clearSetupDiff = useCallback(() => {
    setSetupDiffReport(null);
  }, []);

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
        (f) => (f.chassis_hash ?? f.sha256_hash) === selectedSetupHash,
      );
      const label =
        setupLabel.trim() ||
        chosenSetup?.name ||
        selectedSession?.setup_name ||
        "Setup sin etiqueta";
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
  }, [selectedLapId, setupFiles, selectedSetupHash, setupLabel, selectedSession]);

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
  };
}
