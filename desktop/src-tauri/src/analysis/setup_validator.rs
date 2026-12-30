//! Canonical Assetto Corsa setup `.ini` parser, dual SHA-256 mechanical/trim fingerprinting,
//! passive CSP `last.ini` & `server_temp.ini` auto-detection, and human-readable parameter diffing.

use std::collections::{BTreeMap, HashMap};
use std::fs;
use std::path::Path;
use std::time::UNIX_EPOCH;

use crate::analysis::reference_io::sha256_hex;
use crate::core::models::{
    AcSetupFileInfo, ResolvedActiveSetup, SetupCompatibility, SetupDiffReport, SetupParameterDiff,
    SetupSourceKind,
};
use crate::simulators::assetto_corsa::car_data::{extract_acd_file, resolve_ac_documents_dir};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SetupParamLayer {
    ChassisMechanical,
    TracksideTrim,
    StrategyConsumable,
    IgnoredMetadata,
}

#[derive(Debug, Clone)]
pub struct ParsedSetupIni {
    pub parameters: BTreeMap<String, String>,
    pub chassis_hash: String,
    pub trim_hash: String,
}

pub fn classify_setup_section(section: &str) -> SetupParamLayer {
    let upper = section.trim().to_ascii_uppercase();
    if upper.is_empty()
        || matches!(upper.as_str(), "ABOUT" | "CAR" | "__EXT_PATCH" | "HEADER")
        || upper.starts_with("__")
    {
        return SetupParamLayer::IgnoredMetadata;
    }
    if matches!(upper.as_str(), "FUEL" | "TYRES") {
        return SetupParamLayer::StrategyConsumable;
    }
    if upper.starts_with("PRESSURE_")
        || upper.starts_with("BRAKE_DUCT")
        || upper.starts_with("TRACTION_CONTROL")
        || matches!(upper.as_str(), "FRONT_BIAS" | "ABS" | "ENGINE_LIMITER")
    {
        return SetupParamLayer::TracksideTrim;
    }
    SetupParamLayer::ChassisMechanical
}

pub fn parse_setup_ini_text(content: &str) -> ParsedSetupIni {
    let mut current_section = String::new();
    let mut parameters = BTreeMap::new();

    for raw_line in content.lines() {
        let line = raw_line.trim();
        if line.is_empty() || line.starts_with(';') || line.starts_with('#') {
            continue;
        }
        if line.starts_with('[') && line.ends_with(']') {
            current_section = line[1..line.len() - 1].trim().to_ascii_uppercase();
            continue;
        }
        if current_section.is_empty() {
            continue;
        }
        if matches!(
            classify_setup_section(&current_section),
            SetupParamLayer::IgnoredMetadata
        ) {
            continue;
        }
        if let Some((raw_k, raw_v)) = line.split_once('=') {
            let key = raw_k.trim().to_ascii_uppercase();
            let val = raw_v.trim();
            if key == "VALUE" {
                parameters.insert(current_section.clone(), val.to_string());
            } else if !key.is_empty() {
                parameters.insert(format!("{current_section}.{key}"), val.to_string());
            }
        }
    }

    let (chassis_hash, trim_hash) = compute_dual_hashes(&parameters);
    ParsedSetupIni {
        parameters,
        chassis_hash,
        trim_hash,
    }
}

pub fn compute_dual_hashes(parameters: &BTreeMap<String, String>) -> (String, String) {
    let mut chassis_canonical = String::new();
    let mut full_canonical = String::new();

    for (key, value) in parameters {
        let base_section = key.split('.').next().unwrap_or(key);
        match classify_setup_section(base_section) {
            SetupParamLayer::ChassisMechanical => {
                chassis_canonical.push_str(key);
                chassis_canonical.push('=');
                chassis_canonical.push_str(value);
                chassis_canonical.push('\n');

                full_canonical.push_str(key);
                full_canonical.push('=');
                full_canonical.push_str(value);
                full_canonical.push('\n');
            }
            SetupParamLayer::TracksideTrim => {
                full_canonical.push_str(key);
                full_canonical.push('=');
                full_canonical.push_str(value);
                full_canonical.push('\n');
            }
            SetupParamLayer::StrategyConsumable | SetupParamLayer::IgnoredMetadata => {}
        }
    }

    if chassis_canonical.is_empty() && full_canonical.is_empty() {
        return (String::new(), String::new());
    }
    let ch_hash = sha256_hex(chassis_canonical.as_bytes());
    let tr_hash = sha256_hex(full_canonical.as_bytes());
    (ch_hash, tr_hash)
}

