//! Fast deterministic Spanish intent parser distinguishing queries from commands.

use once_cell::sync::Lazy;
use regex::Regex;

use crate::core::models::MessageCategory;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IntentType {
    ConfirmPitStop,
    CancelPitStop,
    PreparePitStop,
    FuelRemaining,
    LapsRemaining,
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
}

static WS_RE: Lazy<Regex> = Lazy::new(|| Regex::new(r"\s+").expect("valid ws regex"));
static CONFIRM_RE: Lazy<Regex> = Lazy::new(|| {
    Regex::new(r"\b(confirmo|confirmado|confirmar|adelante|hazlo|dale|aprobado|si confirma|box confirmado)\b")
        .expect("valid confirm regex")
});
static CANCEL_RE: Lazy<Regex> = Lazy::new(|| {
    Regex::new(r"\b(cancela|cancelar|cancelado|aborta|abortar|anula|anular|olvida la parada|no entres)\b")
        .expect("valid cancel regex")
});
static PREPARE_1_RE: Lazy<Regex> = Lazy::new(|| {
    Regex::new(r"\b(prepara|preparar|programa|programar|solicito|quiero)\b.*\b(parada|pit|boxes|box|repostaje|neumaticos)\b")
        .expect("valid prepare1 regex")
});
static PREPARE_2_RE: Lazy<Regex> = Lazy::new(|| {
    Regex::new(r"\b(parada|pit stop|box|boxes)\b.*\b(con|pon|cambia|anade|mete|litros|soft|medium|hard|blando|medio|duro|dry|secos?|slicks?|wet|lluvia|mojado)\b")
        .expect("valid prepare2 regex")
});
static LITERS_RE: Lazy<Regex> =
    Lazy::new(|| Regex::new(r"(\d+(?:[.,]\d+)?)\s*(?:l|lt|lts|litro|litros)\b").unwrap());
static TARGET_LAP_RE: Lazy<Regex> =
    Lazy::new(|| Regex::new(r"\bvuelta\s+(\d+)\b").unwrap());
static COMPOUND_RE: Lazy<Regex> = Lazy::new(|| {
    Regex::new(r"\b(super ?soft|super ?blando|ultra ?soft|hyper ?soft|soft|blandos?|medium|medios?|hard|duros?|intermedios?|intermediate|inter|dry|secos?|slicks?|wet|lluvia|mojado)\b")
        .unwrap()
});
static NO_TYRES_RE: Lazy<Regex> = Lazy::new(|| {
    Regex::new(r"\b(sin cambio de neumaticos|sin neumaticos|no cambies neumaticos|no cambies gomas|solo combustible|solo gasolina|solo repostaje)\b")
        .unwrap()
});
static NO_FUEL_RE: Lazy<Regex> = Lazy::new(|| {
    Regex::new(r"\b(sin combustible|sin gasolina|sin repostaje|no repostes|solo neumaticos|solo gomas)\b")
        .unwrap()
});
static REPAIR_RE: Lazy<Regex> =
    Lazy::new(|| Regex::new(r"\b(repara|reparar|reparacion|danos|carroceria)\b").unwrap());

static QUERY_RULES: Lazy<Vec<(IntentType, Regex)>> = Lazy::new(|| {
    vec![
        (
            IntentType::PitPlanStatus,
            Regex::new(r"\b(cual es|como va|estado de)\b.*\b(parada|pit|plan)\b").unwrap(),
        ),
        (
            IntentType::PitRecommendation,
            Regex::new(r"\b((cuando|en que vuelta)\b.*\b(box|boxes|entro|entrar|parar|parada|pit)|(recomiendas|recomienda)\b.*\b(box|boxes|parar|parada|entrar)|ventana de parada|pit window)\b").unwrap(),
        ),
        (
            IntentType::LapsRemaining,
            Regex::new(r"\b(cuantas vueltas|vueltas de autonomia|autonomia|cuanto alcanzo|cuanto me dura|(vueltas|laps)\b.*\b(puedo hacer|quedan|restantes|tengo))\b").unwrap(),
        ),
        (
            IntentType::FuelRemaining,
            Regex::new(r"\b(cuanto combustible|combustible|gasolina|fuel|consumo|cuantos litros)\b").unwrap(),
        ),
        (
            IntentType::CornerTimeLoss,
            Regex::new(r"\b((en que|que|cual)\s+curva.*p(?:i)?erd\w*|donde\s+(estoy\s+)?perdiendo(\s+mas)?\s+tiempo|donde\s+pierdo(\s+mas)?\s+tiempo|curva\s+(donde|en\s+la\s+que)\s+(?:estoy\s+)?p(?:i)?erd\w*)\b").unwrap(),
        ),
        (
            IntentType::LapTimeStatus,
            Regex::new(r"\b(tiempo de (la )?vuelta|vuelta actual|ultima vuelta|mejor vuelta|mejor tiempo|cuanto llevo)\b").unwrap(),
        ),
        (
            IntentType::CarLiveStatus,
            Regex::new(r"\b(velocidad|que tan rapido|a cuanto voy|marcha|revoluciones|rpm|motor)\b").unwrap(),
        ),
        (
            IntentType::PositionStatus,
            Regex::new(r"\b(posicion|en que lugar|que lugar|en que puesto|que puesto)\b").unwrap(),
        ),
        (
            IntentType::PaceAnalysis,
            Regex::new(r"\b(ritmo|tiempos|ultima vuelta|mejor vuelta|delta|consistencia|como voy)\b").unwrap(),
        ),
        (
            IntentType::TyreStatus,
            Regex::new(r"\b(neumaticos|gomas|llantas|desgaste|temperatura|presion|compuesto)\b").unwrap(),
        ),
        (
            IntentType::SessionSummary,
            Regex::new(r"\b(resumen|estado|informe|status|como va todo)\b").unwrap(),
        ),
    ]
});

