import { Activity, RefreshCw, Save, SlidersHorizontal, X } from "lucide-react";
import { useCallback, useEffect, useRef, useState } from "react";
import { engineerApi } from "../services/api";
import {
  useCarModel,
  useEngineerStore,
  useVoice,
} from "../state/useEngineerStore";
import type {
  AppSettings,
  AudioInputDeviceInfo,
  DialogueCatalogStatus,
  LlmInstallProgress,
  LocalLlmStatus,
  MicTestResult,
  SystemDiagnosticsSnapshot,
} from "../types/engineer";
import { acceleratorFromKeyboardEvent } from "../utils/hotkeys";
import { CarProfileSettingsSection } from "./settings/CarProfileSettingsSection";
import { DiagnosticsPanelSection } from "./settings/DiagnosticsPanelSection";
import { LocalAiDialoguesSection } from "./settings/LocalAiDialoguesSection";
import { SimulatorSettingsSection } from "./settings/SimulatorSettingsSection";
import { VoiceMicSettingsSection } from "./settings/VoiceMicSettingsSection";

type DrawerTab = "config" | "diagnostics";

interface CarProfileFeedback {
  type: "success" | "error";
  message: string;
}

export function SettingsDrawer() {
  const isOpen = useEngineerStore((s) => s.isSettingsOpen);
  const setOpen = useEngineerStore((s) => s.setSettingsOpen);
  const settings = useEngineerStore((s) => s.settings);
  const setSettings = useEngineerStore((s) => s.setSettings);
  const telemetryCarModel = useCarModel();
  const setLastError = useEngineerStore((s) => s.setLastError);
  const voice = useVoice();

  const [activeTab, setActiveTab] = useState<DrawerTab>("config");
  const [draft, setDraft] = useState<AppSettings | null>(settings);
  const [carModel, setCarModel] = useState("");
  const [carCompounds, setCarCompounds] = useState("Soft, Medium, Hard");
  const [carFuelBaseline, setCarFuelBaseline] = useState("");
  const [detectMessage, setDetectMessage] = useState<string | null>(null);
  const [carProfileFeedback, setCarProfileFeedback] = useState<CarProfileFeedback | null>(null);
  const [isDetecting, setIsDetecting] = useState(false);
  const [isSaving, setIsSaving] = useState(false);
  const [isRetryingConfig, setIsRetryingConfig] = useState(false);
  const [isCapturingKey, setIsCapturingKey] = useState(false);
  const [isCapturingController, setIsCapturingController] = useState(false);
  const [controllerCaptureMsg, setControllerCaptureMsg] = useState<string | null>(null);

  // Microphone enumeration, live test & diagnostics states
  const [microphones, setMicrophones] = useState<AudioInputDeviceInfo[]>([]);
  const [isLoadingMics, setIsLoadingMics] = useState(false);
  const [isTestingMic, setIsTestingMic] = useState(false);
  const [micTestResult, setMicTestResult] = useState<MicTestResult | null>(null);
  const [micTestError, setMicTestError] = useState<string | null>(null);
  const [diagnostics, setDiagnostics] = useState<SystemDiagnosticsSnapshot | null>(null);
  const [isLoadingDiagnostics, setIsLoadingDiagnostics] = useState(false);
  const [llmStatus, setLlmStatus] = useState<LocalLlmStatus | null>(null);
  const [llmInstallProgress, setLlmInstallProgress] = useState<LlmInstallProgress | null>(null);
  const [dialogueStatus, setDialogueStatus] = useState<DialogueCatalogStatus | null>(null);
  const [isTogglingLlm, setIsTogglingLlm] = useState(false);
  const [isReloadingDialogues, setIsReloadingDialogues] = useState(false);

  const wasOpenRef = useRef(false);
  const isCapturingControllerRef = useRef(false);
  const captureSessionRef = useRef(0);

  const cancelControllerCaptureIfActive = useCallback(() => {
    if (isCapturingControllerRef.current) {
      captureSessionRef.current += 1;
      isCapturingControllerRef.current = false;
      setIsCapturingController(false);
      void engineerApi.cancelControllerCapture();
    }
  }, []);

  const closeDrawer = useCallback(() => {
    cancelControllerCaptureIfActive();
    setIsCapturingKey(false);
    setOpen(false);
  }, [cancelControllerCaptureIfActive, setOpen]);

  const loadMicrophones = useCallback(async () => {
    setIsLoadingMics(true);
    try {
      const list = await engineerApi.listAudioInputDevices();
      if (Array.isArray(list)) {
        setMicrophones(list);
      }
    } catch {
      // Non-fatal in headless/test environments
    } finally {
      setIsLoadingMics(false);
    }
  }, []);

  const loadAiAndDialogueStatus = useCallback(async () => {
    try {
      const [llm, dlg, prog] = await Promise.all([
        engineerApi.getLocalLlmStatus().catch(() => null),
        engineerApi.getDialogueCatalogStatus().catch(() => null),
        engineerApi.getLocalLlmInstallProgress().catch(() => null),
      ]);
      if (llm) setLlmStatus(llm);
      if (dlg) setDialogueStatus(dlg);
      if (prog) setLlmInstallProgress(prog);
    } catch {
      // Non-fatal in headless test mocks
    }
  }, []);

  const isLlmInstalling = Boolean(
    llmInstallProgress &&
      ["RESOLVING", "DOWNLOADING_SERVER", "EXTRACTING_SERVER", "DOWNLOADING_MODEL"].includes(
        llmInstallProgress.state,
      ),
  );

  useEffect(() => {
    if (!isOpen || !isLlmInstalling) return;
    const id = window.setInterval(() => {
      void engineerApi
        .getLocalLlmInstallProgress()
        .then(async (prog) => {
          setLlmInstallProgress(prog);
          if (prog.state === "COMPLETED") {
            const fresh = await engineerApi.getLocalLlmStatus().catch(() => null);
            if (fresh) {
              setLlmStatus(fresh);
              setDraft((prev) => (prev ? { ...prev, llm_enabled: fresh.enabled } : prev));
              if (settings) {
                setSettings({ ...settings, llm_enabled: fresh.enabled });
              }
            }
          }
        })
        .catch(() => {});
    }, 350);
    return () => window.clearInterval(id);
  }, [isOpen, isLlmInstalling, setSettings, settings]);

  const loadDiagnostics = useCallback(async () => {
    setIsLoadingDiagnostics(true);
    try {
      const snap = await engineerApi.getDiagnostics();
      if (snap) {
        setDiagnostics(snap);
      }
    } catch {
      // Non-fatal in headless/test environments
    } finally {
      setIsLoadingDiagnostics(false);
    }
  }, []);

  // Pause global PTT triggers while capturing keyboard key, wheel button, or running 3s mic test.
  const isCapturingAny = isOpen && (isCapturingKey || isCapturingController || isTestingMic);
  useEffect(() => {
    if (!isCapturingAny || isTestingMic) return;
    void engineerApi.setPttCapturePaused(true);
    return () => {
      void engineerApi.setPttCapturePaused(false);
    };
  }, [isCapturingAny, isTestingMic]);

  useEffect(() => {
    return () => {
      if (isCapturingControllerRef.current) {
        isCapturingControllerRef.current = false;
        void engineerApi.cancelControllerCapture();
        void engineerApi.setPttCapturePaused(false);
      }
    };
  }, []);

  // Capture next keyboard press for Push-to-Talk.
  useEffect(() => {
    if (!isCapturingKey) return;
    const handleCapture = (event: KeyboardEvent) => {
      event.preventDefault();
      event.stopPropagation();
      if (event.key === "Escape") {
        setIsCapturingKey(false);
        return;
      }
      const accelerator = acceleratorFromKeyboardEvent(event);
      if (!accelerator) return;
      setDraft((prev) => (prev ? { ...prev, ptt_hotkey: accelerator } : prev));
      setIsCapturingKey(false);
    };
    window.addEventListener("keydown", handleCapture, true);
    return () => window.removeEventListener("keydown", handleCapture, true);
  }, [isCapturingKey]);

  // Hydrate draft & enumerate microphones on closed -> open transition.
  useEffect(() => {
    if (!isOpen) {
      wasOpenRef.current = false;
      cancelControllerCaptureIfActive();
      setIsCapturingKey(false);
      return;
    }

    const justOpened = !wasOpenRef.current;
    wasOpenRef.current = true;

    if (justOpened) {
      setActiveTab("config");
      setDraft(settings);
      setIsCapturingKey(false);
      setIsCapturingController(false);
      isCapturingControllerRef.current = false;
      setControllerCaptureMsg(null);
      setDetectMessage(null);
      setCarProfileFeedback(null);
      setMicTestResult(null);
      setMicTestError(null);
      if (!carModel.trim() && telemetryCarModel) {
        setCarModel(telemetryCarModel);
      }
      void loadMicrophones();
      void loadAiAndDialogueStatus();
    } else if (draft === null && settings !== null) {
      setDraft(settings);
    }
  }, [isOpen, settings, draft, carModel, telemetryCarModel, cancelControllerCaptureIfActive, loadMicrophones, loadAiAndDialogueStatus]);

  useEffect(() => {
    if (isOpen && activeTab === "diagnostics") {
      void loadDiagnostics();
    }
  }, [isOpen, activeTab, loadDiagnostics]);

  useEffect(() => {
    if (!isOpen || isCapturingKey) return;
    const handleKeyDown = (event: KeyboardEvent) => {
      if (event.key === "Escape") {
        if (isCapturingControllerRef.current) {
          cancelControllerCaptureIfActive();
          return;
        }
        closeDrawer();
      }
    };
    window.addEventListener("keydown", handleKeyDown);
    return () => window.removeEventListener("keydown", handleKeyDown);
  }, [isOpen, isCapturingKey, cancelControllerCaptureIfActive, closeDrawer]);

  if (!isOpen) return null;

  const handleToggleControllerCapture = async () => {
    if (isCapturingController) {
      cancelControllerCaptureIfActive();
      return;
    }
    setIsCapturingKey(false);
    setControllerCaptureMsg(null);
    const token = captureSessionRef.current + 1;
    captureSessionRef.current = token;
    isCapturingControllerRef.current = true;
    setIsCapturingController(true);
    try {
      const binding = await engineerApi.captureControllerButton(8000);
      if (captureSessionRef.current !== token) return;
      if (binding) {
        setDraft((prev) => (prev ? { ...prev, ptt_controller_button: binding } : prev));
        setControllerCaptureMsg(null);
      } else {
        setControllerCaptureMsg("No se detectó ningún botón de volante o mando.");
      }
    } catch (err) {
      if (captureSessionRef.current !== token) return;
      setControllerCaptureMsg(
        err instanceof Error ? err.message : "Error capturando botón de volante/mando.",
      );
    } finally {
      if (captureSessionRef.current === token) {
        isCapturingControllerRef.current = false;
        setIsCapturingController(false);
      }
    }
  };

  const handleRunMicTest = async () => {
    if (!draft || isTestingMic) return;
    cancelControllerCaptureIfActive();
    setIsCapturingKey(false);
    setIsTestingMic(true);
    setMicTestError(null);
    setMicTestResult(null);
    try {
      // Apply current draft microphone/gain/model immediately before testing
      const synced = await engineerApi.updateConfig({
        ...draft,
        simulator_source: "assetto_corsa",
      });
      if (synced) {
        setSettings(synced);
      }
      const result = await engineerApi.testMicrophone(3000);
      setMicTestResult(result);
    } catch (err) {
      setMicTestError(
        err instanceof Error ? err.message : "No se pudo completar la prueba de micrófono.",
      );
    } finally {
      setIsTestingMic(false);
    }
  };

  const handleRetryLoadConfig = async () => {
    setIsRetryingConfig(true);
    setLastError(null);
    try {
      const cfg = await engineerApi.getConfig();
      setSettings(cfg);
      setDraft(cfg);
    } catch (err) {
      setLastError(err instanceof Error ? err.message : "No se pudo cargar la configuración.");
    } finally {
      setIsRetryingConfig(false);
    }
  };

  const handleDetectAc = async () => {
    if (!draft || isDetecting) return;
    setIsDetecting(true);
    setDetectMessage(null);
    try {
      const detected = await engineerApi.detectAcInstallDir();
      if (detected) {
        setDraft({ ...draft, ac_install_dir: detected });
        setDetectMessage(`Encontrado en: ${detected}`);
      } else {
        setDetectMessage(
          "No se encontró Assetto Corsa en discos C:-Z:. Puedes escribir la ruta manualmente.",
        );
      }
    } catch (err) {
      setDetectMessage(err instanceof Error ? err.message : "Error buscando en discos.");
    } finally {
      setIsDetecting(false);
    }
  };

  const handleSaveSettings = async () => {
    if (!draft || isSaving) return;
    setIsSaving(true);
    setLastError(null);
    try {
      const saved = await engineerApi.updateConfig({
        ...draft,
        simulator_source: "assetto_corsa",
      });
      setSettings(saved);
      setOpen(false);
    } catch (err) {
      setLastError(err instanceof Error ? err.message : "Error guardando configuración.");
    } finally {
      setIsSaving(false);
    }
  };

  const handleSaveCarProfile = async () => {
    const trimmedModel = carModel.trim();
    if (!trimmedModel) {
      setCarProfileFeedback({ type: "error", message: "Indica el ID del coche." });
      return;
    }

    const list = carCompounds
      .split(",")
      .map((c) => c.trim())
      .filter(Boolean);
    if (list.length === 0) {
      setCarProfileFeedback({
        type: "error",
        message: "Indica al menos un compuesto válido separado por comas.",
      });
      return;
    }

    const trimmedFuel = carFuelBaseline.trim();
    const parsedBaseline = trimmedFuel !== "" ? Number(trimmedFuel.replace(",", ".")) : null;
    if (parsedBaseline !== null && (Number.isNaN(parsedBaseline) || parsedBaseline < 0)) {
      setCarProfileFeedback({
        type: "error",
        message: "El consumo base debe ser un número mayor o igual a 0.",
      });
      return;
    }

    setIsSaving(true);
    setLastError(null);
    setCarProfileFeedback(null);
    try {
      await engineerApi.upsertCarProfile({
        car_model: trimmedModel,
        display_name: trimmedModel,
        available_compounds: list,
        baseline_fuel_per_lap_liters: parsedBaseline,
        notes: "Perfil manual FDA",
      });
      setCarProfileFeedback({
        type: "success",
        message: `Perfil de ${trimmedModel} guardado correctamente.`,
      });
    } catch (err) {
      const msg = err instanceof Error ? err.message : "Error guardando perfil de coche.";
      setLastError(msg);
      setCarProfileFeedback({ type: "error", message: msg });
    } finally {
      setIsSaving(false);
    }
  };

  const handleClearDiagnostics = async () => {
    await engineerApi.clearDiagnostics();
    await loadDiagnostics();
  };

  const handleToggleLlmImmediate = async (enabled: boolean) => {
    if (isTogglingLlm) return;
    setIsTogglingLlm(true);
    setDraft((prev) => (prev ? { ...prev, llm_enabled: enabled } : prev));
    try {
      const status = await engineerApi.setLocalLlmEnabled(enabled);
      if (status) {
        setLlmStatus(status);
      }
      if (settings) {
        setSettings({ ...settings, llm_enabled: enabled });
      }
    } catch (err) {
      setLastError(
        err instanceof Error ? err.message : "No se pudo cambiar el Modo IA Local.",
      );
    } finally {
      setIsTogglingLlm(false);
    }
  };

  const handleReloadDialogues = async () => {
    if (isReloadingDialogues) return;
    setIsReloadingDialogues(true);
    try {
      const status = await engineerApi.reloadDialogueCatalog();
      if (status) {
        setDialogueStatus(status);
      }
    } catch (err) {
      setLastError(
        err instanceof Error ? err.message : "No se pudo recargar dialogues_es.json.",
      );
    } finally {
      setIsReloadingDialogues(false);
    }
  };

  const handleStartLlmInstall = async () => {
    try {
      const prog = await engineerApi.startLocalLlmInstall();
      setLlmInstallProgress(prog);
    } catch (err) {
      setLastError(
        err instanceof Error ? err.message : "No se pudo iniciar la instalación de IA Local.",
      );
    }
  };

  const handleCancelLlmInstall = async () => {
    try {
      await engineerApi.cancelLocalLlmInstall();
      const prog = await engineerApi.getLocalLlmInstallProgress().catch(() => null);
      if (prog) setLlmInstallProgress(prog);
    } catch {
      // Non-fatal
    }
  };

  return (
    <div
      data-testid="settings-drawer"
      className="fixed inset-0 z-50 flex justify-end bg-black/70"
      role="dialog"
      aria-modal="true"
      aria-labelledby="settings-drawer-title"
      onClick={(e) => {
        if (e.target === e.currentTarget) closeDrawer();
      }}
    >
      <div className="flex h-full w-full max-w-lg flex-col border-l border-t-2 border-l-[var(--border-strong)] border-t-[#e10600] bg-[#161616]">
        <div className="flex items-center justify-between border-b border-[var(--border-subtle)] px-5 py-3.5">
          <div className="flex items-center gap-3">
            <h2 id="settings-drawer-title" className="text-base font-semibold text-white">
              Configuración FDA
            </h2>
            <div className="flex rounded-[4px] border border-[var(--border-subtle)] bg-[#0b0b0b] p-0.5 text-xs">
              <button
                type="button"
                onClick={() => setActiveTab("config")}
                className={`inline-flex items-center gap-1.5 rounded-[3px] px-2.5 py-1 font-medium ${
                  activeTab === "config"
                    ? "bg-[#e10600] text-white"
                    : "text-[var(--text-secondary)] hover:text-white"
                }`}
              >
                <SlidersHorizontal className="h-3 w-3" strokeWidth={1.75} />
                Ajustes
              </button>
              <button
                type="button"
                onClick={() => setActiveTab("diagnostics")}
                className={`inline-flex items-center gap-1.5 rounded-[3px] px-2.5 py-1 font-medium ${
                  activeTab === "diagnostics"
                    ? "bg-[#e10600] text-white"
                    : "text-[var(--text-secondary)] hover:text-white"
                }`}
              >
                <Activity className="h-3 w-3" strokeWidth={1.75} />
                Diagnóstico
              </button>
            </div>
          </div>

          <button
            type="button"
            onClick={closeDrawer}
            aria-label="Cerrar configuración"
            className="btn-base btn-ghost p-1.5"
          >
            <X className="h-4 w-4" strokeWidth={1.75} />
          </button>
        </div>

        {draft === null ? (
          <div className="flex flex-1 flex-col items-center justify-center gap-3 px-6 text-center text-xs text-[var(--text-secondary)]">
            <p>No se pudo cargar la configuración del servicio local de FDA Race Engineer.</p>
            <button
              type="button"
              disabled={isRetryingConfig}
              aria-busy={isRetryingConfig}
              onClick={() => void handleRetryLoadConfig()}
              className="btn-base btn-secondary px-3 py-1.5"
            >
              <RefreshCw
                className={`h-3.5 w-3.5 ${isRetryingConfig ? "animate-spin" : ""}`}
                strokeWidth={1.75}
              />
              <span>Reintentar carga</span>
            </button>
          </div>
        ) : (
          <>
            <div className="flex-1 space-y-5 overflow-y-auto px-5 py-4 text-xs">
              {activeTab === "config" ? (
                <>
                  <SimulatorSettingsSection
                    draft={draft}
                    isDetecting={isDetecting}
                    detectMessage={detectMessage}
                    onChangeDraft={setDraft}
                    onDetectAc={() => void handleDetectAc()}
                  />

                  <VoiceMicSettingsSection
                    draft={draft}
                    voice={voice}
                    microphones={microphones}
                    isLoadingMics={isLoadingMics}
                    isTestingMic={isTestingMic}
                    micTestResult={micTestResult}
                    micTestError={micTestError}
                    isCapturingKey={isCapturingKey}
                    isCapturingController={isCapturingController}
                    controllerCaptureMsg={controllerCaptureMsg}
                    onChangeDraft={setDraft}
                    onRefreshMicrophones={() => void loadMicrophones()}
                    onRunMicTest={() => void handleRunMicTest()}
                    onToggleKeyCapture={() => {
                      if (!isCapturingKey) cancelControllerCaptureIfActive();
                      setIsCapturingKey((v) => !v);
                    }}
                    onToggleControllerCapture={() => void handleToggleControllerCapture()}
                    onClearControllerBinding={() => {
                      setDraft((prev) =>
                        prev ? { ...prev, ptt_controller_button: null } : prev,
                      );
                      setControllerCaptureMsg(null);
                    }}
                  />

                  <LocalAiDialoguesSection
                    draft={draft}
                    llmStatus={llmStatus}
                    installProgress={llmInstallProgress}
                    dialogueStatus={dialogueStatus}
                    isTogglingLlm={isTogglingLlm}
                    isReloadingDialogues={isReloadingDialogues}
                    onChangeDraft={setDraft}
                    onToggleLlmImmediate={(enabled) => void handleToggleLlmImmediate(enabled)}
                    onStartLlmInstall={() => void handleStartLlmInstall()}
                    onCancelLlmInstall={() => void handleCancelLlmInstall()}
                    onReloadDialogues={() => void handleReloadDialogues()}
                  />

                  <CarProfileSettingsSection
                    carModel={carModel}
                    carCompounds={carCompounds}
                    carFuelBaseline={carFuelBaseline}
                    isSaving={isSaving}
                    feedback={carProfileFeedback}
                    onChangeCarModel={(v) => {
                      setCarModel(v);
                      setCarProfileFeedback(null);
                    }}
                    onChangeCarCompounds={(v) => {
                      setCarCompounds(v);
                      setCarProfileFeedback(null);
                    }}
                    onChangeCarFuelBaseline={(v) => {
                      setCarFuelBaseline(v);
                      setCarProfileFeedback(null);
                    }}
                    onSaveProfile={() => void handleSaveCarProfile()}
                  />
                </>
              ) : (
                <DiagnosticsPanelSection
                  diagnostics={diagnostics}
                  isLoading={isLoadingDiagnostics}
                  onRefresh={() => void loadDiagnostics()}
                  onClear={() => void handleClearDiagnostics()}
                />
              )}
            </div>

            <div className="flex items-center justify-end gap-2 border-t border-[var(--border-subtle)] px-5 py-3.5">
              <button type="button" onClick={closeDrawer} className="btn-base btn-ghost px-3 py-2">
                Cancelar
              </button>
              <button
                type="button"
                disabled={isSaving}
                aria-busy={isSaving}
                onClick={() => void handleSaveSettings()}
                className="btn-base btn-primary px-4 py-2"
              >
                {isSaving ? (
                  <RefreshCw className="h-3.5 w-3.5 animate-spin" strokeWidth={1.75} />
                ) : (
                  <Save className="h-3.5 w-3.5" strokeWidth={1.75} />
                )}
                Guardar cambios
              </button>
            </div>
          </>
        )}
      </div>
    </div>
  );
}