fn file_modified_ms(path: &Path) -> i64 {
    fs::metadata(path)
        .ok()
        .and_then(|m| m.modified().ok())
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

fn read_setup_file_entry(
    path: &Path,
    scope: &str,
    override_name: Option<String>,
) -> Option<(AcSetupFileInfo, ParsedSetupIni)> {
    let raw = fs::read_to_string(path).ok()?;
    let parsed = parse_setup_ini_text(&raw);
    if parsed.chassis_hash.is_empty() && parsed.trim_hash.is_empty() {
        return None;
    }
    let stem = override_name.unwrap_or_else(|| {
        path.file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("setup")
            .to_string()
    });
    let info = AcSetupFileInfo {
        name: stem,
        path: path.to_string_lossy().into_owned(),
        sha256_hash: parsed.chassis_hash.clone(),
        scope: scope.to_string(),
        chassis_hash: parsed.chassis_hash.clone(),
        trim_hash: parsed.trim_hash.clone(),
        parameter_count: parsed.parameters.len(),
        modified_at_ms: file_modified_ms(path),
    };
    Some((info, parsed))
}

/// Scans `<Documents>\Assetto Corsa\setups\<car>\<track>\*.ini`, `<car>\generic\*.ini`,
/// and `setups\server_temp.ini`, returning canonical fingerprints immune to fuel or CSP headers.
pub fn discover_ac_setup_catalog_in_docs(
    ac_docs: &Path,
    car_model: &str,
    track_name: &str,
) -> Vec<(AcSetupFileInfo, ParsedSetupIni)> {
    if car_model.trim().is_empty() {
        return Vec::new();
    }
    let setups_root = ac_docs.join("setups");
    let car_root = setups_root.join(car_model);
    let mut out = Vec::new();

    // 1. Track-specific saved setups
    if !track_name.trim().is_empty() {
        let track_dir = car_root.join(track_name);
        collect_ini_dir(&track_dir, "track", false, &mut out);
    }

    // 2. Generic saved setups (excluding CSP auto-dump `last.ini` from the saved list)
    let generic_dir = car_root.join("generic");
    collect_ini_dir(&generic_dir, "generic", true, &mut out);

    out.sort_by(|a, b| a.0.scope.cmp(&b.0.scope).then_with(|| a.0.name.cmp(&b.0.name)));

    // 3. Also append `last.ini` and `server_temp.ini` when present so user can inspect them
    let last_ini = generic_dir.join("last.ini");
    if last_ini.is_file() {
        if let Some(entry) =
            read_setup_file_entry(&last_ini, "csp_last", Some("Último usado (CSP)".into()))
        {
            out.push(entry);
        }
    }

    let server_ini = setups_root.join("server_temp.ini");
    if server_ini.is_file() {
        if let Some(entry) =
            read_setup_file_entry(&server_ini, "server_fixed", Some("Servidor Fixed".into()))
        {
            out.push(entry);
        }
    }

    out
}

fn collect_ini_dir(
    dir: &Path,
    scope: &str,
    skip_last_ini: bool,
    out: &mut Vec<(AcSetupFileInfo, ParsedSetupIni)>,
) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let is_ini = path
            .extension()
            .and_then(|s| s.to_str())
            .is_some_and(|ext| ext.eq_ignore_ascii_case("ini"));
        if !is_ini {
            continue;
        }
        let stem = path.file_stem().and_then(|s| s.to_str()).unwrap_or("");
        if skip_last_ini && stem.eq_ignore_ascii_case("last") {
            continue;
        }
        let label = if scope == "generic" {
            format!("{stem} (genérico)")
        } else {
            stem.to_string()
        };
        if let Some(parsed_entry) = read_setup_file_entry(&path, scope, Some(label)) {
            out.push(parsed_entry);
        }
    }
}