pub fn normalize_spanish(text: &str) -> String {
    let lower = text.to_lowercase();
    let mut out = String::with_capacity(lower.len());
    for ch in lower.chars() {
        let mapped = match ch {
            'á' | 'à' | 'ä' | 'â' => 'a',
            'é' | 'è' | 'ë' | 'ê' => 'e',
            'í' | 'ì' | 'ï' | 'î' => 'i',
            'ó' | 'ò' | 'ö' | 'ô' => 'o',
            'ú' | 'ù' | 'ü' | 'û' => 'u',
            'ñ' => 'n',
            _ => ch,
        };
        out.push(mapped);
    }
    let collapsed = WS_RE.replace_all(out.trim(), " ").into_owned();
    normalize_spanish_number_words(&collapsed)
}

fn spanish_tens_value(word: &str) -> Option<u32> {
    match word {
        "treinta" => Some(30),
        "cuarenta" => Some(40),
        "cincuenta" => Some(50),
        "sesenta" => Some(60),
        "setenta" => Some(70),
        "ochenta" => Some(80),
        "noventa" => Some(90),
        _ => None,
    }
}

fn spanish_unit_value(word: &str) -> Option<u32> {
    match word {
        "uno" | "un" | "una" => Some(1),
        "dos" => Some(2),
        "tres" => Some(3),
        "cuatro" => Some(4),
        "cinco" => Some(5),
        "seis" => Some(6),
        "siete" => Some(7),
        "ocho" => Some(8),
        "nueve" => Some(9),
        _ => None,
    }
}

fn spanish_single_number_value(word: &str) -> Option<u32> {
    if let Some(u) = spanish_unit_value(word) {
        return Some(u);
    }
    if let Some(t) = spanish_tens_value(word) {
        return Some(t);
    }
    match word {
        "cero" => Some(0),
        "diez" => Some(10),
        "once" => Some(11),
        "doce" => Some(12),
        "trece" => Some(13),
        "catorce" => Some(14),
        "quince" => Some(15),
        "dieciseis" => Some(16),
        "diecisiete" => Some(17),
        "dieciocho" => Some(18),
        "diecinueve" => Some(19),
        "veinte" => Some(20),
        "veintiuno" | "veintiun" => Some(21),
        "veintidos" => Some(22),
        "veintitres" => Some(23),
        "veinticuatro" => Some(24),
        "veinticinco" => Some(25),
        "veintiseis" => Some(26),
        "veintisiete" => Some(27),
        "veintiocho" => Some(28),
        "veintinueve" => Some(29),
        "cien" | "ciento" => Some(100),
        _ => None,
    }
}

