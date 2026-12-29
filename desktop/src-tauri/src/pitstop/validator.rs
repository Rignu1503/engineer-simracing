//! Deterministic validation of pit stop requests against tank and compound constraints.

use crate::core::errors::DomainError;
use crate::core::models::{PitStopRequest, TelemetryFrame, TyreCompoundInfo};

pub struct ValidatedPitParameters {
    pub compound: Option<String>,
    pub compound_index: Option<usize>,
    pub is_compound_verified: bool,
    pub fuel_to_add_liters: f32,
    pub projected_fuel_after_stop_liters: Option<f32>,
    pub target_lap: Option<i32>,
    pub warnings: Vec<String>,
}

fn round_1(value: f32) -> f32 {
    (value * 10.0).round() / 10.0
}

fn split_ac_compound_label(raw: &str) -> (String, Option<String>) {
    let trimmed = raw.trim().to_lowercase();
    if let Some((before, rest)) = trimmed.rsplit_once('(') {
        if let Some(short) = rest.strip_suffix(')') {
            let base = before.trim().to_string();
            let short_clean = short.trim().to_string();
            if !base.is_empty() {
                return (
                    base,
                    (!short_clean.is_empty()).then_some(short_clean),
                );
            }
        }
    }
    (trimmed, None)
}

fn synonym_targets(needle: &str) -> &'static [&'static str] {
    match needle {
        "dry" | "seco" | "secos" | "slick" | "slicks" => &["dry", "slick", "medium", "soft"],
        "wet" | "lluvia" | "mojado" | "agua" | "rain" => &["wet", "rain", "lluvia", "heavy wet"],
        "soft" | "blando" | "blandos" => &["soft", "blando", "c4", "c5"],
        "medium" | "medio" | "medios" => &["medium", "medio", "c3", "dry"],
        "hard" | "duro" | "duros" => &["hard", "duro", "c1", "c2"],
        "intermediate" | "intermedio" | "intermedios" | "inter" => &["inter", "intermediate"],
        _ => &[],
    }
}

fn match_compound_entry_single(
    needle: &str,
    available: &[TyreCompoundInfo],
) -> Option<TyreCompoundInfo> {
    if needle.is_empty() {
        return None;
    }

    // 1. Exact case-insensitive match on NAME or formatted "NAME (SHORT_NAME)"
    if let Some(exact_name) = available.iter().find(|c| {
        let name = c.name.trim().to_lowercase();
        let short = c.short_name.trim().to_lowercase();
        name == needle || (!short.is_empty() && format!("{name} ({short})") == needle)
    }) {
        return Some(exact_name.clone());
    }

    // 2. Exact case-insensitive match on SHORT_NAME
    if let Some(exact_short) = available
        .iter()
        .find(|c| !c.short_name.trim().is_empty() && c.short_name.trim().to_lowercase() == needle)
    {
        return Some(exact_short.clone());
    }

    // 3. Substring match on NAME
    if let Some(sub_name) = available
        .iter()
        .find(|c| c.name.trim().to_lowercase().contains(needle))
    {
        return Some(sub_name.clone());
    }

    // 4. Substring match on SHORT_NAME (only for >= 2-char needles to avoid accidental single-letter hits)
    if needle.chars().count() >= 2 {
        if let Some(sub_short) = available.iter().find(|c| {
            !c.short_name.trim().is_empty() && c.short_name.trim().to_lowercase().contains(needle)
        }) {
            return Some(sub_short.clone());
        }
    }

    None
}

fn match_compound_entry(requested: &str, available: &[TyreCompoundInfo]) -> Option<TyreCompoundInfo> {
    let raw = requested.trim().to_lowercase();
    if raw.is_empty() {
        return None;
    }

    // Direct match first
    if let Some(hit) = match_compound_entry_single(&raw, available) {
        return Some(hit);
    }

    // Handle AC1 Shared Memory labels like "Dry (D)" or "Slick Medium (M)"
    let (base, short_opt) = split_ac_compound_label(&raw);
    if base != raw {
        if let Some(hit) = match_compound_entry_single(&base, available) {
            return Some(hit);
        }
    }
    if let Some(short) = short_opt {
        if let Some(hit) = match_compound_entry_single(&short, available) {
            return Some(hit);
        }
    }

    // Synonym fallback (e.g. driver says "seco" or "medios" on a car whose compounds are "Dry" / "Wet")
    for syn in synonym_targets(&base) {
        if let Some(hit) = match_compound_entry_single(syn, available) {
            return Some(hit);
        }
    }

    None
}

