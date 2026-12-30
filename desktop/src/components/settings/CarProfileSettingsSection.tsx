interface CarProfileFeedback {
  type: "success" | "error";
  message: string;
}

interface CarProfileSettingsSectionProps {
  carModel: string;
  carCompounds: string;
  carFuelBaseline: string;
  isSaving: boolean;
  feedback: CarProfileFeedback | null;
  onChangeCarModel: (value: string) => void;
  onChangeCarCompounds: (value: string) => void;
  onChangeCarFuelBaseline: (value: string) => void;
  onSaveProfile: () => void;
}

export function CarProfileSettingsSection({
  carModel,
  carCompounds,
  carFuelBaseline,
  isSaving,
  feedback,
  onChangeCarModel,
  onChangeCarCompounds,
  onChangeCarFuelBaseline,
  onSaveProfile,
}: CarProfileSettingsSectionProps) {
  return (
    <div className="space-y-3 border-t border-[var(--border-subtle)] pt-4">
      <h3 className="text-sm font-semibold text-white">Perfil manual de vehículo</h3>
      <p className="text-[11px] leading-relaxed text-[var(--text-muted)]">
        Útil cuando un coche de AC1 tiene física empaquetada en data.acd y no se pueden leer sus
        compuestos.
      </p>

      <div>
        <label htmlFor="cfg-car-model" className="mb-1 block text-[var(--text-secondary)]">
          ID del coche
        </label>
        <input
          id="cfg-car-model"
          placeholder="ej. ks_ferrari_488_gt3"
          className="fda-input"
          value={carModel}
          onChange={(e) => onChangeCarModel(e.target.value)}
        />
      </div>

      <div>
        <label htmlFor="cfg-car-compounds" className="mb-1 block text-[var(--text-secondary)]">
          Compuestos disponibles
        </label>
        <input
          id="cfg-car-compounds"
          placeholder="Soft, Medium, Hard"
          className="fda-input"
          value={carCompounds}
          onChange={(e) => onChangeCarCompounds(e.target.value)}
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
            onChange={(e) => onChangeCarFuelBaseline(e.target.value)}
          />
          <button
            type="button"
            disabled={isSaving || !carModel.trim()}
            onClick={onSaveProfile}
            className="btn-base btn-secondary shrink-0 px-3"
          >
            Guardar perfil
          </button>
        </div>
      </div>

      {feedback ? (
        <p
          role="status"
          className={`text-[11px] font-medium ${
            feedback.type === "success" ? "text-[#10B981]" : "text-[#FCA5A5]"
          }`}
        >
          {feedback.message}
        </p>
      ) : null}
    </div>
  );
}
