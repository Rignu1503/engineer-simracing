//! Hybrid Spanish race-radio intent parser combining deterministic patterns,
//! phonetic canonicalization, short-term conversational follow-ups, and fuzzy keyword scoring.

use once_cell::sync::Lazy;
use regex::Regex;

use crate::ai::conversation_memory::ConversationTopic;
use crate::ai::phonetic_normalizer::{normalize_spanish_phonetic, score_intent_keywords};
use crate::core::models::MessageCategory;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IntentType {
    ConfirmPitStop,
    CancelPitStop,
    PreparePitStop,
    ApplyStrategyPitCommand,
    RadioSilenceCommand,
    RadioResumeCommand,
    RepeatLastMessage,
    FuelRemaining,
    LapsRemaining,
    SessionRemaining,
    GapStatus,
    PitRecommendation,
    PaceAnalysis,
    TyreStatus,
    TyrePressuresStatus,
    TrackConditionsStatus,
    PitPlanStatus,
    SessionSummary,
    CarLiveStatus,
    PositionStatus,
    LapTimeStatus,
    CornerTimeLoss,
    SegmentTimeLoss,
    TrackBenchmarkStatus,
    ActiveSetupStatus,
    OptimalStrategyQuery,
    FuelSaveQuery,
    TyreStintLifeQuery,
    Unknown,
}