pub fn discover_ac_setup_files(car_model: &str, track_name: &str) -> Vec<AcSetupFileInfo> {
    let Some(ac_docs) = resolve_ac_documents_dir() else {
        return Vec::new();
    };
    discover_ac_setup_catalog_in_docs(&ac_docs, car_model, track_name)
        .into_iter()
        .map(|(info, _)| info)
        .collect()
}

/// Passively detects the active car setup in `<Documents>\Assetto Corsa\setups\` by checking
/// `server_temp.ini` (recent online fixed setup) and `<car>\generic\last.ini` (CSP active dump),
/// matching their canonical `chassis_hash` & `trim_hash` against the driver's saved `.ini` setups.
pub fn resolve_active_car_setup(
    car_model: &str,
    track_name: &str,
    session_started_at_ms: i64,
) -> Option<ResolvedActiveSetup> {
    let ac_docs = resolve_ac_documents_dir()?;
    resolve_active_car_setup_in_docs(&ac_docs, car_model, track_name, session_started_at_ms)
}

pub fn resolve_active_car_setup_in_docs(
    ac_docs: &Path,
    car_model: &str,
    track_name: &str,
    session_started_at_ms: i64,
) -> Option<ResolvedActiveSetup> {
    if car_model.trim().is_empty() {
        return None;
    }
    let catalog = discover_ac_setup_catalog_in_docs(ac_docs, car_model, track_name);
    let saved_only: Vec<&(AcSetupFileInfo, ParsedSetupIni)> = catalog
        .iter()
        .filter(|(info, _)| info.scope == "track" || info.scope == "generic")
        .collect();

    let setups_root = ac_docs.join("setups");

    // 1. Check if `server_temp.ini` was written for this online session (within 3 minutes before start or after)
    let server_path = setups_root.join("server_temp.ini");
    if server_path.is_file() {
        let mod_ms = file_modified_ms(&server_path);
        if session_started_at_ms > 0 && mod_ms >= session_started_at_ms.saturating_sub(180_000) {
            if let Some((_, parsed_srv)) = read_setup_file_entry(&server_path, "server_fixed", None)
            {
                let matched_name = saved_only
                    .iter()
                    .find(|(info, _)| info.chassis_hash == parsed_srv.chassis_hash)
                    .map(|(info, _)| format!("Servidor Fixed ({})", info.name))
                    .unwrap_or_else(|| "Servidor Fixed".to_string());
                return Some(ResolvedActiveSetup {
                    setup_name: matched_name,
                    source: SetupSourceKind::ServerFixed,
                    chassis_hash: parsed_srv.chassis_hash,
                    trim_hash: parsed_srv.trim_hash,
                    matched_file_path: Some(server_path.to_string_lossy().into_owned()),
                    parameters: parsed_srv.parameters,
                });
            }
        }
    }

    // 2. Check CSP `<car>\generic\last.ini`
    let last_path = setups_root.join(car_model).join("generic").join("last.ini");
    if last_path.is_file() {
        if let Some((_, parsed_last)) = read_setup_file_entry(&last_path, "csp_last", None) {
            // Exact match (chassis + trim) against saved track/generic setup
            if let Some((exact_info, _)) = saved_only.iter().find(|(info, _)| {
                info.chassis_hash == parsed_last.chassis_hash
                    && info.trim_hash == parsed_last.trim_hash
            }) {
                return Some(ResolvedActiveSetup {
                    setup_name: exact_info.name.clone(),
                    source: SetupSourceKind::SavedFile,
                    chassis_hash: parsed_last.chassis_hash,
                    trim_hash: parsed_last.trim_hash,
                    matched_file_path: Some(exact_info.path.clone()),
                    parameters: parsed_last.parameters,
                });
            }

            // Same mechanical chassis, only trackside trim (pressures/TC/ABS/bias) adjusted
            if let Some((chassis_info, _)) = saved_only
                .iter()
                .find(|(info, _)| info.chassis_hash == parsed_last.chassis_hash)
            {
                return Some(ResolvedActiveSetup {
                    setup_name: format!("{} (ajuste fino)", chassis_info.name),
                    source: SetupSourceKind::SavedFile,
                    chassis_hash: parsed_last.chassis_hash,
                    trim_hash: parsed_last.trim_hash,
                    matched_file_path: Some(chassis_info.path.clone()),
                    parameters: parsed_last.parameters,
                });
            }

            return Some(ResolvedActiveSetup {
                setup_name: "Personalizado (CSP)".to_string(),
                source: SetupSourceKind::CspLastUsed,
                chassis_hash: parsed_last.chassis_hash,
                trim_hash: parsed_last.trim_hash,
                matched_file_path: Some(last_path.to_string_lossy().into_owned()),
                parameters: parsed_last.parameters,
            });
        }
    }

    None
}

