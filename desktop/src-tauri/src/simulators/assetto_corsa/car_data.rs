//! Assetto Corsa installation auto-detection across ALL drives (including external USB/SSD),
//! Win32 Documents path resolution, pure-Rust data.acd extraction, and safe parsers for
//! tyres.ini / pitstop.ini.

use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};

use once_cell::sync::Lazy;
use regex::Regex;

use crate::core::models::{DataQuality, TyreCompoundInfo};

static VDF_PATH_RE: Lazy<Regex> =
    Lazy::new(|| Regex::new(r#""path"\s+"([^"]+)""#).expect("valid vdf regex"));

const MAX_ACD_NAME_LEN: usize = 1024;
const MAX_ACD_FILE_LEN: usize = 16_000_000;

#[derive(Debug, Clone)]
pub struct DiscoveredCompounds {
    pub compounds: Vec<String>,
    pub entries: Vec<TyreCompoundInfo>,
    pub quality: DataQuality,
    pub reason: String,
}

#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct PitStopIniSettings {
    pub exists: bool,
    pub auto_app_on_pitlane: Option<bool>,
    pub use_mouse_pitstop: Option<bool>,
    pub presets_count: Option<u32>,
}

impl PitStopIniSettings {
    pub fn effective_presets_count(&self) -> u32 {
        self.presets_count.unwrap_or(3)
    }
}

/// Resolves the user's Assetto Corsa Documents directory (`<Documents>\Assetto Corsa`)
/// using Win32 `SHGetKnownFolderPath(FOLDERID_Documents)` with OneDrive/localized fallbacks.
pub fn resolve_ac_documents_dir() -> Option<PathBuf> {
    #[cfg(windows)]
    {
        use windows_sys::Win32::System::Com::CoTaskMemFree;
        use windows_sys::Win32::UI::Shell::{FOLDERID_Documents, SHGetKnownFolderPath};

        let mut raw_ptr: *mut u16 = std::ptr::null_mut();
        let hr = unsafe {
            SHGetKnownFolderPath(&FOLDERID_Documents, 0, std::ptr::null_mut(), &mut raw_ptr)
        };
        if hr == 0 && !raw_ptr.is_null() {
            let mut len = 0usize;
            unsafe {
                while *raw_ptr.add(len) != 0 {
                    len += 1;
                }
                let slice = std::slice::from_raw_parts(raw_ptr, len);
                let docs_str = String::from_utf16_lossy(slice);
                CoTaskMemFree(raw_ptr as *const core::ffi::c_void);
                if !docs_str.trim().is_empty() {
                    return Some(PathBuf::from(docs_str).join("Assetto Corsa"));
                }
            }
        }
    }

    let userprofile = std::env::var("USERPROFILE").ok()?;
    let base = PathBuf::from(userprofile);
    let candidates = [
        base.join("Documents"),
        base.join("OneDrive").join("Documents"),
        base.join("OneDrive").join("Documentos"),
    ];
    for candidate in &candidates {
        let ac_dir = candidate.join("Assetto Corsa");
        if ac_dir.is_dir() {
            return Some(ac_dir);
        }
    }
    for candidate in &candidates {
        if candidate.is_dir() {
            return Some(candidate.join("Assetto Corsa"));
        }
    }
    Some(base.join("Documents").join("Assetto Corsa"))
}

fn is_valid_ac_dir(path: &Path) -> bool {
    path.join("acs.exe").is_file()
        || path.join("AssettoCorsa.exe").is_file()
        || path.join("content").join("cars").is_dir()
}

fn extract_library_paths_from_vdf(vdf_path: &Path) -> Vec<PathBuf> {
    let Ok(content) = fs::read_to_string(vdf_path) else {
        return Vec::new();
    };
    VDF_PATH_RE
        .captures_iter(&content)
        .filter_map(|cap| cap.get(1))
        .map(|m| PathBuf::from(m.as_str().replace("\\\\", "\\")))
        .collect()
}

/// Scans internal and external drives (C: through Z:) and Steam libraryfolders.vdf to locate AC1.
pub fn auto_detect_ac_install_dir() -> Option<PathBuf> {
    let mut visited = HashSet::new();

    for letter in b'C'..=b'Z' {
        let root = PathBuf::from(format!("{}:\\", letter as char));
        if !root.exists() {
            continue;
        }

        let direct_candidates = [
            root.join("SteamLibrary")
                .join("steamapps")
                .join("common")
                .join("assettocorsa"),
            root.join("Steam")
                .join("steamapps")
                .join("common")
                .join("assettocorsa"),
            root.join("Program Files (x86)")
                .join("Steam")
                .join("steamapps")
                .join("common")
                .join("assettocorsa"),
            root.join("Program Files")
                .join("Steam")
                .join("steamapps")
                .join("common")
                .join("assettocorsa"),
            root.join("Games").join("assettocorsa"),
            root.join("assettocorsa"),
        ];

        for candidate in &direct_candidates {
            if visited.insert(candidate.clone()) && is_valid_ac_dir(candidate) {
                return Some(candidate.clone());
            }
        }

        // Check Steam libraryfolders.vdf to locate custom external library names
        let vdf_candidates = [
            root.join("Program Files (x86)")
                .join("Steam")
                .join("steamapps")
                .join("libraryfolders.vdf"),
            root.join("Program Files")
                .join("Steam")
                .join("steamapps")
                .join("libraryfolders.vdf"),
            root.join("Steam")
                .join("steamapps")
                .join("libraryfolders.vdf"),
            root.join("SteamLibrary")
                .join("steamapps")
                .join("libraryfolders.vdf"),
        ];

        for vdf_path in &vdf_candidates {
            if !vdf_path.is_file() {
                continue;
            }
            for lib_root in extract_library_paths_from_vdf(vdf_path) {
                let candidate = lib_root
                    .join("steamapps")
                    .join("common")
                    .join("assettocorsa");
                if visited.insert(candidate.clone()) && is_valid_ac_dir(&candidate) {
                    return Some(candidate);
                }
            }
        }
    }

    None
}

fn derive_acd_key(car_model: &str) -> Option<Vec<u8>> {
    let lower = car_model.trim().to_lowercase();
    let b: Vec<i32> = lower.as_bytes().iter().map(|&c| c as i32).collect();
    let l = b.len();
    if l == 0 {
        return None;
    }

    let k1 = b.iter().copied().sum::<i32>() & 0xff;

    let mut k2: i32 = 0;
    let mut i = 0;
    while i + 1 < l {
        k2 = k2.wrapping_mul(b[i]).wrapping_sub(b[i + 1]);
        i += 2;
    }
    k2 &= 0xff;

    let mut k3: i32 = 0;
    let mut i = 1;
    while i + 3 < l {
        let div = b[i + 1] + 0x1b;
        if div != 0 {
            k3 = (k3.wrapping_mul(b[i]) / div).wrapping_add(-0x1b - b[i - 1]);
        }
        i += 3;
    }
    k3 &= 0xff;

    let k4 = 0x1683_i32.wrapping_sub(b.iter().skip(1).copied().sum::<i32>()) & 0xff;

    let mut k5: i32 = 0x42;
    let mut i = 1;
    while i + 4 < l {
        k5 = (b[i] + 0x0f)
            .wrapping_mul(k5)
            .wrapping_mul(b[i - 1] + 0x0f)
            .wrapping_add(0x16);
        i += 4;
    }
    k5 &= 0xff;

    let mut k6: i32 = 0x65;
    let mut i = 0;
    while i + 2 < l {
        k6 = k6.wrapping_sub(b[i]);
        i += 2;
    }
    k6 &= 0xff;

    let mut k7: i32 = 0xab;
    let mut i = 0;
    while i + 2 < l {
        if b[i] != 0 {
            k7 %= b[i];
        }
        i += 2;
    }
    k7 &= 0xff;

    let mut k8: i32 = 0xab;
    let mut i = 0;
    while i + 1 < l {
        if b[i] != 0 {
            k8 = (k8 / b[i]).wrapping_add(b[i + 1]);
        }
        i += 1;
    }
    k8 &= 0xff;

    Some(format!("{k1}-{k2}-{k3}-{k4}-{k5}-{k6}-{k7}-{k8}").into_bytes())
}

/// Pure-Rust Assetto Corsa `data.acd` extractor with bounds and zero-divisor guards.
pub fn extract_acd_file(acd_path: &Path, car_model: &str, target_file: &str) -> Option<Vec<u8>> {
    let data = fs::read(acd_path).ok()?;
    extract_acd_file_from_bytes(&data, car_model, target_file)
}

pub fn extract_acd_file_from_bytes(
    data: &[u8],
    car_model: &str,
    target_file: &str,
) -> Option<Vec<u8>> {
    let key = derive_acd_key(car_model)?;
    if key.is_empty() {
        return None;
    }

    let mut pos: usize = if data.len() >= 8
        && i32::from_le_bytes([data[0], data[1], data[2], data[3]]) < 0
    {
        8
    } else {
        0
    };

    let target_norm = target_file.trim().replace('\\', "/");

    while pos < data.len() {
        let header_end = pos.checked_add(4)?;
        if header_end > data.len() {
            return None;
        }
        let name_len =
            u32::from_le_bytes([data[pos], data[pos + 1], data[pos + 2], data[pos + 3]]) as usize;
        pos = header_end;
        if name_len == 0 || name_len > MAX_ACD_NAME_LEN {
            return None;
        }

        let name_end = pos.checked_add(name_len)?;
        if name_end > data.len() {
            return None;
        }
        let entry_name = String::from_utf8_lossy(&data[pos..name_end]).replace('\\', "/");
        pos = name_end;

        let len_end = pos.checked_add(4)?;
        if len_end > data.len() {
            return None;
        }
        let file_len =
            u32::from_le_bytes([data[pos], data[pos + 1], data[pos + 2], data[pos + 3]]) as usize;
        pos = len_end;
        if file_len > MAX_ACD_FILE_LEN {
            return None;
        }

        let word_bytes = file_len.checked_mul(4)?;
        let data_end = pos.checked_add(word_bytes)?;
        if data_end > data.len() {
            return None;
        }

        if entry_name.eq_ignore_ascii_case(&target_norm) {
            let mut out = Vec::with_capacity(file_len);
            for i in 0..file_len {
                let off = pos + i * 4;
                let word = u32::from_le_bytes([
                    data[off],
                    data[off + 1],
                    data[off + 2],
                    data[off + 3],
                ]);
                let raw_byte = (word & 0xff) as u8;
                let decrypted = raw_byte.wrapping_sub(key[i % key.len()]);
                out.push(decrypted);
            }
            return Some(out);
        }

        pos = data_end;
    }

    None
}

fn is_clean_ini_value(val: &str) -> bool {
    !val.is_empty()
        && !val
            .chars()
            .any(|c| c.is_control() || c == '\u{FFFD}')
}

fn is_front_compound_section(section: &str) -> bool {
    section == "FRONT"
        || section
            .strip_prefix("FRONT_")
            .is_some_and(|suffix| !suffix.is_empty() && suffix.chars().all(|c| c.is_ascii_digit()))
}

fn parse_tyres_ini_entries(bytes: &[u8]) -> Vec<TyreCompoundInfo> {
    if bytes.is_empty() {
        return Vec::new();
    }
    let text = String::from_utf8_lossy(bytes);
    let mut in_front = false;
    let mut pending_name: Option<String> = None;
    let mut pending_short_name: Option<String> = None;
    let mut section_index: usize = 0;
    let mut seen = HashSet::new();
    let mut entries = Vec::new();

    let flush_section = |in_front: bool,
                         pending_name: &mut Option<String>,
                         pending_short_name: &mut Option<String>,
                         section_index: &mut usize,
                         seen: &mut HashSet<String>,
                         entries: &mut Vec<TyreCompoundInfo>| {
        if !in_front {
            *pending_name = None;
            *pending_short_name = None;
            return;
        }
        let name_opt = pending_name.take();
        let short_opt = pending_short_name.take();
        if let Some(name) = name_opt {
            if is_clean_ini_value(&name) {
                let idx = *section_index;
                *section_index += 1;
                let short_name = short_opt
                    .filter(|s| is_clean_ini_value(s))
                    .unwrap_or_default();
                if seen.insert(name.to_lowercase()) {
                    entries.push(TyreCompoundInfo {
                        index: idx,
                        name,
                        short_name,
                    });
                }
            }
        }
    };

    for raw_line in text.lines() {
        let line = raw_line.trim();
        if line.is_empty() || line.starts_with(';') || line.starts_with('#') {
            continue;
        }
        if line.starts_with('[') && line.ends_with(']') {
            flush_section(
                in_front,
                &mut pending_name,
                &mut pending_short_name,
                &mut section_index,
                &mut seen,
                &mut entries,
            );
            let section = line[1..line.len() - 1].trim().to_uppercase();
            in_front = is_front_compound_section(&section);
            continue;
        }
        if !in_front {
            continue;
        }
        if let Some((key, value)) = line.split_once('=') {
            let trimmed_key = key.trim();
            let cleaned_val = value.split(';').next().unwrap_or("").trim();
            if trimmed_key.eq_ignore_ascii_case("NAME") {
                if !cleaned_val.is_empty() {
                    pending_name = Some(cleaned_val.to_string());
                }
            } else if trimmed_key.eq_ignore_ascii_case("SHORT_NAME") && !cleaned_val.is_empty() {
                pending_short_name = Some(cleaned_val.to_string());
            }
        }
    }

    flush_section(
        in_front,
        &mut pending_name,
        &mut pending_short_name,
        &mut section_index,
        &mut seen,
        &mut entries,
    );

    entries
}

/// Extracts tyre compound entries (`index`, `name`, `short_name`) from unpacked `data/tyres.ini`
/// first, falling back to `data.acd` -> `tyres.ini`.
pub fn discover_car_compound_entries(ac_install_dir: &str, car_model: &str) -> DiscoveredCompounds {
    if ac_install_dir.trim().is_empty() || car_model.trim().is_empty() {
        return DiscoveredCompounds {
            compounds: Vec::new(),
            entries: Vec::new(),
            quality: DataQuality::Unavailable,
            reason: "Ruta de instalación de Assetto Corsa no configurada.".to_string(),
        };
    }

    let car_dir = Path::new(ac_install_dir)
        .join("content")
        .join("cars")
        .join(car_model);
    let tyres_ini = car_dir.join("data").join("tyres.ini");
    let data_acd = car_dir.join("data.acd");

    if tyres_ini.is_file() {
        if let Ok(bytes) = fs::read(&tyres_ini) {
            let entries = parse_tyres_ini_entries(&bytes);
            if !entries.is_empty() {
                let compounds = entries.iter().map(|e| e.name.clone()).collect();
                return DiscoveredCompounds {
                    compounds,
                    entries,
                    quality: DataQuality::Live,
                    reason: "Leído de data/tyres.ini.".to_string(),
                };
            }
        }
    }

    if data_acd.is_file() {
        if let Some(bytes) = extract_acd_file(&data_acd, car_model, "tyres.ini") {
            let entries = parse_tyres_ini_entries(&bytes);
            if !entries.is_empty() {
                let compounds = entries.iter().map(|e| e.name.clone()).collect();
                return DiscoveredCompounds {
                    compounds,
                    entries,
                    quality: DataQuality::Live,
                    reason: "Leído de data.acd (tyres.ini).".to_string(),
                };
            }
            return DiscoveredCompounds {
                compounds: Vec::new(),
                entries: Vec::new(),
                quality: DataQuality::Unavailable,
                reason: "tyres.ini en data.acd no contiene secciones FRONT legibles (posible cifrado CSP).".to_string(),
            };
        }
        return DiscoveredCompounds {
            compounds: Vec::new(),
            entries: Vec::new(),
            quality: DataQuality::Unavailable,
            reason: "No se pudo extraer tyres.ini desde data.acd.".to_string(),
        };
    }

    if tyres_ini.is_file() {
        return DiscoveredCompounds {
            compounds: Vec::new(),
            entries: Vec::new(),
            quality: DataQuality::Unavailable,
            reason: "tyres.ini no contiene secciones FRONT con NAME.".to_string(),
        };
    }

    DiscoveredCompounds {
        compounds: Vec::new(),
        entries: Vec::new(),
        quality: DataQuality::Unavailable,
        reason: "No se encontró data/tyres.ini ni data.acd para este vehículo.".to_string(),
    }
}

pub fn read_pitstop_ini(ac_install_dir: &str) -> PitStopIniSettings {
    if ac_install_dir.trim().is_empty() {
        return PitStopIniSettings::default();
    }
    let root = Path::new(ac_install_dir).join("system").join("cfg");
    let primary_path = root.join("pitstop.ini");
    let legacy_path = root.join("pitstop").join("pitstop.ini");
    let ini_path = if primary_path.is_file() {
        primary_path
    } else if legacy_path.is_file() {
        legacy_path
    } else {
        return PitStopIniSettings::default();
    };

    let Ok(bytes) = fs::read(&ini_path) else {
        return PitStopIniSettings {
            exists: true,
            ..Default::default()
        };
    };
    let text = String::from_utf8_lossy(&bytes);
    let mut in_section = false;
    let mut settings = PitStopIniSettings {
        exists: true,
        ..Default::default()
    };

    for raw_line in text.lines() {
        let line = raw_line.trim();
        if line.is_empty() || line.starts_with(';') || line.starts_with('#') {
            continue;
        }
        if line.starts_with('[') && line.ends_with(']') {
            let sec = line[1..line.len() - 1].trim();
            in_section =
                sec.eq_ignore_ascii_case("SETTINGS") || sec.eq_ignore_ascii_case("PITSTOP");
            continue;
        }
        if !in_section {
            continue;
        }
        if let Some((key, value)) = line.split_once('=') {
            let trimmed_key = key.trim();
            let trimmed_val = value.split(';').next().unwrap_or("").trim();
            if trimmed_key.eq_ignore_ascii_case("AUTO_APP_ON_PITLANE") {
                settings.auto_app_on_pitlane = match trimmed_val {
                    "1" => Some(true),
                    "0" => Some(false),
                    _ => None,
                };
            } else if trimmed_key.eq_ignore_ascii_case("USE_MOUSE_PITSTOP") {
                settings.use_mouse_pitstop = match trimmed_val {
                    "1" => Some(true),
                    "0" => Some(false),
                    _ => None,
                };
            } else if trimmed_key.eq_ignore_ascii_case("PRESETS_COUNT") {
                if let Ok(count) = trimmed_val.parse::<u32>() {
                    settings.presets_count = Some(count);
                }
            }
        }
    }

    settings
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn unique_temp_dir(prefix: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("{prefix}_{nanos}"));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn build_synthetic_acd(car_model: &str, files: &[(&str, &[u8])], with_neg_header: bool) -> Vec<u8> {
        let key = derive_acd_key(car_model).expect("valid key");
        let mut buf = Vec::new();
        if with_neg_header {
            buf.extend_from_slice(&(-1111_i32).to_le_bytes());
            buf.extend_from_slice(&(1234_i32).to_le_bytes());
        }
        for (name, content) in files {
            let name_bytes = name.as_bytes();
            buf.extend_from_slice(&(name_bytes.len() as u32).to_le_bytes());
            buf.extend_from_slice(name_bytes);
            buf.extend_from_slice(&(content.len() as u32).to_le_bytes());
            for (i, &b) in content.iter().enumerate() {
                let enc = b.wrapping_add(key[i % key.len()]) as u32;
                buf.extend_from_slice(&enc.to_le_bytes());
            }
        }
        buf
    }

    #[test]
    fn parses_unpacked_tyres_ini_and_pitstop_ini_variants() {
        let root = unique_temp_dir("fda_ac_data");
        let open_dir = root.join("content/cars/car_open/data");
        fs::create_dir_all(&open_dir).unwrap();
        fs::write(
            open_dir.join("tyres.ini"),
            "[FRONT]\nNAME=Slick Soft\nSHORT_NAME=S\n[REAR]\nNAME=Slick Soft\n[FRONT_1]\nSHORT_NAME=M\nNAME=Slick Medium ; race\n[FRONT_2]\nNAME=Slick Hard\nSHORT_NAME=H\n",
        )
        .unwrap();

        let open = discover_car_compound_entries(root.to_str().unwrap(), "car_open");
        assert_eq!(open.quality, DataQuality::Live);
        assert_eq!(open.compounds, vec!["Slick Soft", "Slick Medium", "Slick Hard"]);
        assert_eq!(
            open.entries,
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
                    name: "Slick Hard".into(),
                    short_name: "H".into(),
                },
            ]
        );

        // Primary AC1 path: system/cfg/pitstop.ini [SETTINGS]
        let cfg_dir = root.join("system/cfg");
        fs::create_dir_all(&cfg_dir).unwrap();
        fs::write(
            cfg_dir.join("pitstop.ini"),
            "[SETTINGS]\nUSE_MOUSE_PITSTOP=0\nAUTO_APP_ON_PITLANE=1\nPRESETS_COUNT=3\n",
        )
        .unwrap();
        let pit_ini = read_pitstop_ini(root.to_str().unwrap());
        assert!(pit_ini.exists);
        assert_eq!(pit_ini.auto_app_on_pitlane, Some(true));
        assert_eq!(pit_ini.use_mouse_pitstop, Some(false));
        assert_eq!(pit_ini.presets_count, Some(3));
        assert_eq!(pit_ini.effective_presets_count(), 3);

        // Legacy fallback path: system/cfg/pitstop/pitstop.ini [PITSTOP]
        fs::remove_file(cfg_dir.join("pitstop.ini")).unwrap();
        let legacy_dir = cfg_dir.join("pitstop");
        fs::create_dir_all(&legacy_dir).unwrap();
        fs::write(
            legacy_dir.join("pitstop.ini"),
            "[PITSTOP]\nAUTO_APP_ON_PITLANE=0\nUSE_MOUSE_PITSTOP=1\n",
        )
        .unwrap();
        let legacy_ini = read_pitstop_ini(root.to_str().unwrap());
        assert!(legacy_ini.exists);
        assert_eq!(legacy_ini.auto_app_on_pitlane, Some(false));
        assert_eq!(legacy_ini.use_mouse_pitstop, Some(true));
        assert_eq!(legacy_ini.presets_count, None);
        assert_eq!(legacy_ini.effective_presets_count(), 3);

        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn extracts_synthetic_data_acd_and_handles_edge_cases() {
        let root = unique_temp_dir("fda_acd_synth");
        let car_model = "ks_ferrari_488_gt3";
        let car_dir = root.join("content/cars").join(car_model);
        fs::create_dir_all(&car_dir).unwrap();

        let tyres_content = b"[HEADER]\nVERSION=10\n[FRONT]\nNAME=Soft\nSHORT_NAME=S\n[FRONT_1]\nNAME=Medium\nSHORT_NAME=M\n[FRONT_2]\nNAME=Wet\nSHORT_NAME=W\n";
        let acd_bytes = build_synthetic_acd(
            car_model,
            &[("car.ini", b"[INFO]\nSCREEN_NAME=488\n"), ("tyres.ini", tyres_content)],
            true,
        );
        fs::write(car_dir.join("data.acd"), &acd_bytes).unwrap();

        let discovered = discover_car_compound_entries(root.to_str().unwrap(), car_model);
        assert_eq!(discovered.quality, DataQuality::Live);
        assert_eq!(discovered.compounds, vec!["Soft", "Medium", "Wet"]);
        assert_eq!(discovered.entries.len(), 3);
        assert_eq!(discovered.entries[1].index, 1);
        assert_eq!(discovered.entries[1].short_name, "M");

        // Zero-divisor & empty car model guards must not panic; wrong key produces no valid compounds
        assert!(extract_acd_file_from_bytes(&acd_bytes, "", "tyres.ini").is_none());
        let zero_div_bytes =
            extract_acd_file_from_bytes(&acd_bytes, "\0\0\0\0", "tyres.ini").unwrap_or_default();
        assert!(parse_tyres_ini_entries(&zero_div_bytes).is_empty());

        // Truncated & oversized header bounds checks must return None cleanly
        assert!(extract_acd_file_from_bytes(b"packed", car_model, "tyres.ini").is_none());
        let mut bad_name_len = Vec::new();
        bad_name_len.extend_from_slice(&99999_u32.to_le_bytes());
        assert!(extract_acd_file_from_bytes(&bad_name_len, car_model, "tyres.ini").is_none());

        let mut bad_file_len = Vec::new();
        bad_file_len.extend_from_slice(&9_u32.to_le_bytes());
        bad_file_len.extend_from_slice(b"tyres.ini");
        bad_file_len.extend_from_slice(&(MAX_ACD_FILE_LEN as u32 + 1).to_le_bytes());
        assert!(extract_acd_file_from_bytes(&bad_file_len, car_model, "tyres.ini").is_none());

        // CSP-encrypted / garbage tyres.ini inside valid ACD returns empty cleanly without garbage strings
        let csp_car = "csp_encrypted_car";
        let csp_dir = root.join("content/cars").join(csp_car);
        fs::create_dir_all(&csp_dir).unwrap();
        let garbage_acd = build_synthetic_acd(
            csp_car,
            &[("tyres.ini", &[0x01, 0x02, 0x00, 0xFF, 0xFE, 0x10])],
            false,
        );
        fs::write(csp_dir.join("data.acd"), &garbage_acd).unwrap();
        let csp_res = discover_car_compound_entries(root.to_str().unwrap(), csp_car);
        assert_eq!(csp_res.quality, DataQuality::Unavailable);
        assert!(csp_res.entries.is_empty());

        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn resolves_ac_documents_dir_safely() {
        if let Some(dir) = resolve_ac_documents_dir() {
            assert_eq!(
                dir.file_name().and_then(|s| s.to_str()),
                Some("Assetto Corsa")
            );
        }
    }

    #[test]
    fn real_ac1_install_compounds_and_pitstop_ini_if_present() {
        let ac_dir = r"E:\SteamLibrary\steamapps\common\assettocorsa";
        if !Path::new(ac_dir).join("content").join("cars").is_dir() {
            return;
        }
        let pit_ini = read_pitstop_ini(ac_dir);
        assert!(pit_ini.exists);
        assert_eq!(pit_ini.use_mouse_pitstop, Some(false));
        assert_eq!(pit_ini.effective_presets_count(), 3);

        for car in [
            "abarth500",
            "rss_gtm_protech_p92_f6",
            "f1_2026_F_sf_26",
            "ks_mclaren_650_gt3",
        ] {
            let car_path = Path::new(ac_dir).join("content").join("cars").join(car);
            if !car_path.is_dir() {
                continue;
            }
            let res = discover_car_compound_entries(ac_dir, car);
            assert_eq!(
                res.quality,
                DataQuality::Live,
                "Expected Live compounds for {car}, got reason: {}",
                res.reason
            );
            assert!(!res.entries.is_empty(), "Expected entries for {car}");
        }
    }

    #[test]
    fn extracts_steam_library_paths_from_vdf() {
        let root = unique_temp_dir("fda_vdf");
        let vdf = root.join("libraryfolders.vdf");
        fs::write(
            &vdf,
            "\"libraryfolders\" { \"0\" { \"path\" \"E:\\\\SteamLibrary\" } }",
        )
        .unwrap();
        let libs = extract_library_paths_from_vdf(&vdf);
        assert_eq!(libs, vec![PathBuf::from(r"E:\SteamLibrary")]);
        let _ = fs::remove_dir_all(root);
    }
}