impl IntentType {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::ConfirmPitStop => "CONFIRM_PIT_STOP",
            Self::CancelPitStop => "CANCEL_PIT_STOP",
            Self::PreparePitStop => "PREPARE_PIT_STOP",
            Self::ApplyStrategyPitCommand => "APPLY_STRATEGY_PIT_COMMAND",
            Self::RadioSilenceCommand => "RADIO_SILENCE_COMMAND",
            Self::RadioResumeCommand => "RADIO_RESUME_COMMAND",
            Self::RepeatLastMessage => "REPEAT_LAST_MESSAGE",
            Self::FuelRemaining => "FUEL_REMAINING",
            Self::LapsRemaining => "LAPS_REMAINING",
            Self::SessionRemaining => "SESSION_REMAINING",
            Self::GapStatus => "GAP_STATUS",
            Self::PitRecommendation => "PIT_RECOMMENDATION",
            Self::PaceAnalysis => "PACE_ANALYSIS",
            Self::TyreStatus => "TYRE_STATUS",
            Self::TyrePressuresStatus => "TYRE_PRESSURES_STATUS",
            Self::TrackConditionsStatus => "TRACK_CONDITIONS_STATUS",
            Self::PitPlanStatus => "PIT_PLAN_STATUS",
            Self::SessionSummary => "SESSION_SUMMARY",
            Self::CarLiveStatus => "CAR_LIVE_STATUS",
            Self::PositionStatus => "POSITION_STATUS",
            Self::LapTimeStatus => "LAP_TIME_STATUS",
            Self::CornerTimeLoss => "CORNER_TIME_LOSS",
            Self::SegmentTimeLoss => "SEGMENT_TIME_LOSS",
            Self::TrackBenchmarkStatus => "TRACK_BENCHMARK_STATUS",
            Self::ActiveSetupStatus => "ACTIVE_SETUP_STATUS",
            Self::OptimalStrategyQuery => "OPTIMAL_STRATEGY_QUERY",
            Self::FuelSaveQuery => "FUEL_SAVE_QUERY",
            Self::TyreStintLifeQuery => "TYRE_STINT_LIFE_QUERY",
            Self::Unknown => "UNKNOWN",
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct PitParameters {
    pub compound: Option<String>,
    pub fuel_to_add_liters: Option<f32>,
    pub target_lap: Option<i32>,
    pub change_tyres: Option<bool>,
    pub refuel: Option<bool>,
    pub repair_bodywork: bool,
}

#[derive(Debug, Clone)]
pub struct ParsedIntent {
    pub category: MessageCategory,
    pub intent_type: IntentType,
    pub pit_params: PitParameters,
    pub silence_laps: Option<i32>,
    pub raw_text: String,
    pub normalized_text: String,
    pub confidence: f32,
    pub match_method: &'static str,
}

static INTERROGATIVE_PIT_RE: Lazy<Regex> = Lazy::new(|| {
    Regex::new(
        r"\b(cuando|en que vueltas?|recomiendas|recomienda|ventana de parada|pit window|cual es|como va|estado de)\b",
    )
    .expect("valid interrogative pit regex")
});
static CONFIRM_RE: Lazy<Regex> = Lazy::new(|| {
    Regex::new(
        r"\b(confirmo|confirmado|confirmar|adelante|hazlo|haslo|dale|aprobado|si confirma|box confirmado|boxes confirmado|ok confirma)\b",
    )
    .expect("valid confirm regex")
});
static CANCEL_RE: Lazy<Regex> = Lazy::new(|| {
    Regex::new(
        r"\b(cancela|cancelar|cancelado|aborta|abortar|anula|anular|olvida la parada|no entres|quedate fuera)\b",
    )
    .expect("valid cancel regex")
});
static RADIO_RESUME_RE: Lazy<Regex> = Lazy::new(|| {
    Regex::new(
        r"\b(reactiva(r)?\s+(la\s+)?radio|activa(r)?\s+(la\s+)?radio|vuelve\s+a\s+hablar(me)?|quita(r)?\s+(el\s+)?silencio|fin\s+del?\s+silencio|hablame\s+de\s+nuevo)\b",
    )
    .expect("valid radio resume regex")
});
static RADIO_SILENCE_RE: Lazy<Regex> = Lazy::new(|| {
    Regex::new(
        r"\b(silencio(\s+en\s+(la\s+)?radio|\s+por\s+\d+|\s+\d+\s+vueltas?)?|modo\s+silencio|callate|no\s+me\s+hables|cierra\s+(la\s+)?radio)\b",
    )
    .expect("valid radio silence regex")
});
static SILENCE_LAPS_RE: Lazy<Regex> =
    Lazy::new(|| Regex::new(r"\b(\d{1,2})\s*vueltas?\b").expect("valid silence laps regex"));
static REPEAT_LAST_RE: Lazy<Regex> = Lazy::new(|| {
    Regex::new(
        r"\b(repite(me)?(\s+eso|\s+lo\s+ultimo|\s+el\s+ultimo(\s+mensaje)?)?|que\s+dijiste|como\s+dijiste|vuelve\s+a\s+decir(lo)?|no\s+te\s+escuche|ultimo\s+mensaje)\b",
    )
    .expect("valid repeat regex")
});
static APPLY_STRATEGY_PIT_RE: Lazy<Regex> = Lazy::new(|| {
    Regex::new(
        r"\b(aplica(r)?\s+(la\s+)?estrategia(\s+optima)?|carga(r)?\s+(la\s+)?estrategia\s+en\s+box(es)?|prepara(r)?\s+(la\s+)?parada\s+segun\s+(la\s+)?estrategia)\b",
    )
    .expect("valid apply strategy pit regex")
});
static PREPARE_1_RE: Lazy<Regex> = Lazy::new(|| {
    Regex::new(
        r"\b(prepara|preparar|programa|programar|solicito|quiero|entra|entrar|vamos a)\b.*\b(parada|pit|boxes|box|repostaje|neumaticos)\b",
    )
    .expect("valid prepare1 regex")
});
static PREPARE_2_RE: Lazy<Regex> = Lazy::new(|| {
    Regex::new(
        r"\b(parada|pit|box|boxes)\b.*\b(con|pon|poner|cambia|cambiar|anade|mete|litros|gasolina|combustible|neumaticos|soft|medium|hard|blandos?|medios?|duros?|dry|secos?|slicks?|wet|lluvia|mojado)\b",
    )
    .expect("valid prepare2 regex")
});
static PREPARE_3_RE: Lazy<Regex> = Lazy::new(|| {
    Regex::new(
        r"\b(pon|ponme|cambia a|carga|mete|echame|anade)\b.*\b(\d+\s*(?:l|lt|lts|litro|litros|de\s+(?:gasolina|combustible))|neumaticos\s+(?:soft|medium|hard|blandos?|medios?|duros?|dry|secos?|wet|lluvia|mojado)|(?:blandos|medios|duros|secos|lluvia)\s+y\s+\d+)\b",
    )
    .expect("valid prepare3 regex")
});

static LITERS_EXPLICIT_RE: Lazy<Regex> = Lazy::new(|| {
    Regex::new(
        r"(\d+(?:[.,]\d+)?)\s*(?:l|lt|lts|litro|litros|de\s+gasolina|de\s+combustible)\b",
    )
    .unwrap()
});
static LITERS_VERB_RE: Lazy<Regex> = Lazy::new(|| {
    Regex::new(r"\b(?:con|pon|ponme|mete|anade|carga|y)\s+(\d{1,3}(?:[.,]\d+)?)\b").unwrap()
});
static TARGET_LAP_RE: Lazy<Regex> =
    Lazy::new(|| Regex::new(r"\b(?:vuelta|vueltas)\s+(\d+)\b").unwrap());
static COMPOUND_RE: Lazy<Regex> = Lazy::new(|| {
    Regex::new(
        r"\b(super ?soft|super ?blandos?|ultra ?soft|hyper ?soft|soft|blandos?|medium|medios?|hard|duros?|intermedios?|intermediate|inter|dry|secos?|slicks?|wet|lluvia|mojado)\b",
    )
    .unwrap()
});
static NO_TYRES_RE: Lazy<Regex> = Lazy::new(|| {
    Regex::new(
        r"\b(sin cambio de neumaticos|sin neumaticos|no cambies neumaticos|solo combustible|solo gasolina|solo repostaje)\b",
    )
    .unwrap()
});
static NO_FUEL_RE: Lazy<Regex> = Lazy::new(|| {
    Regex::new(
        r"\b(sin combustible|sin gasolina|sin repostaje|no repostes|solo neumaticos)\b",
    )
    .unwrap()
});
static REPAIR_RE: Lazy<Regex> =
    Lazy::new(|| Regex::new(r"\b(repara|reparar|reparacion|danos|carroceria|arregla)\b").unwrap());

static QUERY_RULES: Lazy<Vec<(IntentType, Regex)>> = Lazy::new(|| {
    vec![
        (
            IntentType::OptimalStrategyQuery,
            Regex::new(r"\b(mejor\s+estrategia|estrategia\s+optima|cual\s+es\s+la\s+(mejor\s+)?estrategia|compara(r)?\s+.*(paradas?|estrategias?)|con\s+que\s+estrategia\s+llego\s+antes|una\s+parada\s+o\s+dos|1\s+parada\s+o\s+2)\b").unwrap(),
        ),
        (
            IntentType::FuelSaveQuery,
            Regex::new(r"\b(cuanto\s+(tengo\s+que\s+|debo\s+)?ahorrar|ahorrar\s+(combustible|gasolina)|llego\s+ahorrando|puedo\s+llegar\s+(ahorrando|sin\s+parar)|objetivo\s+de\s+consumo|lift\s+and\s+coast|modo\s+ahorro)\b").unwrap(),
        ),
        (
            IntentType::TyreStintLifeQuery,
            Regex::new(r"\b(cuantas\s+vueltas\s+(aguantan|duran|me\s+quedan\s+de)\s+.*(gomas|neumaticos|ruedas)|que\s+rueda\s+(esta\s+)?(sufriendo|sufre|gasta|desgasta)\s+mas|rueda\s+limitante|cuando\s+llega\s+el\s+cliff|vida\s+(util\s+)?de\s+(las\s+)?(gomas|neumaticos))\b").unwrap(),
        ),
        (
            IntentType::PitPlanStatus,
            Regex::new(r"\b(cual es|como va|estado de)\b.*\b(parada|pit|plan)\b").unwrap(),
        ),
        (
            IntentType::PitRecommendation,
            Regex::new(r"\b((cuando|en que vueltas?)\b.*\b(box|boxes|entro|entrar|parar|parada|pit)|(recomiendas|recomienda)\b.*\b(box|boxes|parar|parada|entrar)|ventana de parada|pit window)\b").unwrap(),
        ),
        (
            IntentType::ActiveSetupStatus,
            Regex::new(r"\b(que\s+(setup|reglaje)\b|cuanto\s+vale\s+(el|este)\s+setup|estado\s+del\s+setup|setup\s+(activo|actual|cargado))\b").unwrap(),
        ),
        (
            IntentType::TrackBenchmarkStatus,
            Regex::new(r"\b(mejor\s+teorico|vueltas?\s+teoricas?|teorico|mi\s+record|record\s+personal|potencial(\s+de\s+mejora)?|cuanto\s+potencial(\s+tengo)?|cuanto\s+puedo\s+(mejorar|bajar))\b").unwrap(),
        ),
        (
            IntentType::SegmentTimeLoss,
            Regex::new(r"\b((en que|que|cual)\s+(segmento|sector|tramo).*p(?:i)?erd\w*|peor\s+(segmento|sector|tramo)|(segmento|sector|tramo)\s+(donde|en\s+el\s+que)\s+(?:estoy\s+)?p(?:i)?erd\w*|donde\s+pierdo\s+mas\s+por\s+(segmentos?|sectores?))\b").unwrap(),
        ),
        (
            IntentType::CornerTimeLoss,
            Regex::new(r"\b((en que|que|cual)\s+curva.*p(?:i)?erd\w*|donde\s+(estoy\s+)?perdiendo(\s+mas)?\s+tiempo|donde\s+pierdo(\s+mas)?\s+tiempo|curva\s+(donde|en\s+la\s+que)\s+(?:estoy\s+)?p(?:i)?erd\w*|frenada.*p(?:i)?erd\w*)\b").unwrap(),
        ),
        (
            IntentType::GapStatus,
            Regex::new(r"\b((diferencia|gap|distancia|intervalo|ventaja)\b.*\b(primero|lider|punta|adelante|delante|atras|detras|segundo)|a cuanto (esta|estoy|viene)\b.*\b(primero|lider|adelante|atras))\b").unwrap(),
        ),
        (
            IntentType::SessionRemaining,
            Regex::new(r"\b(cuanto\s+(tiempo\s+)?(falta|queda)\b.*\b(final|terminar|acabar|carrera|sesion)|tiempo\s+restante|cuantas\s+vueltas\s+faltan(\s+para\s+(el\s+final|terminar))?|cuanto\s+falta\s+de\s+(carrera|sesion)|cuanto\s+queda\s+de\s+(carrera|sesion)|cuanto\s+tiempo\s+queda)\b").unwrap(),
        ),
        (
            IntentType::LapsRemaining,
            Regex::new(r"\b(cuantas vueltas|vueltas de autonomia|autonomia|cuanto alcanzo|cuanto me dura|(vueltas|laps)\b.*\b(puedo hacer|quedan|restantes|tengo|combustible|gasolina))\b").unwrap(),
        ),
        (
            IntentType::FuelRemaining,
            Regex::new(r"\b(cuanto combustible|combustible|gasolina|fuel|consumo|cuantos litros|nivel de tanque|deposito)\b").unwrap(),
        ),
        (
            IntentType::TyrePressuresStatus,
            Regex::new(r"\b(como\s+estan\s+las\s+presiones|dime\s+las\s+presiones|presiones(\s+de\s+(neumaticos|gomas|ruedas))?|presion\s+de\s+(neumaticos|gomas|ruedas)|psi)\b").unwrap(),
        ),
        (
            IntentType::TrackConditionsStatus,
            Regex::new(r"\b(temperatura\s+de\s+(la\s+)?pista|como\s+esta\s+la\s+pista|condiciones\s+de\s+(la\s+)?pista|estado\s+de\s+(la\s+)?pista|grip|agarre(\s+de\s+pista)?|asfalto|temperatura\s+ambiente|como\s+esta\s+el\s+viento|viento\s+en\s+pista)\b").unwrap(),
        ),
        (
            IntentType::PaceAnalysis,
            Regex::new(r"\b(ritmo|consistencia|como voy de ritmo|como vengo de ritmo)\b").unwrap(),
        ),
        (
            IntentType::LapTimeStatus,
            Regex::new(r"\b(tiempo de (la )?vueltas?|vueltas? actual|ultima vuelta|mejor vueltas?|mejor tiempo|cuanto hice|crono)\b").unwrap(),
        ),
        (
            IntentType::CarLiveStatus,
            Regex::new(r"\b(velocidad|que tan rapido|a cuanto voy|marcha|revoluciones|rpm|motor)\b").unwrap(),
        ),
        (
            IntentType::PositionStatus,
            Regex::new(r"\b(posicion|en que lugar|que lugar|en que puesto|que puesto|puesto actual)\b").unwrap(),
        ),
        (
            IntentType::PaceAnalysis,
            Regex::new(r"\b(tiempos|delta|como voy|como vengo)\b").unwrap(),
        ),
        (
            IntentType::TyreStatus,
            Regex::new(r"\b(neumaticos|gomas|desgaste|temperatura|temperaturas|compuesto)\b").unwrap(),
        ),
        (
            IntentType::SessionSummary,
            Regex::new(r"\b(resumen|estado|informe|status|como va todo|reporte)\b").unwrap(),
        ),
    ]
});

type FuzzyPrototype = (MessageCategory, IntentType, f32, &'static [(&'static str, f32)]);

