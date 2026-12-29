import { Gamepad2, HardDrive, Keyboard, RefreshCw, Save, X } from "lucide-react";
import { useEffect, useRef, useState } from "react";
import { engineerApi } from "../services/api";
import {
  useCarModel,
  useEngineerStore,
  useSimulatorSource,
  useVoice,
} from "../state/useEngineerStore";
import type { AppSettings, ControllerButtonBinding } from "../types/engineer";
import { acceleratorFromKeyboardEvent, isTypingKey } from "../utils/hotkeys";

function formatControllerBinding(binding: ControllerButtonBinding): string {
  const shortName =
    binding.device_name.replace(/\s+/g, " ").trim().slice(0, 16).trimEnd() || "Mando";
  let btnLabel = `Botón ${binding.button_index}`;
  if (binding.is_pov) {
    if (binding.pov_value === 0) btnLabel = "POV Arriba";
    else if (binding.pov_value === 9000) btnLabel = "POV Derecha";
    else if (binding.pov_value === 18000) btnLabel = "POV Abajo";
    else if (binding.pov_value === 27000) btnLabel = "POV Izquierda";
    else btnLabel = "POV";
  }
  return `${shortName} · ${btnLabel}`;
}

const STT_ENGINE_LABELS: Record<string, string> = {
  "whisper.cpp": "Whisper local (whisper.cpp)",
  "windows-sapi": "Reconocedor de Windows (español)",
  unavailable: "No disponible",
};

interface CarProfileFeedback {
  type: "success" | "error";
  message: string;
}