fn load_car_setup_ini_labels(ac_install_dir: &str, car_model: &str) -> HashMap<String, String> {
    let mut map = HashMap::new();
    if ac_install_dir.trim().is_empty() || car_model.trim().is_empty() {
        return map;
    }
    let car_dir = Path::new(ac_install_dir)
        .join("content")
        .join("cars")
        .join(car_model);
    let unpacked = car_dir.join("data").join("setup.ini");
    let raw_bytes = if unpacked.is_file() {
        fs::read(unpacked).ok()
    } else {
        let acd = car_dir.join("data.acd");
        acd.is_file()
            .then(|| extract_acd_file(&acd, car_model, "setup.ini"))
            .flatten()
    };

    let Some(bytes) = raw_bytes else {
        return map;
    };
    let text = String::from_utf8_lossy(&bytes);
    let mut section = String::new();
    for raw_line in text.lines() {
        let line = raw_line.trim();
        if line.is_empty() || line.starts_with(';') {
            continue;
        }
        if line.starts_with('[') && line.ends_with(']') {
            section = line[1..line.len() - 1].trim().to_ascii_uppercase();
            continue;
        }
        if let Some((k, v)) = line.split_once('=') {
            if k.trim().eq_ignore_ascii_case("NAME") && !section.is_empty() {
                let clean = v.trim();
                if !clean.is_empty() && !clean.contains('\u{FFFD}') {
                    map.insert(section.clone(), clean.to_string());
                }
            }
        }
    }
    map
}

fn humanize_setup_key(key: &str, car_labels: &HashMap<String, String>) -> (String, String) {
    let base = key.split('.').next().unwrap_or(key);
    let category = if base.starts_with("WING_") || base.contains("SPLITTER") {
        "Aerodinámica"
    } else if base.starts_with("ARB_")
        || base.starts_with("SPRING_")
        || base.starts_with("PACKER_")
        || base.starts_with("ROD_LENGTH_")
    {
        "Suspensión"
    } else if base.starts_with("CAMBER_") || base.starts_with("TOE_") {
        "Alineación"
    } else if base.starts_with("DAMP_") {
        "Amortiguadores"
    } else if base.starts_with("PRESSURE_")
        || base.starts_with("BRAKE_DUCT")
        || base.starts_with("TRACTION_CONTROL")
        || matches!(base, "ABS" | "FRONT_BIAS")
    {
        "Presiones y Electrónica"
    } else {
        "Transmisión y Chasis"
    };

    let friendly = match base {
        "ARB_F" => "Barra Estabilizadora Del.".to_string(),
        "ARB_R" => "Barra Estabilizadora Tras.".to_string(),
        "FRONT_BIAS" => "Reparto de Frenada".to_string(),
        "DIFF_POWER" => "Diferencial Aceleración".to_string(),
        "DIFF_COAST" => "Diferencial Retención".to_string(),
        "DIFF_PRELOAD" => "Precarga Diferencial".to_string(),
        "FINAL_RATIO" | "GEARSET" => "Relación de Caja".to_string(),
        "BRAKE_POWER_MULT" => "Potencia de Frenado".to_string(),
        "ABS" => "Nivel ABS".to_string(),
        "TRACTION_CONTROL" => "Control Tracción (TC1)".to_string(),
        "TRACTION_CONTROL_2" => "Corte Tracción (TC2)".to_string(),
        _ => car_labels
            .get(base)
            .cloned()
            .unwrap_or_else(|| base.replace('_', " ")),
    };

    (format!("{friendly} ({key})"), category.to_string())
}