static FUZZY_PROTOTYPES: &[FuzzyPrototype] = &[
    (
        MessageCategory::Command,
        IntentType::CancelPitStop,
        0.84,
        &[("cancela", 2.5), ("parada", 1.0)],
    ),
    (
        MessageCategory::Command,
        IntentType::ConfirmPitStop,
        0.86,
        &[("confirmo", 2.5)],
    ),
    (
        MessageCategory::Command,
        IntentType::RadioSilenceCommand,
        0.80,
        &[("silencio", 2.6), ("radio", 1.2)],
    ),
    (
        MessageCategory::Command,
        IntentType::RepeatLastMessage,
        0.80,
        &[("repite", 2.4), ("mensaje", 1.2)],
    ),
    (
        MessageCategory::Command,
        IntentType::ApplyStrategyPitCommand,
        0.79,
        &[("aplica", 2.0), ("estrategia", 2.4)],
    ),
    (
        MessageCategory::Query,
        IntentType::OptimalStrategyQuery,
        0.78,
        &[("mejor", 1.5), ("estrategia", 2.5)],
    ),
    (
        MessageCategory::Query,
        IntentType::FuelSaveQuery,
        0.78,
        &[("ahorrar", 2.4), ("combustible", 1.6)],
    ),
    (
        MessageCategory::Query,
        IntentType::TyreStintLifeQuery,
        0.78,
        &[("aguantan", 2.3), ("gomas", 1.8)],
    ),
    (
        MessageCategory::Command,
        IntentType::PreparePitStop,
        0.77,
        &[("prepara", 1.4), ("parada", 2.2)],
    ),
    (
        MessageCategory::Command,
        IntentType::ApplyStrategyPitCommand,
        0.79,
        &[("aplica", 2.0), ("estrategia", 2.4)],
    ),
    (
        MessageCategory::Query,
        IntentType::OptimalStrategyQuery,
        0.78,
        &[("mejor", 1.5), ("estrategia", 2.5)],
    ),
    (
        MessageCategory::Query,
        IntentType::FuelSaveQuery,
        0.78,
        &[("ahorrar", 2.4), ("combustible", 1.6)],
    ),
    (
        MessageCategory::Query,
        IntentType::TyreStintLifeQuery,
        0.78,
        &[("aguantan", 2.3), ("gomas", 1.8)],
    ),
    (
        MessageCategory::Command,
        IntentType::PreparePitStop,
        0.78,
        &[("parada", 2.2), ("litros", 1.5)],
    ),
    (
        MessageCategory::Query,
        IntentType::SegmentTimeLoss,
        0.76,
        &[("segmento", 2.4), ("pierdo", 1.6)],
    ),
    (
        MessageCategory::Query,
        IntentType::CornerTimeLoss,
        0.75,
        &[("curva", 2.4), ("pierdo", 1.6), ("tiempo", 1.0)],
    ),
    (
        MessageCategory::Query,
        IntentType::TrackBenchmarkStatus,
        0.77,
        &[("mejor", 1.4), ("teorico", 2.4)],
    ),
    (
        MessageCategory::Query,
        IntentType::TyrePressuresStatus,
        0.78,
        &[("presiones", 2.6)],
    ),
    (
        MessageCategory::Query,
        IntentType::TrackConditionsStatus,
        0.77,
        &[("pista", 2.0), ("grip", 2.2)],
    ),
    (
        MessageCategory::Query,
        IntentType::GapStatus,
        0.76,
        &[("diferencia", 2.2), ("primero", 1.8)],
    ),
    (
        MessageCategory::Query,
        IntentType::GapStatus,
        0.76,
        &[("diferencia", 2.2), ("lider", 1.8)],
    ),
    (
        MessageCategory::Query,
        IntentType::SessionRemaining,
        0.76,
        &[("cuanto", 1.2), ("falta", 2.0), ("carrera", 2.0)],
    ),
    (
        MessageCategory::Query,
        IntentType::SessionRemaining,
        0.76,
        &[("tiempo", 2.0), ("queda", 2.0)],
    ),
    (
        MessageCategory::Query,
        IntentType::FuelRemaining,
        0.75,
        &[("combustible", 2.5), ("queda", 0.8)],
    ),
    (
        MessageCategory::Query,
        IntentType::FuelRemaining,
        0.75,
        &[("gasolina", 2.5), ("queda", 0.8)],
    ),
    (
        MessageCategory::Query,
        IntentType::LapsRemaining,
        0.76,
        &[("cuantas", 1.4), ("vueltas", 2.2), ("puedo", 1.0)],
    ),
    (
        MessageCategory::Query,
        IntentType::LapsRemaining,
        0.78,
        &[("autonomia", 2.5)],
    ),
    (
        MessageCategory::Query,
        IntentType::PitRecommendation,
        0.76,
        &[("cuando", 1.5), ("boxes", 2.3)],
    ),
    (
        MessageCategory::Query,
        IntentType::TyreStatus,
        0.76,
        &[("neumaticos", 2.4)],
    ),
    (
        MessageCategory::Query,
        IntentType::PositionStatus,
        0.76,
        &[("posicion", 2.4)],
    ),
    (
        MessageCategory::Query,
        IntentType::PaceAnalysis,
        0.76,
        &[("ritmo", 2.4)],
    ),
    (
        MessageCategory::Query,
        IntentType::CarLiveStatus,
        0.76,
        &[("velocidad", 2.4)],
    ),
    (
        MessageCategory::Query,
        IntentType::LapTimeStatus,
        0.77,
        &[("mejor", 1.8), ("vueltas", 2.0)],
    ),
];