export function SettingsDrawer() {
  const isOpen = useEngineerStore((s) => s.isSettingsOpen);
  const setOpen = useEngineerStore((s) => s.setSettingsOpen);
  const settings = useEngineerStore((s) => s.settings);
  const setSettings = useEngineerStore((s) => s.setSettings);
  const simulatorSource = useSimulatorSource();
  const telemetryCarModel = useCarModel();
  const setLastError = useEngineerStore((s) => s.setLastError);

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
  const voice = useVoice();

  const wasOpenRef = useRef(false);
  const isCapturingControllerRef = useRef(false);
  const captureSessionRef = useRef(0);

  const cancelControllerCaptureIfActive = () => {
    if (isCapturingControllerRef.current) {
      captureSessionRef.current += 1;
      isCapturingControllerRef.current = false;
      setIsCapturingController(false);
      void engineerApi.cancelControllerCapture();
    }
  };

  const closeDrawer = () => {
    cancelControllerCaptureIfActive();
    setIsCapturingKey(false);
    setOpen(false);
  };

  // Pause global PTT triggers while capturing keyboard key or wheel button.
  const isCapturingAny = isOpen && (isCapturingKey || isCapturingController);
  useEffect(() => {
    if (!isCapturingAny) return;
    void engineerApi.setPttCapturePaused(true);
    return () => {
      void engineerApi.setPttCapturePaused(false);
    };
  }, [isCapturingAny]);

  // Cancel active controller capture on unmount.
  useEffect(() => {
    return () => {
      if (isCapturingControllerRef.current) {
        isCapturingControllerRef.current = false;
        void engineerApi.cancelControllerCapture();
        void engineerApi.setPttCapturePaused(false);
      }
    };
  }, []);

  // Capture the next key press as the new Push-to-Talk accelerator.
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

  // Hydrate draft ONLY on closed -> open transition (or when settings arrives while open & draft is null)
  useEffect(() => {
    if (!isOpen) {
      wasOpenRef.current = false;
      if (isCapturingControllerRef.current) {
        captureSessionRef.current += 1;
        isCapturingControllerRef.current = false;
        setIsCapturingController(false);
        void engineerApi.cancelControllerCapture();
      }
      setIsCapturingKey(false);
      return;
    }

    const justOpened = !wasOpenRef.current;
    wasOpenRef.current = true;

    if (justOpened) {
      setDraft(settings);
      setIsCapturingKey(false);
      setIsCapturingController(false);
      isCapturingControllerRef.current = false;
      setControllerCaptureMsg(null);
      setDetectMessage(null);
      setCarProfileFeedback(null);
      if (!carModel.trim() && telemetryCarModel) {
        setCarModel(telemetryCarModel);
      }
    } else if (draft === null && settings !== null) {
      setDraft(settings);
    }
  }, [isOpen, settings, draft, carModel, telemetryCarModel]);

  // Close on Escape key while drawer is open (or cancel controller capture if active)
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
  }, [isOpen, isCapturingKey]);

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
        simulator_source: simulatorSource,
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
      <div className="flex h-full w-full max-w-md flex-col border-l border-t-2 border-l-[var(--border-strong)] border-t-[#e10600] bg-[#161616]">
        <div className="flex items-center justify-between border-b border-[var(--border-subtle)] px-5 py-4">
          <h2 id="settings-drawer-title" className="text-base font-semibold text-white">
            Configuración FDA
          </h2>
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
            <p>
              No se pudo cargar la configuración del servicio local de FDA Race Engineer.
            </p>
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
              <div className="space-y-3">
                <h3 className="text-sm font-semibold text-white">
                  Simulador y ruta de Assetto Corsa
                </h3>

                <div>
                  <label htmlFor="cfg-ac-dir" className="mb-1 block text-[var(--text-secondary)]">
                    Carpeta de Assetto Corsa (opcional, para leer tyres.ini)
                  </label>
                  <div className="flex gap-2">
                    <input
                      id="cfg-ac-dir"
                      className="fda-input"
                      placeholder="E:\SteamLibrary\steamapps\common\assettocorsa"
                      value={draft.ac_install_dir}
                      onChange={(e) => setDraft({ ...draft, ac_install_dir: e.target.value })}
                    />
                    <button
                      type="button"
                      disabled={isDetecting}
                      aria-busy={isDetecting}
                      onClick={() => void handleDetectAc()}
                      className="btn-base btn-secondary shrink-0 px-2.5"
                      title="Buscar Assetto Corsa en todos los discos internos y externos"
                    >
                      {isDetecting ? (
                        <RefreshCw className="h-3.5 w-3.5 animate-spin" strokeWidth={1.75} />
                      ) : (
                        <HardDrive className="h-3.5 w-3.5" strokeWidth={1.75} />
                      )}
                      <span>{isDetecting ? "Buscando..." : "Detectar"}</span>
                    </button>
                  </div>
                  {detectMessage ? (
                    <p className="mt-1.5 text-[11px] text-[var(--text-secondary)]">
                      {detectMessage}
                    </p>
                  ) : null}
                </div>

                <div className="grid grid-cols-2 gap-3">
                  <div>
                    <label htmlFor="cfg-margin" className="mb-1 block text-[var(--text-secondary)]">
                      Margen combustible (vtas)
                    </label>
                    <input
                      id="cfg-margin"
                      type="number"
                      step="0.5"
                      min={0}
                      max={10}
                      className="fda-input tabular"
                      value={draft.safety_margin_laps}
                      onChange={(e) =>
                        setDraft({ ...draft, safety_margin_laps: Number(e.target.value) || 0 })
                      }
                    />
                  </div>
                  <div>
                    <label htmlFor="cfg-driver" className="mb-1 block text-[var(--text-secondary)]">
                      Nombre del piloto
                    </label>
                    <input
                      id="cfg-driver"
                      className="fda-input"
                      value={draft.driver_name}
                      onChange={(e) => setDraft({ ...draft, driver_name: e.target.value })}
                    />
                  </div>
                </div>

                <label className="flex cursor-pointer items-center justify-between gap-3 rounded-[4px] border border-[var(--border-subtle)] bg-[#1f1f1f] px-3 py-2">
                  <span className="min-w-0">
                    <span className="block font-medium text-white">
                      Aplicar paradas en Quick Pits (AC1)
                    </span>
                    <span className="block text-[10px] text-[var(--text-muted)]">
                      Actualiza last.sp y el menú Quick Pits al confirmar parada (USE_MOUSE_PITSTOP=0).
                    </span>
                  </span>
                  <input
                    type="checkbox"
                    checked={draft.pitstop_auto_apply ?? true}
                    onChange={(e) =>
                      setDraft({ ...draft, pitstop_auto_apply: e.target.checked })
                    }
                    className="h-4 w-4 shrink-0 accent-[#e10600]"
                  />
                </label>
              </div>

              <div className="space-y-3 border-t border-[var(--border-subtle)] pt-4">
                <h3 className="text-sm font-semibold text-white">Voz y Push-to-Talk</h3>
                <p className="text-[11px] text-[var(--text-secondary)]">
                  Reconocimiento de voz:{" "}
                  <strong
                    className={voice?.stt_available ? "text-[#10b981]" : "text-[#f59e0b]"}
                  >
                    {STT_ENGINE_LABELS[voice?.stt_backend ?? "unavailable"] ??
                      voice?.stt_backend}
                  </strong>
                </p>
                <div className="grid grid-cols-2 gap-3">
                  <div>
                    <label htmlFor="cfg-ptt" className="mb-1 block text-[var(--text-secondary)]">
                      Tecla Push-to-Talk
                    </label>
                    <button
                      id="cfg-ptt"
                      type="button"
                      aria-pressed={isCapturingKey}
                      onClick={() => {
                        if (!isCapturingKey) cancelControllerCaptureIfActive();
                        setIsCapturingKey((v) => !v);
                      }}
                      className={`btn-base w-full justify-between px-2.5 py-2 text-xs ${
                        isCapturingKey ? "btn-primary" : "btn-secondary"
                      }`}
                    >
                      <span className="font-mono tabular">
                        {isCapturingKey ? "Pulsa una tecla…" : draft.ptt_hotkey.toUpperCase()}
                      </span>
                      <Keyboard className="h-3.5 w-3.5 shrink-0" strokeWidth={1.5} />
                    </button>
                    <p className="mt-1 text-[10px] leading-snug text-[var(--text-muted)]">
                      {isCapturingKey
                        ? "Admite Ctrl/Alt/Shift + tecla. Esc cancela."
                        : isTypingKey(draft.ptt_hotkey)
                          ? "Aviso: esa tecla dejará de escribirse en otras apps."
                          : "Funciona en paralelo con el botón del volante."}
                    </p>
                  </div>
                  <div>
                    <label
                      htmlFor="cfg-ptt-wheel"
                      className="mb-1 block text-[var(--text-secondary)]"
                    >
                      Botón de volante / mando
                    </label>
                    <div className="flex gap-1.5">
                      <button
                        id="cfg-ptt-wheel"
                        type="button"
                        aria-pressed={isCapturingController}
                        onClick={() => void handleToggleControllerCapture()}
                        className={`btn-base min-w-0 flex-1 justify-between px-2.5 py-2 text-xs ${
                          isCapturingController ? "btn-primary" : "btn-secondary"
                        }`}
                      >
                        <span className="truncate font-mono">
                          {isCapturingController
                            ? "Pulsa un botón…"
                            : draft.ptt_controller_button
                              ? formatControllerBinding(draft.ptt_controller_button)
                              : "Asignar botón"}
                        </span>
                        <Gamepad2 className="h-3.5 w-3.5 shrink-0" strokeWidth={1.5} />
                      </button>
                      {draft.ptt_controller_button ? (
                        <button
                          type="button"
                          onClick={() => {
                            setDraft((prev) =>
                              prev ? { ...prev, ptt_controller_button: null } : prev,
                            );
                            setControllerCaptureMsg(null);
                          }}
                          className="btn-base btn-secondary shrink-0 px-2 py-2 text-[11px]"
                          title="Quitar botón de volante o mando"
                        >
                          Quitar
                        </button>
                      ) : null}
                    </div>
                    <p className="mt-1 text-[10px] leading-snug text-[var(--text-muted)]">
                      {isCapturingController
                        ? "Pulsa cualquier botón del volante o mando. Esc cancela."
                        : controllerCaptureMsg
                          ? controllerCaptureMsg
                          : draft.ptt_controller_button
                            ? `Asignado: ${formatControllerBinding(draft.ptt_controller_button)}`
                            : "Sin asignar. Captura directa de volante o mando."}
                    </p>
                  </div>
                </div>
                <div className="grid grid-cols-2 gap-3">
                  <div>
                    <label
                      htmlFor="cfg-whisper"
                      className="mb-1 block text-[var(--text-secondary)]"
                    >
                      Modelo Whisper (si está instalado)
                    </label>
                    <select
                      id="cfg-whisper"
                      className="fda-input"
                      value={draft.stt_model}
                      onChange={(e) =>
                        setDraft({
                          ...draft,
                          stt_model: e.target.value as AppSettings["stt_model"],
                        })
                      }
                    >
                      <option value="tiny">tiny (mínimo consumo)</option>
                      <option value="base">base (equilibrado)</option>
                      <option value="small">small (mayor precisión)</option>
                    </select>
                  </div>
                  <div>
                    <label htmlFor="cfg-tts" className="mb-1 block text-[var(--text-secondary)]">
                      Motor de voz (TTS español)
                    </label>
                    <select
                      id="cfg-tts"
                      className="fda-input"
                      value={draft.tts_backend}
                      onChange={(e) =>
                        setDraft({
                          ...draft,
                          tts_backend: e.target.value as AppSettings["tts_backend"],
                        })
                      }
                    >
                      <option value="auto">Automático (Piper → Windows SAPI)</option>
                      <option value="piper">Solo Piper ONNX local</option>
                      <option value="sapi">Solo Windows SAPI</option>
                      <option value="disabled">Desactivado</option>
                    </select>
                  </div>
                </div>
              </div>

              <div className="space-y-3 border-t border-[var(--border-subtle)] pt-4">
                <h3 className="text-sm font-semibold text-white">Perfil manual de vehículo</h3>
                <p className="text-[11px] leading-relaxed text-[var(--text-muted)]">
                  Útil cuando un coche de AC1 tiene física empaquetada en data.acd y no se pueden
                  leer sus compuestos.
                </p>

                <div>
                  <label
                    htmlFor="cfg-car-model"
                    className="mb-1 block text-[var(--text-secondary)]"
                  >
                    ID del coche
                  </label>
                  <input
                    id="cfg-car-model"
                    placeholder="ej. ks_ferrari_488_gt3"
                    className="fda-input"
                    value={carModel}
                    onChange={(e) => {
                      setCarModel(e.target.value);
                      setCarProfileFeedback(null);
                    }}
                  />
                </div>

                <div>
                  <label
                    htmlFor="cfg-car-compounds"
                    className="mb-1 block text-[var(--text-secondary)]"
                  >
                    Compuestos disponibles
                  </label>
                  <input
                    id="cfg-car-compounds"
                    placeholder="Soft, Medium, Hard"
                    className="fda-input"
                    value={carCompounds}
                    onChange={(e) => {
                      setCarCompounds(e.target.value);
                      setCarProfileFeedback(null);
                    }}
                  />
                </div>

                <div>
                  <label htmlFor="cfg-car-fuel" className="mb-1 block text-[var(--text-secondary)]">
                    Consumo base L/vta (opcional)
                  </label>
                  <div className="flex gap-2">
                    <input
                      id="cfg-car-fuel"
                      type="number"
                      min={0}
                      step="0.1"
                      placeholder="ej. 2.8"
                      className="fda-input tabular"
                      value={carFuelBaseline}
                      onChange={(e) => {
                        setCarFuelBaseline(e.target.value);
                        setCarProfileFeedback(null);
                      }}
                    />
                    <button
                      type="button"
                      disabled={isSaving || !carModel.trim()}
                      onClick={() => void handleSaveCarProfile()}
                      className="btn-base btn-secondary shrink-0 px-3"
                    >
                      Guardar perfil
                    </button>
                  </div>
                </div>

                {carProfileFeedback ? (
                  <p
                    role="status"
                    className={`text-[11px] font-medium ${
                      carProfileFeedback.type === "success" ? "text-[#10B981]" : "text-[#FCA5A5]"
                    }`}
                  >
                    {carProfileFeedback.message}
                  </p>
                ) : null}
              </div>
            </div>

            <div className="flex items-center justify-end gap-2 border-t border-[var(--border-subtle)] px-5 py-3.5">
              <button
                type="button"
                onClick={closeDrawer}
                className="btn-base btn-ghost px-3 py-2"
              >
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
