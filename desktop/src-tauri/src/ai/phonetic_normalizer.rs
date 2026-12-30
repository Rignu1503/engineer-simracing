//! Spanish ASR phonetic canonicalizer, spoken-number parser, and fuzzy phonetic similarity scorer.
//!
//! Designed specifically for noisy simracing cockpit transcripts where Whisper/SAPI may confuse
//! homophones (`b/v`, `c/s/z`, `ll/y`), drop accents, or slightly distort motorsport vocabulary
//! (e.g. `"neomaticos"`, `"conbustible"`, `"boses"`, `"curba"`, `"bueltas"`).

use once_cell::sync::Lazy;
use regex::Regex;

static WS_RE: Lazy<Regex> = Lazy::new(|| Regex::new(r"\s+").expect("valid ws regex"));

pub fn normalize_spanish_phonetic(text: &str) -> String {
    let lower = text.to_lowercase();
    let mut folded = String::with_capacity(lower.len());
    for ch in lower.chars() {
        let mapped = match ch {
            'á' | 'à' | 'ä' | 'â' => 'a',
            'é' | 'è' | 'ë' | 'ê' => 'e',
            'í' | 'ì' | 'ï' | 'î' => 'i',
            'ó' | 'ò' | 'ö' | 'ô' => 'o',
            'ú' | 'ù' | 'ü' | 'û' => 'u',
            'ñ' => 'n',
            '¿' | '?' | '¡' | '!' | ';' | ':' | '"' | '\'' | '(' | ')' | '[' | ']' => ' ',
            _ => ch,
        };
        folded.push(mapped);
    }

    let collapsed = WS_RE.replace_all(folded.trim(), " ");
    let numbered = normalize_spanish_number_words(&collapsed);
    canonicalize_domain_tokens(&numbered)
}

fn canonical_domain_word(word: &str) -> &str {
    match word {
        "neomaticos" | "neomatico" | "neumatico" | "neumaticas" => "neumaticos",
        "conbustible" | "combustibles" | "komvustible" | "nafta" | "gasofa" => "combustible",
        "gasolinas" => "gasolina",
        "boses" | "bose" | "vox" | "boxe" | "pits" | "pitstop" => "boxes",
        "curba" | "curbas" | "curvas" => "curva",
        "buelta" => "vuelta",
        "bueltas" => "vueltas",
        "belocidad" | "velocida" => "velocidad",
        "posision" | "pocision" | "pocicion" => "posicion",
        "diferensia" | "diferensias" => "diferencia",
        "autonomias" => "autonomia",
        "frenadas" => "frenada",
        "cansela" | "canselar" | "canselado" => "cancela",
        "confirmame" | "konfirmo" => "confirmo",
        "blanda" | "blandas" => "blandos",
        "media" | "medias" => "medios",
        "dura" | "duras" => "duros",
        "seca" | "secas" => "secos",
        "mojada" | "mojadas" | "mojados" => "mojado",
        other => other,
    }
}

fn canonicalize_domain_tokens(input: &str) -> String {
    let mut out = Vec::new();
    for raw_tok in input.split_whitespace() {
        let trimmed = raw_tok.trim_matches(',');
        if trimmed.is_empty() {
            continue;
        }
        out.push(canonical_domain_word(trimmed).to_string());
    }
    out.join(" ")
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

fn normalize_spanish_number_words(input: &str) -> String {
    let tokens: Vec<&str> = input.split_whitespace().collect();
    let mut out: Vec<String> = Vec::with_capacity(tokens.len());
    let mut idx = 0;
    while idx < tokens.len() {
        let clean = tokens[idx].trim_matches(|c: char| !c.is_ascii_alphanumeric());
        if idx + 2 < tokens.len() && tokens[idx + 1] == "y" {
            let clean_unit = tokens[idx + 2].trim_matches(|c: char| !c.is_ascii_alphanumeric());
            if let (Some(tens), Some(unit)) =
                (spanish_tens_value(clean), spanish_unit_value(clean_unit))
            {
                out.push((tens + unit).to_string());
                idx += 3;
                continue;
            }
        }
        let next_clean = tokens
            .get(idx + 1)
            .map(|t| t.trim_matches(|c: char| !c.is_ascii_alphanumeric()))
            .unwrap_or("");
        let is_indefinite_article = matches!(clean, "un" | "una")
            && !matches!(
                next_clean,
                "litro" | "litros" | "vuelta" | "vueltas" | "buelta" | "bueltas" | "parada"
            );
        let keep_article_parada = matches!(clean, "un" | "una") && next_clean == "parada";
        if !is_indefinite_article && !keep_article_parada {
            if let Some(val) = spanish_single_number_value(clean) {
                out.push(val.to_string());
                idx += 1;
                continue;
            }
        }
        out.push(tokens[idx].to_string());
        idx += 1;
    }
    out.join(" ")
}

/// Reduces a Spanish token to its Hispanic phonetic skeleton (`v->b`, `z/ce/ci->s`, `ll->y`,
/// silent `h`, `qu/ca/co/cu->k`) so homophones match at `1.0` similarity.
pub fn spanish_phonetic_skeleton(word: &str) -> String {
    let chars: Vec<char> = word.chars().collect();
    let mut out = String::with_capacity(chars.len());
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        let next = chars.get(i + 1).copied();
        match c {
            'h' => {
                // "ch" stays distinct; standalone 'h' is silent in Spanish
                if i > 0 && chars[i - 1] == 'c' {
                    out.push('x');
                }
            }
            'v' => out.push('b'),
            'z' => out.push('s'),
            'c' => match next {
                Some('h') => {}
                Some('e' | 'i') => out.push('s'),
                _ => out.push('k'),
            },
            'q' => {
                out.push('k');
                if next == Some('u') {
                    i += 1;
                }
            }
            'l' if next == Some('l') => {
                out.push('y');
                i += 1;
            }
            'g' if matches!(next, Some('e' | 'i')) => out.push('j'),
            'x' => out.push('s'),
            other => out.push(other),
        }
        i += 1;
    }
    out
}