pub fn normalize_spanish(text: &str) -> String {
    normalize_spanish_phonetic(text)
}

fn canonical_compound(alias: &str) -> String {
    match alias {
        "supersoft" | "super soft" | "superblando" | "superblandos" | "super blando"
        | "super blandos" => "SuperSoft".to_string(),
        "ultrasoft" | "ultra soft" => "UltraSoft".to_string(),
        "hypersoft" | "hyper soft" => "HyperSoft".to_string(),
        "soft" | "blando" | "blandos" => "Soft".to_string(),
        "medium" | "medio" | "medios" => "Medium".to_string(),
        "hard" | "duro" | "duros" => "Hard".to_string(),
        "intermedio" | "intermedios" | "intermediate" | "inter" => "Intermediate".to_string(),
        "dry" | "seco" | "secos" | "slick" | "slicks" => "Dry".to_string(),
        "wet" | "lluvia" | "mojado" => "Wet".to_string(),
        other => other.to_string(),
    }
}

fn extract_pit_params(normalized: &str) -> PitParameters {
    let mut params = PitParameters::default();
    if let Some(m) = COMPOUND_RE.find(normalized) {
        params.compound = Some(canonical_compound(m.as_str()));
    }
    if let Some(cap) = TARGET_LAP_RE.captures(normalized) {
        if let Some(num) = cap.get(1) {
            params.target_lap = num.as_str().parse::<i32>().ok();
        }
    }
    if let Some(cap) = LITERS_EXPLICIT_RE.captures(normalized) {
        if let Some(num) = cap.get(1) {
            if let Ok(val) = num.as_str().replace(',', ".").parse::<f32>() {
                params.fuel_to_add_liters = Some(val);
            }
        }
    } else if let Some(cap) = LITERS_VERB_RE.captures(normalized) {
        if let Some(num) = cap.get(1) {
            if let Ok(val) = num.as_str().replace(',', ".").parse::<f32>() {
                let is_same_as_lap = params
                    .target_lap
                    .is_some_and(|lap| (val - lap as f32).abs() < 0.01);
                if !is_same_as_lap && (1.0..=150.0).contains(&val) {
                    params.fuel_to_add_liters = Some(val);
                }
            }
        }
    }

    if NO_TYRES_RE.is_match(normalized) {
        params.change_tyres = Some(false);
    }
    if NO_FUEL_RE.is_match(normalized) {
        params.refuel = Some(false);
    }
    params.repair_bodywork = REPAIR_RE.is_match(normalized);
    params
}

