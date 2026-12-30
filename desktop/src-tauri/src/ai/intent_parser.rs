//! Hybrid Spanish race-radio intent parser combining deterministic patterns,
//! phonetic canonicalization, flexible pit-stop extraction, and fuzzy keyword scoring.

use once_cell::sync::Lazy;
use regex::Regex;

use crate::ai::phonetic_normalizer::{normalize_spanish_phonetic, score_intent_keywords};
use crate::core::models::MessageCategory;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IntentType {
    ConfirmPitStop,
    CancelPitStop,
    PreparePitStop,
    FuelRemaining,
    LapsRemaining,
    SessionRemaining,
    GapStatus,
    PitRecommendation,
    PaceAnalysis,
    TyreStatus,
    PitPlanStatus,
    SessionSummary,
    CarLiveStatus,
    PositionStatus,
    LapTimeStatus,
    CornerTimeLoss,
    Unknown,
}

impl IntentType {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::ConfirmPitStop => "CONFIRM_PIT_STOP",
            Self::CancelPitStop => "CANCEL_PIT_STOP",
            Self::PreparePitStop => "PREPARE_PIT_STOP",
            Self::FuelRemaining => "FUEL_REMAINING",
            Self::LapsRemaining => "LAPS_REMAINING",
            Self::SessionRemaining => "SESSION_REMAINING",
            Self::GapStatus => "GAP_STATUS",
            Self::PitRecommendation => "PIT_RECOMMENDATION",
            Self::PaceAnalysis => "PACE_ANALYSIS",
            Self::TyreStatus => "TYRE_STATUS",
            Self::PitPlanStatus => "PIT_PLAN_STATUS",
            Self::SessionSummary => "SESSION_SUMMARY",
            Self::CarLiveStatus => "CAR_LIVE_STATUS",
            Self::PositionStatus => "POSITION_STATUS",
            Self::LapTimeStatus => "LAP_TIME_STATUS",
            Self::CornerTimeLoss => "CORNER_TIME_LOSS",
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
            IntentType::PitPlanStatus,
            Regex::new(r"\b(cual es|como va|estado de)\b.*\b(parada|pit|plan)\b").unwrap(),
        ),
        (
            IntentType::PitRecommendation,
            Regex::new(r"\b((cuando|en que vueltas?)\b.*\b(box|boxes|entro|entrar|parar|parada|pit)|(recomiendas|recomienda)\b.*\b(box|boxes|parar|parada|entrar)|ventana de parada|pit window)\b").unwrap(),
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
            Regex::new(r"\b(neumaticos|desgaste|temperatura|temperaturas|presion|presiones|compuesto)\b").unwrap(),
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
        IntentType::PreparePitStop,
        0.77,
        &[("prepara", 1.4), ("parada", 2.2)],
    ),
    (
        MessageCategory::Command,
        IntentType::PreparePitStop,
        0.78,
        &[("parada", 2.2), ("litros", 1.5)],
    ),
    (
        MessageCategory::Query,
        IntentType::CornerTimeLoss,
        0.75,
        &[("curva", 2.4), ("pierdo", 1.6), ("tiempo", 1.0)],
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
    let cleaned = raw_text.trim().to_string();
    if cleaned.is_empty() {
        return ParsedIntent {
            category: MessageCategory::Query,
            intent_type: IntentType::Unknown,
            pit_params: PitParameters::default(),
            raw_text: cleaned,
            normalized_text: String::new(),
            confidence: 0.0,
            match_method: "empty",
        };
    }

    let normalized = normalize_spanish(&cleaned);

    // Stage 1: Exact / Phonetic-Canonicalized Deterministic Rules
    if CANCEL_RE.is_match(&normalized) {
        return ParsedIntent {
            category: MessageCategory::Command,
            intent_type: IntentType::CancelPitStop,
            pit_params: PitParameters::default(),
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
            raw_text: cleaned,
            normalized_text: normalized,
            confidence: 1.0,
            match_method: "exact",
        };
    }
    for (intent_type, regex) in QUERY_RULES.iter() {
        if regex.is_match(&normalized) {
            return ParsedIntent {
                category: MessageCategory::Query,
                intent_type: *intent_type,
                pit_params: PitParameters::default(),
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
        return ParsedIntent {
            category,
            intent_type,
            pit_params,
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
    fn resolves_real_session_queries_and_phonetic_asr_corruptions() {
        // Exact queries observed in user's live fda_sessions.db logs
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

        // Implicit liters ("pon cincuenta de gasolina y blandos")
        let implicit_liters = parse_driver_message("pon cincuenta de gasolina y blandos");
        assert_eq!(implicit_liters.intent_type, IntentType::PreparePitStop);
        assert_eq!(implicit_liters.pit_params.fuel_to_add_liters, Some(50.0));
        assert_eq!(implicit_liters.pit_params.compound.as_deref(), Some("Soft"));

        // Severe phonetic corruption handled by Stage 2 fuzzy phonetic matcher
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
