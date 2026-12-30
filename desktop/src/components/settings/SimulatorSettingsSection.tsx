import { HardDrive, RefreshCw } from "lucide-react";
import type { AppSettings } from "../../types/engineer";

interface SimulatorSettingsSectionProps {
  draft: AppSettings;
  isDetecting: boolean;
  detectMessage: string | null;
  onChangeDraft: (next: AppSettings) => void;
  onDetectAc: () => void;
}

export function SimulatorSettingsSection({
  draft,
  isDetecting,
  detectMessage,
  onChangeDraft,
  onDetectAc,
}: SimulatorSettingsSectionProps) {
  return (
    <div className="space-y-3">
      <h3 className="text-sm font-semibold text-white">Simulador y ruta de Assetto Corsa</h3>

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
            onChange={(e) => onChangeDraft({ ...draft, ac_install_dir: e.target.value })}
          />
          <button
            type="button"
            disabled={isDetecting}
            aria-busy={isDetecting}
            onClick={onDetectAc}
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
          <p className="mt-1.5 text-[11px] text-[var(--text-secondary)]">{detectMessage}</p>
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
              onChangeDraft({ ...draft, safety_margin_laps: Number(e.target.value) || 0 })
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
            onChange={(e) => onChangeDraft({ ...draft, driver_name: e.target.value })}
          />
        </div>
      </div>

      <label className="flex cursor-pointer items-center justify-between gap-3 rounded-[4px] border border-[var(--border-subtle)] bg-[#1f1f1f] px-3 py-2">
        <span className="min-w-0">
          <span className="block font-medium text-white">Aplicar paradas en Quick Pits (AC1)</span>
          <span className="block text-[10px] text-[var(--text-muted)]">
            Actualiza last.sp y el menú Quick Pits al confirmar parada (USE_MOUSE_PITSTOP=0).
          </span>
        </span>
        <input
          type="checkbox"
          checked={draft.pitstop_auto_apply ?? true}
          onChange={(e) => onChangeDraft({ ...draft, pitstop_auto_apply: e.target.checked })}
          className="h-4 w-4 shrink-0 accent-[#e10600]"
        />
      </label>
    </div>
  );
}
