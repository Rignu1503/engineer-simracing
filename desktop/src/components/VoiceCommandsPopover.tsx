import { X } from "lucide-react";

interface VoiceCommandsPopoverProps {
  isLlmActive: boolean;
  onSelectPhrase: (phrase: string) => void;
  onClose: () => void;
}

const COMMAND_GROUPS: ReadonlyArray<{
  title: string;
  phrases: ReadonlyArray<string>;
}> = [
  {
    title: "Combustible y Estrategia",
    phrases: [
      "¿Cuánto combustible me queda?",
      "¿Cuántas vueltas puedo hacer?",
      "¿Cuándo recomiendas entrar a boxes?",
    ],
  },
  {
    title: "Estrategia Óptima y Ahorro (Lift & Coast)",
    phrases: [
      "¿Cuál es la mejor estrategia?",
      "¿Cuánto tengo que ahorrar para no parar?",
      "¿Cuántas vueltas aguantan estas gomas?",
      "Aplica la estrategia óptima en boxes",
    ],
  },
  {
    title: "Boxes (Preparar / Confirmar / Cancelar)",
    phrases: [
      "Prepara una parada con neumáticos Medium y 35 litros",
      "Prepara parada solo combustible 25 litros",
      "Confirmo",
      "Cancela la parada",
    ],
  },
  {
    title: "Neumáticos, Presiones y Pista",
    phrases: [
      "¿Cómo están los neumáticos?",
      "¿Cómo están las presiones?",
      "¿Temperatura de pista y grip?",
    ],
  },
  {
    title: "Curvas, Segmentos, Récord y Setup",
    phrases: [
      "¿En qué curva pierdo más tiempo?",
      "¿En qué segmento pierdo más?",
      "¿Cuál es mi Mejor Teórico y cuánto potencial tengo?",
      "¿Qué setup llevo y cuánto vale?",
    ],
  },
  {
    title: "Memoria Corta y Control de Radio",
    phrases: [
      "Repíteme el último mensaje",
      "¿Y las presiones?",
      "Silencio en radio por 2 vueltas",
      "Reactiva la radio",
    ],
  },
];

const OPEN_AI_PHRASES: ReadonlyArray<string> = [
  "¿Aguanto 5 vueltas más con estas gomas o entro antes?",
  "¿En qué debo enfocarme en la próxima vuelta para bajar medio segundo?",
];

export function VoiceCommandsPopover({
  isLlmActive,
  onSelectPhrase,
  onClose,
}: VoiceCommandsPopoverProps) {
  return (
    <div
      role="dialog"
      aria-label="Oraciones disponibles para el ingeniero"
      data-testid="voice-commands-popover"
      className="absolute inset-0 z-20 flex flex-col overflow-hidden rounded-[4px] border border-[rgb(255_255_255/18%)] bg-[#14161a]/98 p-2.5 text-xs shadow-2xl backdrop-blur-sm"
    >
      <div className="mb-2 flex shrink-0 items-center justify-between gap-2 border-b border-[rgb(255_255_255/10%)] pb-1.5">
        <strong className="font-semibold text-white">
          Oraciones disponibles (clic para enviar)
        </strong>
        <button
          type="button"
          onClick={onClose}
          aria-label="Cerrar lista de oraciones"
          className="btn-base btn-ghost h-6 w-6 px-0 text-[#a8a8a8] hover:text-white"
        >
          <X className="h-3.5 w-3.5" strokeWidth={1.75} />
        </button>
      </div>

      <div
        data-testid="voice-commands-scroll"
        className="flex-1 min-h-0 space-y-2.5 overflow-y-auto pr-1.5 [scrollbar-gutter:stable]"
      >
        {COMMAND_GROUPS.map((group) => (
          <div key={group.title}>
            <span className="mb-1 block text-[10px] font-semibold text-[#a8a8a8]">
              {group.title}
            </span>
            <div className="flex flex-wrap gap-1">
              {group.phrases.map((phrase) => (
                <button
                  key={phrase}
                  type="button"
                  onClick={() => {
                    onSelectPhrase(phrase);
                    onClose();
                  }}
                  className="rounded border border-[rgb(255_255_255/10%)] bg-[#1f2128] px-2 py-0.5 text-left text-[11px] text-[#e5e5e5] transition-colors hover:border-[#e10600]/60 hover:text-white"
                >
                  {phrase}
                </button>
              ))}
            </div>
          </div>
        ))}

        <div>
          <span className="mb-1 block text-[10px] font-semibold text-[#38bdf8]">
            Preguntas abiertas (Modo IA Local {isLlmActive ? "Activo" : "Apagado"})
          </span>
          <div className="flex flex-wrap gap-1">
            {OPEN_AI_PHRASES.map((phrase) => (
              <button
                key={phrase}
                type="button"
                onClick={() => {
                  onSelectPhrase(phrase);
                  onClose();
                }}
                className="rounded border border-[#38bdf8]/25 bg-[#0b1b29] px-2 py-0.5 text-left text-[11px] text-[#bae6fd] transition-colors hover:border-[#38bdf8]/60 hover:text-white"
              >
                {phrase}
              </button>
            ))}
          </div>
        </div>
      </div>
    </div>
  );
}