fn resolve_short_followup(
    normalized: &str,
    last_topic: Option<ConversationTopic>,
) -> Option<IntentType> {
    let trimmed = normalized.trim();
    if !(trimmed.starts_with("y ") || trimmed.starts_with("que tal ") || trimmed.split_whitespace().count() <= 4) {
        return None;
    }

    if trimmed.contains("presion") || trimmed.contains("psi") {
        return Some(IntentType::TyrePressuresStatus);
    }
    if trimmed.contains("pista") || trimmed.contains("grip") || trimmed.contains("agarre") {
        return Some(IntentType::TrackConditionsStatus);
    }
    if trimmed.contains("segmento") || trimmed.contains("sector") {
        return Some(IntentType::SegmentTimeLoss);
    }
    if trimmed.contains("teorico") || trimmed.contains("potencial") {
        return Some(IntentType::TrackBenchmarkStatus);
    }
    if trimmed.contains("estrategia") {
        return Some(IntentType::OptimalStrategyQuery);
    }
    if trimmed.contains("ahorr") {
        return Some(IntentType::FuelSaveQuery);
    }
    if trimmed == "y cuantas vueltas" || trimmed == "cuantas vueltas" {
        return match last_topic {
            Some(ConversationTopic::Position) => Some(IntentType::SessionRemaining),
            _ => Some(IntentType::LapsRemaining),
        };
    }
    if (trimmed == "y atras" || trimmed == "y adelante" || trimmed == "y el lider")
        && last_topic == Some(ConversationTopic::Position)
    {
        return Some(IntentType::GapStatus);
    }
    None
}

