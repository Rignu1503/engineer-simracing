import { BookmarkPlus, Flag, Trash2 } from "lucide-react";
import { useState } from "react";
import type {
  CarTrackGroupSummary,
  RaceRulesConfig,
  RaceRulesPresetRecord,
  TrackPitProfile,
} from "../../types/engineer";

interface RaceRulesBarProps {
  carTrackGroups: CarTrackGroupSummary[];
  selectedCarModel: string;
  selectedTrackName: string;
  selectedTrackConfig: string;
  isLiveMatching: boolean;
  useLiveState: boolean;
  estimatedTotalLaps: number;
  rules: RaceRulesConfig;
  presets: RaceRulesPresetRecord[];
  pitProfile: TrackPitProfile;
  onSelectCarTrack: (carModel: string, trackName: string, trackConfig: string) => void;
  onToggleUseLiveState: (useLive: boolean) => void;
  onChangeRules: (updated: RaceRulesConfig) => void;
  onSavePreset: (name: string) => void;
  onDeletePreset: (presetId: string) => void;
}

export function RaceRulesBar({
  carTrackGroups,
  selectedCarModel,
  selectedTrackName,
  selectedTrackConfig,
  isLiveMatching,
  useLiveState,
  estimatedTotalLaps,
  rules,
  presets,
  pitProfile,
  onSelectCarTrack,
  onToggleUseLiveState,
  onChangeRules,
  onSavePreset,
  onDeletePreset,
}: RaceRulesBarProps) {
  const [newPresetName, setNewPresetName] = useState("");
  const [showSaveBox, setShowSaveBox] = useState(false);

  const selectedKey = `${selectedCarModel}::${selectedTrackName}::${selectedTrackConfig}`;
  const activePreset = presets.find((p) => p.id === rules.preset_id) ?? null;

  const pitSourceTag =
    pitProfile.quality === "MANUAL_PROFILE"
      ? "Manual"
      : pitProfile.quality === "DERIVED"
        ? `Medido (${pitProfile.sample_count} muestras)`
        : "Base circuito";

  return (
    <section
      data-testid="race-rules-bar"
      className="fda-panel p-3.5 sm:px-4"
      aria-label="Reglamento FDA y formato de carrera"
    >
      {/* Top Row: Car+Track Selector, Mode (Pre-Race vs Live), and FDA Presets */}
      <div className="flex flex-wrap items-end justify-between gap-3 border-b border-[rgb(255_255_255/10%)] pb-3">
        <div className="flex flex-wrap items-end gap-2.5">
          <label className="flex min-w-[230px] flex-col gap-1 text-xs text-[#a8a8a8]">
            <span className="font-medium">Vehículo y circuito (SQLite / Vivo)</span>
            <select
              aria-label="Seleccionar vehículo y circuito"
              value={selectedKey}
              onChange={(e) => {
                const [car = "", track = "", cfg = ""] = e.target.value.split("::");
                if (car && track) {
                  onSelectCarTrack(car, track, cfg);
                }
              }}
              className="fda-input min-h-8 bg-[#1f1f1f] py-1 text-xs text-white"
            >
              {selectedCarModel &&
              !carTrackGroups.some(
                (g) =>
                  `${g.car_model}::${g.track_name}::${g.track_config}` === selectedKey,
              ) ? (
                <option value={selectedKey}>
                  {selectedCarModel} · {selectedTrackName}
                  {selectedTrackConfig ? ` (${selectedTrackConfig})` : ""} [Sesión activa]
                </option>
              ) : null}
              {carTrackGroups.length === 0 && !selectedCarModel ? (
                <option value="::::">Sin sesiones guardadas todavía</option>
              ) : null}
              {carTrackGroups.map((g) => {
                const key = `${g.car_model}::${g.track_name}::${g.track_config}`;
                return (
                  <option key={key} value={key}>
                    {g.car_model} · {g.track_name}
                    {g.track_config ? ` (${g.track_config})` : ""} ({g.valid_lap_count} vtas)
                  </option>
                );
              })}
            </select>
          </label>

          <label className="flex min-w-[220px] flex-col gap-1 text-xs text-[#a8a8a8]">
            <span className="font-medium">Plantilla de reglamento FDA</span>
            <select
              aria-label="Plantilla de reglamento FDA"
              value={rules.preset_id ?? ""}
              onChange={(e) => {
                const found = presets.find((p) => p.id === e.target.value);
                if (found) {
                  onChangeRules({ ...found.rules, preset_id: found.id });
                }
              }}
              className="fda-input min-h-8 bg-[#1f1f1f] py-1 text-xs text-white"
            >
              <option value="" disabled>
                Personalizado
              </option>
              {presets.map((preset) => (
                <option key={preset.id} value={preset.id}>
                  {preset.name}
                </option>
              ))}
            </select>
          </label>

          {showSaveBox ? (
            <div className="flex items-center gap-1.5">
              <input
                type="text"
                value={newPresetName}
                onChange={(e) => setNewPresetName(e.target.value)}
                placeholder="Ej. Copa FDA GT3 45m"
                aria-label="Nombre del reglamento"
                className="fda-input min-h-8 w-44 py-1 text-xs"
              />
              <button
                type="button"
                disabled={newPresetName.trim().length === 0}
                onClick={() => {
                  onSavePreset(newPresetName.trim());
                  setNewPresetName("");
                  setShowSaveBox(false);
                }}
                className="btn-base btn-primary min-h-8 px-2.5 text-xs"
              >
                Guardar
              </button>
              <button
                type="button"
                onClick={() => setShowSaveBox(false)}
                className="btn-base btn-ghost min-h-8 px-2 text-xs"
              >
                Cancelar
              </button>
            </div>
          ) : (
            <div className="flex items-center gap-1.5">
              <button
                type="button"
                onClick={() => setShowSaveBox(true)}
                className="btn-base btn-secondary min-h-8 gap-1.5 px-2.5 text-xs"
              >
                <BookmarkPlus className="h-3.5 w-3.5" strokeWidth={1.6} />
                <span>Guardar reglamento</span>
              </button>
              {activePreset && !activePreset.is_builtin ? (
                <button
                  type="button"
                  onClick={() => onDeletePreset(activePreset.id)}
                  aria-label="Eliminar reglamento personalizado"
                  title="Eliminar reglamento personalizado"
                  className="btn-base btn-ghost min-h-8 w-8 px-0 text-[#ff8986]"
                >
                  <Trash2 className="h-3.5 w-3.5" strokeWidth={1.6} />
                </button>
              ) : null}
            </div>
          )}
        </div>

        {/* Pre-Race vs Live Toggle Pill */}
        <div className="flex items-center gap-2">
          <div className="inline-flex rounded-[4px] border border-[rgb(255_255_255/10%)] bg-[#161616] p-0.5 text-xs">
            <button
              type="button"
              onClick={() => onToggleUseLiveState(false)}
              className={`btn-base min-h-7 px-2.5 py-0.5 text-xs ${
                !useLiveState || !isLiveMatching
                  ? "bg-[#2a2a2a] text-white"
                  : "text-[#a8a8a8] hover:text-white"
              }`}
            >
              Pre-Carrera (Parrilla)
            </button>
            <button
              type="button"
              disabled={!isLiveMatching}
              onClick={() => onToggleUseLiveState(true)}
              title={
                isLiveMatching
                  ? "Optimizar desde la vuelta, desgaste y combustible actuales"
                  : "Entra a pista con este coche y circuito para simular desde tu estado en vivo"
              }
              className={`btn-base min-h-7 px-2.5 py-0.5 text-xs ${
                useLiveState && isLiveMatching
                  ? "bg-[#10b981]/20 text-[#10b981]"
                  : "text-[#a8a8a8]"
              }`}
            >
              En Vivo
            </button>
          </div>

          <span className="inline-flex items-center gap-1.5 rounded border border-[rgb(255_255_255/10%)] bg-[#1f1f1f] px-2 py-1 font-mono text-xs text-white">
            <Flag className="h-3 w-3 text-[#e10600]" strokeWidth={1.7} />
            {estimatedTotalLaps} vtas est.
          </span>
        </div>
      </div>

      {/* Bottom Row: Dense Championship Rules Controls */}
      <div className="mt-3 grid grid-cols-2 gap-2.5 sm:grid-cols-4 lg:grid-cols-7">
        <label className="flex flex-col gap-1 text-[11px] text-[#a8a8a8]">
          <span>Formato duración</span>
          <select
            aria-label="Formato de duración"
            value={rules.mode}
            onChange={(e) =>
              onChangeRules({
                ...rules,
                mode: e.target.value === "TIMED_MINUTES" ? "TIMED_MINUTES" : "LAPS",
              })
            }
            className="fda-input min-h-8 bg-[#1f1f1f] py-1 text-xs text-white"
          >
            <option value="LAPS">Por vueltas</option>
            <option value="TIMED_MINUTES">Por tiempo (min)</option>
          </select>
        </label>

        {rules.mode === "LAPS" ? (
          <label className="flex flex-col gap-1 text-[11px] text-[#a8a8a8]">
            <span>Total vueltas</span>
            <input
              type="number"
              min={2}
              max={250}
              aria-label="Total vueltas"
              value={rules.total_laps}
              onChange={(e) =>
                onChangeRules({
                  ...rules,
                  total_laps: Math.max(1, Number.parseInt(e.target.value || "1", 10)),
                })
              }
              className="fda-input tabular min-h-8 py-1 text-xs"
            />
          </label>
        ) : (
          <div className="flex flex-col gap-1 text-[11px] text-[#a8a8a8]">
            <span>Minutos / +1 vta</span>
            <div className="flex items-center gap-1.5">
              <input
                type="number"
                min={5}
                max={360}
                aria-label="Duración en minutos"
                value={rules.duration_minutes}
                onChange={(e) =>
                  onChangeRules({
                    ...rules,
                    duration_minutes: Math.max(
                      1,
                      Number.parseFloat(e.target.value || "20"),
                    ),
                  })
                }
                className="fda-input tabular min-h-8 py-1 text-xs"
              />
              <label className="inline-flex shrink-0 cursor-pointer items-center gap-1 text-xs text-white">
                <input
                  type="checkbox"
                  checked={rules.has_extra_lap}
                  onChange={(e) =>
                    onChangeRules({ ...rules, has_extra_lap: e.target.checked })
                  }
                  className="accent-[#e10600]"
                />
                <span>+1v</span>
              </label>
            </div>
          </div>
        )}

        <div className="flex flex-col gap-1 text-[11px] text-[#a8a8a8]">
          <span>Parada obligatoria</span>
          <button
            type="button"
            onClick={() =>
              onChangeRules({
                ...rules,
                mandatory_pit_stop: !rules.mandatory_pit_stop,
              })
            }
            aria-pressed={rules.mandatory_pit_stop}
            className={`btn-base min-h-8 px-2 text-xs ${
              rules.mandatory_pit_stop
                ? "border border-[#f59e0b]/45 bg-[#f59e0b]/15 text-[#fcd34d]"
                : "btn-secondary text-[#a8a8a8]"
            }`}
          >
            {rules.mandatory_pit_stop ? "Obligatoria: Sí" : "Libre (0+ paradas)"}
          </button>
        </div>

        <div className="flex flex-col gap-1 text-[11px] text-[#a8a8a8]">
          <span>Ventana boxes (V)</span>
          <div className="grid grid-cols-2 gap-1">
            <input
              type="number"
              min={1}
              placeholder="Ini"
              aria-label="Vuelta inicio ventana"
              value={rules.pit_window_start ?? ""}
              onChange={(e) =>
                onChangeRules({
                  ...rules,
                  pit_window_start: e.target.value
                    ? Number.parseInt(e.target.value, 10)
                    : null,
                })
              }
              className="fda-input tabular min-h-8 px-2 py-1 text-xs"
            />
            <input
              type="number"
              min={1}
              placeholder="Fin"
              aria-label="Vuelta fin ventana"
              value={rules.pit_window_end ?? ""}
              onChange={(e) =>
                onChangeRules({
                  ...rules,
                  pit_window_end: e.target.value
                    ? Number.parseInt(e.target.value, 10)
                    : null,
                })
              }
              className="fda-input tabular min-h-8 px-2 py-1 text-xs"
            />
          </div>
        </div>

        <label className="flex flex-col gap-1 text-[11px] text-[#a8a8a8]">
          <span>Compuestos mín.</span>
          <select
            aria-label="Compuestos distintos mínimos"
            value={rules.min_distinct_compounds}
            onChange={(e) =>
              onChangeRules({
                ...rules,
                min_distinct_compounds: Number.parseInt(e.target.value, 10) || 1,
              })
            }
            className="fda-input min-h-8 bg-[#1f1f1f] py-1 text-xs text-white"
          >
            <option value={1}>1 compuesto (libre)</option>
            <option value={2}>2 compuestos distintos</option>
          </select>
        </label>

        <label className="flex flex-col gap-1 text-[11px] text-[#a8a8a8]">
          <span className="flex items-center justify-between gap-1">
            <span>Tránsito pit (s)</span>
            <span className="text-[10px] text-[#10b981]">{pitSourceTag}</span>
          </span>
          <input
            type="number"
            step="0.5"
            min={5}
            max={80}
            aria-label="Pérdida tránsito pit lane en segundos"
            value={
              rules.pit_transit_loss_override_s ?? pitProfile.effective_transit_loss_s
            }
            onChange={(e) => {
              const val = Number.parseFloat(e.target.value);
              onChangeRules({
                ...rules,
                pit_transit_loss_override_s:
                  Number.isFinite(val) && val > 0 ? val : null,
              });
            }}
            className="fda-input tabular min-h-8 py-1 text-xs"
          />
        </label>

        <label className="flex flex-col gap-1 text-[11px] text-[#a8a8a8]">
          <span>Margen seg. (vtas)</span>
          <input
            type="number"
            step="0.1"
            min={0.2}
            max={5.0}
            aria-label="Margen de seguridad en vueltas"
            value={rules.safety_margin_laps}
            onChange={(e) => {
              const val = Number.parseFloat(e.target.value);
              onChangeRules({
                ...rules,
                safety_margin_laps: Number.isFinite(val) ? Math.max(0, val) : 1.0,
              });
            }}
            className="fda-input tabular min-h-8 py-1 text-xs"
          />
        </label>
      </div>
    </section>
  );
}