pub fn compare_setup_parameters(
    ac_install_dir: &str,
    car_model: &str,
    left_name: &str,
    left_params: &BTreeMap<String, String>,
    right_name: &str,
    right_params: &BTreeMap<String, String>,
) -> SetupDiffReport {
    if left_params.is_empty() || right_params.is_empty() {
        return SetupDiffReport {
            status: SetupCompatibility::SameCarTrackSetupUnverified,
            headline: "Faltan parámetros .ini en uno de los setups para detallar diferencias."
                .to_string(),
            left_name: left_name.to_string(),
            right_name: right_name.to_string(),
            chassis_changes_count: 0,
            trim_changes_count: 0,
            diffs: Vec::new(),
        };
    }

    let car_labels = load_car_setup_ini_labels(ac_install_dir, car_model);
    let mut all_keys: Vec<String> = left_params
        .keys()
        .chain(right_params.keys())
        .cloned()
        .collect();
    all_keys.sort();
    all_keys.dedup();

    let mut diffs = Vec::new();
    let mut chassis_changes_count = 0usize;
    let mut trim_changes_count = 0usize;

    for key in all_keys {
        let base = key.split('.').next().unwrap_or(&key);
        let layer = classify_setup_section(base);
        if matches!(
            layer,
            SetupParamLayer::IgnoredMetadata | SetupParamLayer::StrategyConsumable
        ) {
            continue;
        }
        let lv = left_params
            .get(&key)
            .cloned()
            .unwrap_or_else(|| "—".to_string());
        let rv = right_params
            .get(&key)
            .cloned()
            .unwrap_or_else(|| "—".to_string());
        if lv == rv {
            continue;
        }
        let is_chassis_change = layer == SetupParamLayer::ChassisMechanical;
        if is_chassis_change {
            chassis_changes_count += 1;
        } else {
            trim_changes_count += 1;
        }
        let (label, category) = humanize_setup_key(&key, &car_labels);
        diffs.push(SetupParameterDiff {
            key,
            label,
            category,
            is_chassis_change,
            left_value: lv,
            right_value: rv,
        });
    }

    diffs.sort_by(|a, b| {
        b.is_chassis_change
            .cmp(&a.is_chassis_change)
            .then_with(|| a.category.cmp(&b.category))
            .then_with(|| a.key.cmp(&b.key))
    });

    let (status, headline) = if chassis_changes_count == 0 && trim_changes_count == 0 {
        (
            SetupCompatibility::ExactSetupMatch,
            format!("Setup idéntico ({left_name} = {right_name})"),
        )
    } else if chassis_changes_count == 0 {
        (
            SetupCompatibility::SameChassisTrimModified,
            format!(
                "Mismo chasis base · {trim_changes_count} ajustes finos de pista (presiones/electrónica)"
            ),
        )
    } else {
        (
            SetupCompatibility::DifferentSetup,
            format!(
                "Setup mecánico distinto · {chassis_changes_count} cambios de chasis/aero y {trim_changes_count} de ajuste fino"
            ),
        )
    };

    SetupDiffReport {
        status,
        headline,
        left_name: left_name.to_string(),
        right_name: right_name.to_string(),
        chassis_changes_count,
        trim_changes_count,
        diffs,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::SystemTime;

    const SAMPLE_FIXED_INI: &str = "
[ABOUT]
AUTHOR=RIGNU
DESCRIPTION=FDA Fixed

[ABS]
VALUE=4

[ARB_F]
VALUE=10

[ARB_R]
VALUE=8

[CAMBER_LF]
VALUE=-32

[FUEL]
VALUE=20

[PRESSURE_LF]
VALUE=20

[TYRES]
VALUE=0

[WING_1]
VALUE=7
";

    const SAMPLE_CSP_LAST_INI_SAME_CHASSIS_MORE_FUEL: &str = "
[ABS]
VALUE=4
[ARB_F]
VALUE=10
[ARB_R]
VALUE=8
[CAMBER_LF]
VALUE=-32
[CAR]
MODEL=rss_gtm_macca_72_evo_v8
[FUEL]
VALUE=65
[PRESSURE_LF]
VALUE=20
[TYRES]
VALUE=1
[WING_1]
VALUE=7
[__EXT_PATCH]
VERSION=0.3.2-preview2
";

    #[test]
    fn canonical_chassis_and_trim_hashes_ignore_fuel_tyres_and_csp_headers() {
        let fixed = parse_setup_ini_text(SAMPLE_FIXED_INI);
        let csp_last = parse_setup_ini_text(SAMPLE_CSP_LAST_INI_SAME_CHASSIS_MORE_FUEL);

        assert!(!fixed.chassis_hash.is_empty());
        assert_eq!(fixed.chassis_hash, csp_last.chassis_hash);
        assert_eq!(fixed.trim_hash, csp_last.trim_hash);
    }

    #[test]
    fn detects_trim_only_changes_versus_mechanical_chassis_changes() {
        let base = parse_setup_ini_text(SAMPLE_FIXED_INI);
        let trim_mod = parse_setup_ini_text(&SAMPLE_FIXED_INI.replace("VALUE=20\n\n[TYRES]", "VALUE=22\n\n[TYRES]"));
        assert_eq!(base.chassis_hash, trim_mod.chassis_hash);
        assert_ne!(base.trim_hash, trim_mod.trim_hash);

        let report_trim = compare_setup_parameters(
            "",
            "gt3",
            "Base",
            &base.parameters,
            "Trim +2 PSI",
            &trim_mod.parameters,
        );
        assert_eq!(report_trim.status, SetupCompatibility::SameChassisTrimModified);
        assert_eq!(report_trim.chassis_changes_count, 0);
        assert_eq!(report_trim.trim_changes_count, 1);

        let wing_mod = parse_setup_ini_text(&SAMPLE_FIXED_INI.replace("[WING_1]\nVALUE=7", "[WING_1]\nVALUE=4"));
        assert_ne!(base.chassis_hash, wing_mod.chassis_hash);
        let report_wing = compare_setup_parameters(
            "",
            "gt3",
            "Base",
            &base.parameters,
            "Low Wing",
            &wing_mod.parameters,
        );
        assert_eq!(report_wing.status, SetupCompatibility::DifferentSetup);
        assert_eq!(report_wing.chassis_changes_count, 1);
        assert_eq!(report_wing.diffs[0].key, "WING_1");
        assert_eq!(report_wing.diffs[0].left_value, "7");
        assert_eq!(report_wing.diffs[0].right_value, "4");
    }

    #[test]
    fn auto_resolves_csp_last_ini_against_saved_track_setup() {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let docs = std::env::temp_dir().join(format!("fda_setup_docs_{nanos}"));
        let track_dir = docs.join("setups").join("gt3_car").join("monza");
        let generic_dir = docs.join("setups").join("gt3_car").join("generic");
        fs::create_dir_all(&track_dir).unwrap();
        fs::create_dir_all(&generic_dir).unwrap();

        fs::write(track_dir.join("fda_fixed.ini"), SAMPLE_FIXED_INI).unwrap();
        fs::write(
            generic_dir.join("last.ini"),
            SAMPLE_CSP_LAST_INI_SAME_CHASSIS_MORE_FUEL,
        )
        .unwrap();

        let resolved =
            resolve_active_car_setup_in_docs(&docs, "gt3_car", "monza", 1_000).unwrap();
        assert_eq!(resolved.setup_name, "fda_fixed");
        assert_eq!(resolved.source, SetupSourceKind::SavedFile);

        let _ = fs::remove_dir_all(docs);
    }
}