/// Converts spoken Spanish numbers (e.g. `"veinte"`, `"treinta y cinco"`) to digits so Whisper
/// transcripts like `"prepara parada con lluvia y veinte litros"` parse cleanly.
fn normalize_spanish_number_words(input: &str) -> String {
    let tokens: Vec<&str> = input.split(' ').collect();
    let mut out: Vec<String> = Vec::with_capacity(tokens.len());
    let mut idx = 0;
    while idx < tokens.len() {
        let clean = tokens[idx].trim_matches(|c: char| !c.is_ascii_alphanumeric());
        // Compound tens: "treinta y cinco" -> "35"
        if idx + 2 < tokens.len() && tokens[idx + 1] == "y" {
            let clean_unit = tokens[idx + 2].trim_matches(|c: char| !c.is_ascii_alphanumeric());
            if let (Some(tens), Some(unit)) =
                (spanish_tens_value(clean), spanish_unit_value(clean_unit))
            {
                let suffix: String = tokens[idx + 2]
                    .chars()
                    .skip_while(|c| c.is_ascii_alphanumeric())
                    .collect();
                out.push(format!("{}{suffix}", tens + unit));
                idx += 3;
                continue;
            }
        }
        // Single number word (avoid turning indefinite article "una parada" into "1 parada"
        // unless followed by litro/litros/vuelta/vueltas).
        let next_clean = tokens
            .get(idx + 1)
            .map(|t| t.trim_matches(|c: char| !c.is_ascii_alphanumeric()))
            .unwrap_or("");
        let is_indefinite_article = matches!(clean, "un" | "una")
            && !matches!(next_clean, "litro" | "litros" | "vuelta" | "vueltas");
        if !is_indefinite_article {
            if let Some(val) = spanish_single_number_value(clean) {
                let suffix: String = tokens[idx]
                    .chars()
                    .skip_while(|c| c.is_ascii_alphanumeric())
                    .collect();
                out.push(format!("{val}{suffix}"));
                idx += 1;
                continue;
            }
        }
        out.push(tokens[idx].to_string());
        idx += 1;
    }
    out.join(" ")
}

fn canonical_compound(alias: &str) -> String {
    match alias {
        "supersoft" | "super soft" | "superblando" | "super blando" => "SuperSoft".to_string(),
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
    if let Some(cap) = LITERS_RE.captures(normalized) {
        if let Some(num) = cap.get(1) {
            if let Ok(val) = num.as_str().replace(',', ".").parse::<f32>() {
                params.fuel_to_add_liters = Some(val);
            }
        }
    }
    if let Some(cap) = TARGET_LAP_RE.captures(normalized) {
        if let Some(num) = cap.get(1) {
            params.target_lap = num.as_str().parse::<i32>().ok();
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

pub fn parse_driver_message(raw_text: &str) -> ParsedIntent {
    let cleaned = raw_text.trim().to_string();
    if cleaned.is_empty() {
        return ParsedIntent {
            category: MessageCategory::Query,
            intent_type: IntentType::Unknown,
            pit_params: PitParameters::default(),
            raw_text: cleaned,
        };
    }

    let normalized = normalize_spanish(&cleaned);

    if CANCEL_RE.is_match(&normalized) {
        return ParsedIntent {
            category: MessageCategory::Command,
            intent_type: IntentType::CancelPitStop,
            pit_params: PitParameters::default(),
            raw_text: cleaned,
        };
    }
    if CONFIRM_RE.is_match(&normalized) {
        return ParsedIntent {
            category: MessageCategory::Command,
            intent_type: IntentType::ConfirmPitStop,
            pit_params: PitParameters::default(),
            raw_text: cleaned,
        };
    }
    if PREPARE_1_RE.is_match(&normalized) || PREPARE_2_RE.is_match(&normalized) {
        return ParsedIntent {
            category: MessageCategory::Command,
            intent_type: IntentType::PreparePitStop,
            pit_params: extract_pit_params(&normalized),
            raw_text: cleaned,
        };
    }
    for (intent_type, regex) in QUERY_RULES.iter() {
        if regex.is_match(&normalized) {
            return ParsedIntent {
                category: MessageCategory::Query,
                intent_type: *intent_type,
                pit_params: PitParameters::default(),
                raw_text: cleaned,
            };
        }
    }

    ParsedIntent {
        category: MessageCategory::Query,
        intent_type: IntentType::Unknown,
        pit_params: PitParameters::default(),
        raw_text: cleaned,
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
    fn detects_live_car_position_and_lap_time_queries() {
        assert_eq!(
            parse_driver_message("¿A qué velocidad voy?").intent_type,
            IntentType::CarLiveStatus
        );
        assert_eq!(
            parse_driver_message("en qué marcha voy").intent_type,
            IntentType::CarLiveStatus
        );
        assert_eq!(
            parse_driver_message("¿En qué posición voy?").intent_type,
            IntentType::PositionStatus
        );
        assert_eq!(
            parse_driver_message("¿Cuál es mi mejor vuelta?").intent_type,
            IntentType::LapTimeStatus
        );
        assert_eq!(
            parse_driver_message("dame un resumen").intent_type,
            IntentType::SessionSummary
        );
    }

    #[test]
    fn extracts_pit_parameters_correctly() {
        let cmd =
            parse_driver_message("Prepara una parada con neumáticos Soft y 20 litros para la vuelta 14");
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