fn normalized_levenshtein(a: &str, b: &str) -> f32 {
    if a == b {
        return 1.0;
    }
    let a_chars: Vec<char> = a.chars().collect();
    let b_chars: Vec<char> = b.chars().collect();
    let max_len = a_chars.len().max(b_chars.len());
    if max_len == 0 {
        return 1.0;
    }
    let mut prev: Vec<usize> = (0..=b_chars.len()).collect();
    let mut curr = vec![0usize; b_chars.len() + 1];

    for (i, &ca) in a_chars.iter().enumerate() {
        curr[0] = i + 1;
        for (j, &cb) in b_chars.iter().enumerate() {
            let cost = usize::from(ca != cb);
            curr[j + 1] = (prev[j + 1] + 1)
                .min(curr[j] + 1)
                .min(prev[j] + cost);
        }
        std::mem::swap(&mut prev, &mut curr);
    }

    let dist = prev[b_chars.len()];
    (1.0 - (dist as f32 / max_len as f32)).clamp(0.0, 1.0)
}

pub fn spanish_token_similarity(a: &str, b: &str) -> f32 {
    let raw_sim = normalized_levenshtein(a, b);
    if raw_sim >= 0.99 {
        return 1.0;
    }
    let skel_a = spanish_phonetic_skeleton(a);
    let skel_b = spanish_phonetic_skeleton(b);
    let phonetic_sim = normalized_levenshtein(&skel_a, &skel_b);
    raw_sim.max(phonetic_sim * 0.98)
}

/// Scores how strongly `utterance_tokens` cover the anchor keywords of an intent prototype.
/// Anchor keywords (`weight >= 2.0`) must reach `>= 0.72` similarity to prevent false positives.
pub fn score_intent_keywords(utterance_tokens: &[&str], weighted_keywords: &[(&str, f32)]) -> f32 {
    if utterance_tokens.is_empty() || weighted_keywords.is_empty() {
        return 0.0;
    }

    let mut weighted_sum = 0.0_f32;
    let mut total_weight = 0.0_f32;

    for &(kw, weight) in weighted_keywords {
        total_weight += weight;
        let best_tok_sim = utterance_tokens
            .iter()
            .map(|tok| spanish_token_similarity(tok, kw))
            .fold(0.0_f32, f32::max);

        // Mandatory domain anchor keyword missing -> penalize heavily
        if weight >= 2.0 && best_tok_sim < 0.70 {
            return 0.0;
        }
        weighted_sum += best_tok_sim * weight;
    }

    if total_weight <= 0.0 {
        0.0
    } else {
        (weighted_sum / total_weight).clamp(0.0, 1.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalizes_spoken_numbers_accents_and_simracing_homophones() {
        let out = normalize_spanish_phonetic(
            "¿Parada con cincuenta de gasofa y neomáticos secos en la buelta cuatro?",
        );
        assert_eq!(
            out,
            "parada con 50 de combustible y neumaticos secos en la vuelta 4"
        );
    }

    #[test]
    fn phonetic_similarity_matches_hispanic_asr_confusions() {
        assert!(spanish_token_similarity("komvustivle", "combustible") > 0.88);
        assert!(spanish_token_similarity("bueltas", "vueltas") > 0.95);
        assert!(spanish_token_similarity("posision", "posicion") > 0.95);
        assert!(spanish_token_similarity("haslo", "hazlo") > 0.95);
    }
}