fn match_fuzzy_prototype(normalized: &str) -> Option<(MessageCategory, IntentType, f32)> {
    let tokens: Vec<&str> = normalized.split_whitespace().collect();
    if tokens.is_empty() {
        return None;
    }

    let mut best: Option<(MessageCategory, IntentType, f32)> = None;
    for &(cat, intent, min_threshold, kws) in FUZZY_PROTOTYPES {
        let score = score_intent_keywords(&tokens, kws);
        if score >= min_threshold && best.is_none_or(|(_, _, prev)| score > prev) {
            best = Some((cat, intent, score));
        }
    }
    best
}

pub fn parse_driver_message(raw_text: &str) -> ParsedIntent {
    parse_driver_message_with_context(raw_text, None)
}

pub fn parse_driver_message_with_context(
    raw_text: &str,
    last_topic: Option<ConversationTopic>,
) -> ParsedIntent {
    let cleaned = raw_text.trim().to_string();
    if cleaned.is_empty() {
        return ParsedIntent {
            category: MessageCategory::Query,
            intent_type: IntentType::Unknown,
            pit_params: PitParameters::default(),
            silence_laps: None,
            raw_text: cleaned,
            normalized_text: String::new(),
            confidence: 0.0,
            match_method: "empty",
        };
    }

    let normalized = normalize_spanish(&cleaned);

    // Stage 1: Exact / Phonetic-Canonicalized Deterministic Commands
    if RADIO_RESUME_RE.is_match(&normalized) {
        return ParsedIntent {
            category: MessageCategory::Command,
            intent_type: IntentType::RadioResumeCommand,
            pit_params: PitParameters::default(),
            silence_laps: None,
            raw_text: cleaned,
            normalized_text: normalized,
            confidence: 1.0,
            match_method: "exact",
        };
    }
    if RADIO_SILENCE_RE.is_match(&normalized) {
        let silence_laps = SILENCE_LAPS_RE
            .captures(&normalized)
            .and_then(|c| c.get(1))
            .and_then(|m| m.as_str().parse::<i32>().ok())
            .filter(|&v| (1..=50).contains(&v));
        return ParsedIntent {
            category: MessageCategory::Command,
            intent_type: IntentType::RadioSilenceCommand,
            pit_params: PitParameters::default(),
            silence_laps,
            raw_text: cleaned,
            normalized_text: normalized,
            confidence: 1.0,
            match_method: "exact",
        };
    }
    if REPEAT_LAST_RE.is_match(&normalized) {
        return ParsedIntent {
            category: MessageCategory::Command,
            intent_type: IntentType::RepeatLastMessage,
            pit_params: PitParameters::default(),
            silence_laps: None,
            raw_text: cleaned,
            normalized_text: normalized,
            confidence: 1.0,
            match_method: "exact",
        };
    }
    if CANCEL_RE.is_match(&normalized) {
        return ParsedIntent {
            category: MessageCategory::Command,
            intent_type: IntentType::CancelPitStop,
            pit_params: PitParameters::default(),
            silence_laps: None,
            raw_text: cleaned,
            normalized_text: normalized,
            confidence: 1.0,
            match_method: "exact",
        };
    }
    if CONFIRM_RE.is_match(&normalized) {
        return ParsedIntent {
            category: MessageCategory::Command,
            intent_type: IntentType::ConfirmPitStop,
            pit_params: PitParameters::default(),
            silence_laps: None,
            raw_text: cleaned,
            normalized_text: normalized,
            confidence: 1.0,
            match_method: "exact",
        };
    }
    if APPLY_STRATEGY_PIT_RE.is_match(&normalized) {
        return ParsedIntent {
            category: MessageCategory::Command,
            intent_type: IntentType::ApplyStrategyPitCommand,
            pit_params: PitParameters::default(),
            silence_laps: None,
            raw_text: cleaned,
            normalized_text: normalized,
            confidence: 1.0,
            match_method: "exact",
        };
    }
    if !INTERROGATIVE_PIT_RE.is_match(&normalized)
        && (PREPARE_1_RE.is_match(&normalized)
            || PREPARE_2_RE.is_match(&normalized)
            || PREPARE_3_RE.is_match(&normalized))
    {
        let pit_params = extract_pit_params(&normalized);
        return ParsedIntent {
            category: MessageCategory::Command,
            intent_type: IntentType::PreparePitStop,
            pit_params,
            silence_laps: None,
            raw_text: cleaned,
            normalized_text: normalized,
            confidence: 1.0,
            match_method: "exact",
        };
    }

    // Conversational short follow-ups ("¿Y las presiones?", "¿Y cuántas vueltas?")
    if let Some(followup_intent) = resolve_short_followup(&normalized, last_topic) {
        return ParsedIntent {
            category: MessageCategory::Query,
            intent_type: followup_intent,
            pit_params: PitParameters::default(),
            silence_laps: None,
            raw_text: cleaned,
            normalized_text: normalized,
            confidence: 0.96,
            match_method: "context_followup",
        };
    }

    for (intent_type, regex) in QUERY_RULES.iter() {
        if regex.is_match(&normalized) {
            return ParsedIntent {
                category: MessageCategory::Query,
                intent_type: *intent_type,
                pit_params: PitParameters::default(),
                silence_laps: None,
                raw_text: cleaned,
                normalized_text: normalized,
                confidence: 1.0,
                match_method: "exact",
            };
        }
    }

    // Stage 2: Fuzzy Phonetic Similarity Scorer for noisy cockpit transcripts
    if let Some((category, intent_type, score)) = match_fuzzy_prototype(&normalized) {
        let pit_params = if intent_type == IntentType::PreparePitStop {
            extract_pit_params(&normalized)
        } else {
            PitParameters::default()
        };
        let silence_laps = if intent_type == IntentType::RadioSilenceCommand {
            SILENCE_LAPS_RE
                .captures(&normalized)
                .and_then(|c| c.get(1))
                .and_then(|m| m.as_str().parse::<i32>().ok())
        } else {
            None
        };
        return ParsedIntent {
            category,
            intent_type,
            pit_params,
            silence_laps,
            raw_text: cleaned,
            normalized_text: normalized,
            confidence: score,
            match_method: "phonetic_fuzzy",
        };
    }

    ParsedIntent {
        category: MessageCategory::Query,
        intent_type: IntentType::Unknown,
        pit_params: PitParameters::default(),
        silence_laps: None,
        raw_text: cleaned,
        normalized_text: normalized,
        confidence: 0.0,
        match_method: "unknown",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn distinguishes_queries_and_commands() {
        let q1 = parse_driver_message("¿Cuánto combustible me queda?");
        assert_eq!(q1.category, MessageCategory::Query);
        assert_eq!(q1.intent_type, IntentType::FuelRemaining);

        let q2 = parse_driver_message("¿Cuántas vueltas puedo hacer?");
        assert_eq!(q2.intent_type, IntentType::LapsRemaining);

        let q3 = parse_driver_message("¿Cuándo recomiendas entrar a boxes?");
        assert_eq!(q3.intent_type, IntentType::PitRecommendation);

        let q4 = parse_driver_message("¿Cómo está mi ritmo respecto a las últimas vueltas?");
        assert_eq!(q4.intent_type, IntentType::PaceAnalysis);
    }

    #[test]
    fn resolves_new_technical_queries_short_memory_and_radio_silence() {
        assert_eq!(
            parse_driver_message("¿Cuál es mi Mejor Teórico y cuánto potencial tengo?").intent_type,
            IntentType::TrackBenchmarkStatus
        );
        assert_eq!(
            parse_driver_message("¿Cómo están las presiones?").intent_type,
            IntentType::TyrePressuresStatus
        );
        assert_eq!(
            parse_driver_message("¿Temperatura de pista y grip?").intent_type,
            IntentType::TrackConditionsStatus
        );
        assert_eq!(
            parse_driver_message("¿En qué segmento pierdo más?").intent_type,
            IntentType::SegmentTimeLoss
        );
        assert_eq!(
            parse_driver_message("Repíteme el último mensaje").intent_type,
            IntentType::RepeatLastMessage
        );

        let silence = parse_driver_message("Silencio en radio por dos vueltas");
        assert_eq!(silence.intent_type, IntentType::RadioSilenceCommand);
        assert_eq!(silence.silence_laps, Some(2));

        let resume = parse_driver_message("Reactiva la radio");
        assert_eq!(resume.intent_type, IntentType::RadioResumeCommand);

        // Conversational follow-up disambiguation using previous topic
        let f_press = parse_driver_message_with_context("¿Y las presiones?", Some(ConversationTopic::Tyres));
        assert_eq!(f_press.intent_type, IntentType::TyrePressuresStatus);

        let f_laps_fuel = parse_driver_message_with_context("¿Y cuántas vueltas?", Some(ConversationTopic::Fuel));
        assert_eq!(f_laps_fuel.intent_type, IntentType::LapsRemaining);

        let f_laps_pos = parse_driver_message_with_context("¿Y cuántas vueltas?", Some(ConversationTopic::Position));
        assert_eq!(f_laps_pos.intent_type, IntentType::SessionRemaining);

        assert_eq!(
            parse_driver_message("¿Cuál es la mejor estrategia?").intent_type,
            IntentType::OptimalStrategyQuery
        );
        assert_eq!(
            parse_driver_message("¿Cuánto tengo que ahorrar para no parar?").intent_type,
            IntentType::FuelSaveQuery
        );
        assert_eq!(
            parse_driver_message("¿Cuántas vueltas aguantan estas gomas?").intent_type,
            IntentType::TyreStintLifeQuery
        );
        assert_eq!(
            parse_driver_message("Aplica la estrategia óptima en boxes").intent_type,
            IntentType::ApplyStrategyPitCommand
        );
    }

    #[test]
    fn resolves_real_session_queries_and_phonetic_asr_corruptions() {
        assert_eq!(
            parse_driver_message("cual es mi posicion en pista").intent_type,
            IntentType::PositionStatus
        );
        assert_eq!(
            parse_driver_message("diferencia con el primero").intent_type,
            IntentType::GapStatus
        );
        assert_eq!(
            parse_driver_message("cuanto falta para el final de la carrera?").intent_type,
            IntentType::SessionRemaining
        );

        let noisy_pit = parse_driver_message("parada con 50 litros y neomaticos secos");
        assert_eq!(noisy_pit.intent_type, IntentType::PreparePitStop);
        assert_eq!(noisy_pit.pit_params.fuel_to_add_liters, Some(50.0));
        assert_eq!(noisy_pit.pit_params.compound.as_deref(), Some("Dry"));

        let implicit_liters = parse_driver_message("pon cincuenta de gasolina y blandos");
        assert_eq!(implicit_liters.intent_type, IntentType::PreparePitStop);
        assert_eq!(implicit_liters.pit_params.fuel_to_add_liters, Some(50.0));
        assert_eq!(implicit_liters.pit_params.compound.as_deref(), Some("Soft"));

        let distorted_fuel = parse_driver_message("kuanto komvustivle keda");
        assert_eq!(distorted_fuel.intent_type, IntentType::FuelRemaining);
        assert_eq!(distorted_fuel.match_method, "phonetic_fuzzy");
        assert!(distorted_fuel.confidence >= 0.75);

        let distorted_corner = parse_driver_message("en ke kurva pierdo mas tienpo");
        assert_eq!(distorted_corner.intent_type, IntentType::CornerTimeLoss);
    }

    #[test]
    fn extracts_pit_parameters_correctly() {
        let cmd = parse_driver_message(
            "Prepara una parada con neumáticos Soft y 20 litros para la vuelta 14",
        );
        assert_eq!(cmd.category, MessageCategory::Command);
        assert_eq!(cmd.intent_type, IntentType::PreparePitStop);
        assert_eq!(cmd.pit_params.compound.as_deref(), Some("Soft"));
        assert_eq!(cmd.pit_params.fuel_to_add_liters, Some(20.0));
        assert_eq!(cmd.pit_params.target_lap, Some(14));

        let fuel_only = parse_driver_message("Prepara parada solo combustible 35 litros");
        assert_eq!(fuel_only.pit_params.change_tyres, Some(false));
        assert_eq!(fuel_only.pit_params.fuel_to_add_liters, Some(35.0));

        assert_eq!(
            parse_driver_message("Confirmado").intent_type,
            IntentType::ConfirmPitStop
        );
        assert_eq!(
            parse_driver_message("Cancela la parada").intent_type,
            IntentType::CancelPitStop
        );

        let spoken_words = parse_driver_message(
            "Prepara una parada con neumáticos secos y treinta y cinco litros en la vuelta cuatro",
        );
        assert_eq!(spoken_words.intent_type, IntentType::PreparePitStop);
        assert_eq!(spoken_words.pit_params.compound.as_deref(), Some("Dry"));
        assert_eq!(spoken_words.pit_params.fuel_to_add_liters, Some(35.0));
        assert_eq!(spoken_words.pit_params.target_lap, Some(4));
    }

    #[test]
    fn detects_corner_time_loss_queries() {
        let queries = [
            "¿En qué curva pierdo más tiempo?",
            "¿Dónde estoy perdiendo tiempo?",
            "¿Dónde pierdo más tiempo?",
            "¿Cuál curva me hace perder más tiempo?",
            "¿Qué curva me hace perder más tiempo?",
            "¿En qué curva estoy perdiendo tiempo?",
            "dime la curva donde pierdo tiempo",
        ];
        for q in queries {
            let parsed = parse_driver_message(q);
            assert_eq!(parsed.category, MessageCategory::Query, "query: {q}");
            assert_eq!(parsed.intent_type, IntentType::CornerTimeLoss, "query: {q}");
            assert_eq!(parsed.intent_type.as_str(), "CORNER_TIME_LOSS");
        }
    }
}