pub fn validate_pit_request(
    request: &PitStopRequest,
    frame: Option<&TelemetryFrame>,
    recommended_fuel_liters: Option<f32>,
    recommended_pit_lap: Option<i32>,
    available_compounds: &[String],
) -> Result<ValidatedPitParameters, DomainError> {
    let entries: Vec<TyreCompoundInfo> = available_compounds
        .iter()
        .enumerate()
        .map(|(index, name)| TyreCompoundInfo {
            index,
            name: name.clone(),
            short_name: String::new(),
        })
        .collect();
    validate_pit_request_with_entries(
        request,
        frame,
        recommended_fuel_liters,
        recommended_pit_lap,
        &entries,
    )
}

pub fn validate_pit_request_with_entries(
    request: &PitStopRequest,
    frame: Option<&TelemetryFrame>,
    recommended_fuel_liters: Option<f32>,
    recommended_pit_lap: Option<i32>,
    available_entries: &[TyreCompoundInfo],
) -> Result<ValidatedPitParameters, DomainError> {
    let mut warnings = Vec::new();

    let mut fuel_to_add = if request.refuel {
        if let Some(explicit) = request.fuel_to_add_liters {
            explicit
        } else if let Some(recommended) = recommended_fuel_liters {
            recommended
        } else {
            warnings.push(
                "No hay consumo suficiente para auto-calcular litros; define la cantidad manualmente."
                    .to_string(),
            );
            0.0
        }
    } else {
        0.0
    };

    if fuel_to_add < 0.0 {
        return Err(DomainError::PitStopValidation(
            "La cantidad de combustible a añadir no puede ser negativa.".to_string(),
        ));
    }

    let mut projected_after = None;
    if let Some(f) = frame {
        if f.max_fuel_liters > 0.0 {
            let max_tank = f.max_fuel_liters;
            if f.fuel_liters + fuel_to_add > max_tank {
                let max_addable = round_1((max_tank - f.fuel_liters).max(0.0));
                warnings.push(format!(
                    "Se limitó el repostaje a {max_addable:.1} L para no superar la capacidad del depósito ({max_tank:.0} L) con el combustible actual."
                ));
                fuel_to_add = max_addable;
            }
            projected_after = Some(round_1((f.fuel_liters + fuel_to_add).min(max_tank)));
        }
    }

    let mut compound = None;
    let mut compound_index = None;
    let mut is_compound_verified = false;
    if request.change_tyres {
        let mut requested = request.compound.clone();
        if requested.is_none() {
            if let Some(f) = frame {
                if !f.tyres.compound.is_empty() {
                    warnings.push(format!(
                        "No especificaste compuesto; se propone mantener '{}'.",
                        f.tyres.compound
                    ));
                    requested = Some(f.tyres.compound.clone());
                }
            }
        }

        if let Some(req_comp) = requested {
            if !available_entries.is_empty() {
                if let Some(matched) = match_compound_entry(&req_comp, available_entries) {
                    compound = Some(matched.name);
                    compound_index = Some(matched.index);
                    is_compound_verified = true;
                } else {
                    let names: Vec<&str> = available_entries.iter().map(|e| e.name.as_str()).collect();
                    warnings.push(format!(
                        "'{req_comp}' no figura en la lista verificada ({}).",
                        names.join(", ")
                    ));
                    compound = Some(req_comp);
                }
            } else {
                warnings.push(format!(
                    "Lista de compuestos no disponible desde AC1; verifica que el vehículo disponga de '{req_comp}'."
                ));
                compound = Some(req_comp);
            }
        }
    }

    let mut target_lap = request.target_lap.or(recommended_pit_lap);
    if target_lap.is_none() {
        if let Some(f) = frame {
            target_lap = Some(f.completed_laps + 1);
        }
    }
    if let (Some(f), Some(lap)) = (frame, target_lap) {
        if lap < f.completed_laps {
            return Err(DomainError::PitStopValidation(
                "La vuelta objetivo de parada no puede ser anterior a la vuelta actual.".to_string(),
            ));
        }
    }

    Ok(ValidatedPitParameters {
        compound,
        compound_index,
        is_compound_verified,
        fuel_to_add_liters: round_1(fuel_to_add),
        projected_fuel_after_stop_liters: projected_after,
        target_lap,
        warnings,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_entries() -> Vec<TyreCompoundInfo> {
        vec![
            TyreCompoundInfo {
                index: 0,
                name: "Slick Soft".into(),
                short_name: "S".into(),
            },
            TyreCompoundInfo {
                index: 1,
                name: "Slick Medium".into(),
                short_name: "M".into(),
            },
            TyreCompoundInfo {
                index: 2,
                name: "Dry".into(),
                short_name: "D".into(),
            },
            TyreCompoundInfo {
                index: 3,
                name: "Wet".into(),
                short_name: "W".into(),
            },
        ]
    }

    fn base_req(compound: Option<&str>) -> PitStopRequest {
        PitStopRequest {
            compound: compound.map(str::to_string),
            fuel_to_add_liters: Some(25.0),
            change_tyres: true,
            refuel: true,
            target_lap: Some(5),
            repair_bodywork: false,
            origin: "UI".into(),
        }
    }

    #[test]
    fn matches_name_short_name_and_substring_with_index() {
        let entries = sample_entries();

        // Exact NAME case-insensitive
        let res_name = validate_pit_request_with_entries(
            &base_req(Some("slick medium")),
            None,
            None,
            None,
            &entries,
        )
        .unwrap();
        assert_eq!(res_name.compound.as_deref(), Some("Slick Medium"));
        assert_eq!(res_name.compound_index, Some(1));
        assert!(res_name.is_compound_verified);
        assert!(res_name.warnings.is_empty());

        // Exact SHORT_NAME case-insensitive ("d" -> "Dry")
        let res_short =
            validate_pit_request_with_entries(&base_req(Some("d")), None, None, None, &entries)
                .unwrap();
        assert_eq!(res_short.compound.as_deref(), Some("Dry"));
        assert_eq!(res_short.compound_index, Some(2));
        assert!(res_short.is_compound_verified);
        assert!(res_short.warnings.is_empty());

        // Substring ("soft" -> "Slick Soft")
        let res_sub =
            validate_pit_request_with_entries(&base_req(Some("soft")), None, None, None, &entries)
                .unwrap();
        assert_eq!(res_sub.compound.as_deref(), Some("Slick Soft"));
        assert_eq!(res_sub.compound_index, Some(0));
        assert!(res_sub.is_compound_verified);
        assert!(!res_sub
            .warnings
            .iter()
            .any(|w| w.contains("Lista de compuestos no disponible")));

        // AC1 Shared Memory compound format "Dry (D)" -> matches "Dry" at index 2 with 0 warnings
        let res_sm = validate_pit_request_with_entries(
            &base_req(Some("Dry (D)")),
            None,
            None,
            None,
            &entries,
        )
        .unwrap();
        assert_eq!(res_sm.compound.as_deref(), Some("Dry"));
        assert_eq!(res_sm.compound_index, Some(2));
        assert!(res_sm.is_compound_verified);
        assert!(res_sm.warnings.is_empty());
    }

    #[test]
    fn warns_only_when_entries_unavailable_or_unknown() {
        let entries = sample_entries();
        let unknown = validate_pit_request_with_entries(
            &base_req(Some("HyperSoft")),
            None,
            None,
            None,
            &entries,
        )
        .unwrap();
        assert!(!unknown.is_compound_verified);
        assert_eq!(unknown.compound_index, None);
        assert!(unknown
            .warnings
            .iter()
            .any(|w| w.contains("no figura en la lista verificada")));
        assert!(!unknown
            .warnings
            .iter()
            .any(|w| w.contains("Lista de compuestos no disponible")));

        let empty =
            validate_pit_request_with_entries(&base_req(Some("Medium")), None, None, None, &[])
                .unwrap();
        assert!(!empty.is_compound_verified);
        assert!(empty
            .warnings
            .iter()
            .any(|w| w.contains("Lista de compuestos no disponible")));
    }
}
