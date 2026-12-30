//! External editable Spanish race-radio dialogue catalog (`dialogues_es.json`)
//! with hot-reload on file modification, anti-repetition rotation, and safe placeholder rendering.

use std::collections::{BTreeMap, HashMap};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, Instant, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

use crate::core::models::SessionType;

const HOT_RELOAD_CHECK_INTERVAL: Duration = Duration::from_millis(1500);
const CURRENT_CATALOG_VERSION: u32 = 1;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RadioBrevity {
    RaceConcise,
    Detailed,
}

impl RadioBrevity {
    pub fn from_setting(raw: &str) -> Self {
        if raw.trim().eq_ignore_ascii_case("detailed") {
            Self::Detailed
        } else {
            Self::RaceConcise
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub struct DialogueContext {
    pub brevity: RadioBrevity,
    pub position: i32,
    pub session_type: SessionType,
}

impl DialogueContext {
    pub fn is_race(&self) -> bool {
        self.session_type == SessionType::Race
    }

    pub fn is_leader(&self) -> bool {
        self.position == 1 && self.is_race()
    }

    pub fn is_practice_like(&self) -> bool {
        matches!(
            self.session_type,
            SessionType::Practice | SessionType::Qualify | SessionType::Hotlap | SessionType::TimeAttack
        )
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct DialogueVariantSet {
    #[serde(default)]
    pub concise: Vec<String>,
    #[serde(default)]
    pub detailed: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub leader_concise: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub leader_detailed: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub practice_concise: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub practice_detailed: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DialogueCatalogFile {
    pub version: u32,
    pub description: String,
    pub templates: BTreeMap<String, DialogueVariantSet>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DialogueCatalogStatus {
    pub file_path: String,
    pub loaded_keys: usize,
    pub variant_count: usize,
    pub using_fallback: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub warning: Option<String>,
}

struct CatalogInner {
    file_path: Option<PathBuf>,
    templates: BTreeMap<String, DialogueVariantSet>,
    last_mtime_ms: u128,
    last_checked: Instant,
    last_indices: HashMap<String, usize>,
    using_fallback: bool,
    warning: Option<String>,
}

pub struct DialogueCatalog {
    inner: Mutex<CatalogInner>,
}

impl Default for DialogueCatalog {
    fn default() -> Self {
        Self::in_memory()
    }
}

impl DialogueCatalog {
    pub fn in_memory() -> Self {
        Self {
            inner: Mutex::new(CatalogInner {
                file_path: None,
                templates: builtin_default_templates(),
                last_mtime_ms: 0,
                last_checked: Instant::now(),
                last_indices: HashMap::new(),
                using_fallback: false,
                warning: None,
            }),
        }
    }

    pub fn load_or_create(config_dir: &Path) -> Self {
        let file_path = config_dir.join("dialogues_es.json");
        let defaults = builtin_default_templates();

        if !file_path.is_file() {
            let _ = fs::create_dir_all(config_dir);
            let default_doc = DialogueCatalogFile {
                version: CURRENT_CATALOG_VERSION,
                description: "Catálogo editable de diálogos en español para FDA Race Engineer. Puedes añadir o modificar variantes manteniendo los marcadores {variable}.".to_string(),
                templates: defaults.clone(),
            };
            if let Ok(pretty) = serde_json::to_string_pretty(&default_doc) {
                let _ = fs::write(&file_path, pretty);
            }
        }

        let catalog = Self {
            inner: Mutex::new(CatalogInner {
                file_path: Some(file_path),
                templates: defaults,
                last_mtime_ms: 0,
                last_checked: Instant::now() - HOT_RELOAD_CHECK_INTERVAL,
                last_indices: HashMap::new(),
                using_fallback: false,
                warning: None,
            }),
        };
        let _ = catalog.reload();
        catalog
    }

    pub fn file_path(&self) -> Option<PathBuf> {
        self.inner.lock().ok().and_then(|g| g.file_path.clone())
    }

    pub fn reload(&self) -> DialogueCatalogStatus {
        let Ok(mut guard) = self.inner.lock() else {
            return DialogueCatalogStatus {
                file_path: String::new(),
                loaded_keys: 0,
                variant_count: 0,
                using_fallback: true,
                warning: Some("Catálogo ocupado.".to_string()),
            };
        };
        reload_locked(&mut guard);
        status_from_guard(&guard)
    }

    pub fn status(&self) -> DialogueCatalogStatus {
        let Ok(mut guard) = self.inner.lock() else {
            return DialogueCatalogStatus {
                file_path: String::new(),
                loaded_keys: 0,
                variant_count: 0,
                using_fallback: true,
                warning: None,
            };
        };
        maybe_hot_reload_locked(&mut guard);
        status_from_guard(&guard)
    }

    pub fn render(
        &self,
        key: &str,
        ctx: DialogueContext,
        vars: &[(&str, &str)],
        fallback_template: &str,
    ) -> String {
        let template = {
            let Ok(mut guard) = self.inner.lock() else {
                return apply_placeholders(fallback_template, vars);
            };
            maybe_hot_reload_locked(&mut guard);

            if let Some(set) = guard.templates.get(key) {
                let pool = select_variant_pool(set, ctx);
                if !pool.is_empty() {
                    let prev = guard.last_indices.get(key).copied();
                    let next_idx = match prev {
                        Some(p) if pool.len() > 1 => (p + 1) % pool.len(),
                        _ => 0,
                    };
                    let chosen = pool[next_idx].clone();
                    guard.last_indices.insert(key.to_string(), next_idx);
                    chosen
                } else {
                    fallback_template.to_string()
                }
            } else {
                fallback_template.to_string()
            }
        };

        apply_placeholders(&template, vars)
    }
}

fn select_variant_pool(set: &DialogueVariantSet, ctx: DialogueContext) -> &[String] {
    let want_detailed = ctx.brevity == RadioBrevity::Detailed;
    if ctx.is_leader() {
        if want_detailed && !set.leader_detailed.is_empty() {
            return &set.leader_detailed;
        }
        if !want_detailed && !set.leader_concise.is_empty() {
            return &set.leader_concise;
        }
    }
    if ctx.is_practice_like() {
        if want_detailed && !set.practice_detailed.is_empty() {
            return &set.practice_detailed;
        }
        if !want_detailed && !set.practice_concise.is_empty() {
            return &set.practice_concise;
        }
    }
    if want_detailed {
        if !set.detailed.is_empty() {
            &set.detailed
        } else {
            &set.concise
        }
    } else if !set.concise.is_empty() {
        &set.concise
    } else {
        &set.detailed
    }
}

fn apply_placeholders(template: &str, vars: &[(&str, &str)]) -> String {
    let mut out = template.to_string();
    for &(name, val) in vars {
        let token = format!("{{{name}}}");
        if out.contains(&token) {
            out = out.replace(&token, val);
        }
    }
    out
}

fn file_mtime_ms(path: &Path) -> u128 {
    fs::metadata(path)
        .ok()
        .and_then(|m| m.modified().ok())
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map(|d| d.as_millis())
        .unwrap_or(0)
}

fn maybe_hot_reload_locked(guard: &mut CatalogInner) {
    let Some(ref path) = guard.file_path else {
        return;
    };
    if guard.last_checked.elapsed() < HOT_RELOAD_CHECK_INTERVAL {
        return;
    }
    guard.last_checked = Instant::now();
    let mtime = file_mtime_ms(path);
    if mtime != 0 && mtime != guard.last_mtime_ms {
        reload_locked(guard);
    }
}

fn reload_locked(guard: &mut CatalogInner) {
    let defaults = builtin_default_templates();
    guard.last_checked = Instant::now();

    let Some(ref path) = guard.file_path else {
        guard.templates = defaults;
        guard.using_fallback = false;
        guard.warning = None;
        return;
    };

    let mtime = file_mtime_ms(path);
    let raw = match fs::read_to_string(path) {
        Ok(content) => content,
        Err(err) => {
            guard.templates = defaults;
            guard.using_fallback = true;
            guard.warning = Some(format!("No se pudo leer dialogues_es.json: {err}"));
            return;
        }
    };

    match serde_json::from_str::<DialogueCatalogFile>(&raw) {
        Ok(parsed) => {
            let mut merged = defaults;
            for (k, v) in parsed.templates {
                let has_any = !v.concise.is_empty()
                    || !v.detailed.is_empty()
                    || !v.leader_concise.is_empty()
                    || !v.leader_detailed.is_empty()
                    || !v.practice_concise.is_empty()
                    || !v.practice_detailed.is_empty();
                if has_any {
                    merged.insert(k, v);
                }
            }
            guard.templates = merged;
            guard.last_mtime_ms = mtime;
            guard.using_fallback = false;
            guard.warning = None;
        }
        Err(err) => {
            guard.templates = defaults;
            guard.last_mtime_ms = mtime;
            guard.using_fallback = true;
            guard.warning = Some(format!(
                "JSON inválido en dialogues_es.json (usando catálogo base): {err}"
            ));
        }
    }
}

fn status_from_guard(guard: &CatalogInner) -> DialogueCatalogStatus {
    let variant_count: usize = guard
        .templates
        .values()
        .map(|s| {
            s.concise.len()
                + s.detailed.len()
                + s.leader_concise.len()
                + s.leader_detailed.len()
                + s.practice_concise.len()
                + s.practice_detailed.len()
        })
        .sum();
    DialogueCatalogStatus {
        file_path: guard
            .file_path
            .as_ref()
            .map(|p| p.to_string_lossy().into_owned())
            .unwrap_or_default(),
        loaded_keys: guard.templates.len(),
        variant_count,
        using_fallback: guard.using_fallback,
        warning: guard.warning.clone(),
    }
}

fn sv(items: &[&str]) -> Vec<String> {
    items.iter().map(|s| (*s).to_string()).collect()
}

pub fn builtin_default_templates() -> BTreeMap<String, DialogueVariantSet> {
    let mut m = BTreeMap::new();

    m.insert(
        "fuel_with_burn".to_string(),
        DialogueVariantSet {
            concise: sv(&[
                "Llevas {fuel} L, consumo {avg_burn} L/vta. Autonomía segura: {laps_safe} vueltas.",
                "Combustible en {fuel} L ({avg_burn} L/vta). Tienes {laps_safe} vueltas seguras.",
                "Quedan {fuel} litros, quemando {avg_burn} por vuelta: {laps_safe} vueltas con margen.",
            ]),
            detailed: sv(&[
                "Llevas {fuel} litros de {max_fuel}. Consumo medio {avg_burn} litros por vuelta{burn_note}. Autonomía segura: {laps_safe} vueltas.",
                "Depósito en {fuel} de {max_fuel} litros, media de {avg_burn} L/vta{burn_note}. Llegas con seguridad a {laps_safe} vueltas.",
            ]),
            leader_concise: sv(&[
                "Liderando con {fuel} L ({avg_burn} L/vta). Autonomía segura: {laps_safe} vueltas, controla el ritmo.",
                "En punta con {fuel} litros y {laps_safe} vueltas seguras. Consumo {avg_burn} L/vta.",
            ]),
            practice_detailed: sv(&[
                "En práctica llevas {fuel} de {max_fuel} L, media {avg_burn} L/vta{burn_note}. Te da para {laps_safe} vueltas seguras.",
            ]),
            ..Default::default()
        },
    );

    m.insert(
        "laps_remaining".to_string(),
        DialogueVariantSet {
            concise: sv(&[
                "Autonomía: {laps_safe} vueltas seguras ({laps_raw} al límite).{race_rem}",
                "Tienes gasolina para {laps_safe} vueltas con margen, {laps_raw} apurando.{race_rem}",
            ]),
            detailed: sv(&[
                "Puedes hacer {laps_raw} vueltas al límite, o {laps_safe} vueltas manteniendo {margin} vueltas de margen.{race_rem}",
                "Con tu consumo actual alcanzas {laps_safe} vueltas seguras (margen de {margin} vtas) y {laps_raw} al límite absoluto.{race_rem}",
            ]),
            ..Default::default()
        },
    );

    m.insert(
        "pit_rec_stop".to_string(),
        DialogueVariantSet {
            concise: sv(&[
                "Box recomendado en vuelta {lap}, añade {add_l} litros.",
                "Entra en vuelta {lap} y carga {add_l} litros.",
                "Plan óptimo: parada en vuelta {lap} con +{add_l} litros.",
            ]),
            detailed: sv(&[
                "Recomiendo entrar a boxes en la vuelta {lap} y añadir {add_l} litros para completar la carrera con tu margen de seguridad.",
                "La ventana óptima te sitúa parando en vuelta {lap} con {add_l} litros adicionales para cruzar meta cubierto.",
            ]),
            leader_concise: sv(&[
                "Defendiendo P1: entra en vuelta {lap} y carga {add_l} litros.",
            ]),
            ..Default::default()
        },
    );

    m.insert(
        "pit_rec_covered".to_string(),
        DialogueVariantSet {
            concise: sv(&[
                "Cubierto de gasolina (+{delta} L). No necesitas parar por combustible.",
                "Vas sobrado por {delta} litros; llega hasta el final sin repostar.",
            ]),
            detailed: sv(&[
                "No necesitas parar por combustible; tienes un margen positivo de {delta} litros sobre lo necesario para terminar.",
            ]),
            leader_concise: sv(&[
                "Lideras cubierto (+{delta} L de margen). Sigue en pista sin parar por gasolina.",
            ]),
            ..Default::default()
        },
    );

    m.insert(
        "position_status".to_string(),
        DialogueVariantSet {
            concise: sv(&[
                "Vas P{pos}, vuelta {lap}{total_suffix}.",
                "Posición {pos}, cursando vuelta {lap}{total_suffix}.",
            ]),
            detailed: sv(&[
                "Vas en posición {pos}, vuelta {lap}{total_suffix}. Mantén el foco y limpia cada salida.",
            ]),
            leader_concise: sv(&[
                "Lideras en P1, vuelta {lap}{total_suffix}. Cabeza fría.",
                "Vas primero en pista, vuelta {lap}{total_suffix}.",
            ]),
            leader_detailed: sv(&[
                "Lideras la carrera en P1, vuelta {lap}{total_suffix}. Controla temperaturas y gestiona la ventaja.",
            ]),
            practice_concise: sv(&[
                "Estás P{pos} en la tabla, vuelta {lap}.",
            ]),
            ..Default::default()
        },
    );

    m.insert(
        "pace_trend".to_string(),
        DialogueVariantSet {
            concise: sv(&[
                "Última {last}, ritmo {trend} ({delta} s). Mejor {best}.",
                "Crono {last} ({delta} s vs media), tendencia {trend}. Mejor {best}.",
            ]),
            detailed: sv(&[
                "Última vuelta {last}, ritmo {trend} ({delta} s respecto a tus últimas vueltas). Tu mejor vuelta de sesión es {best}.",
                "Vienes {trend}: última en {last} ({delta} s frente a tu media reciente), mejor registro {best}.",
            ]),
            leader_concise: sv(&[
                "En punta marcando {last}, ritmo {trend} ({delta} s). Mejor {best}.",
            ]),
            ..Default::default()
        },
    );

    m.insert(
        "tyre_pressures".to_string(),
        DialogueVariantSet {
            concise: sv(&[
                "Presiones {compound}: delante {fl}/{fr}, detrás {rl}/{rr} PSI.",
                "PSI actuales ({compound}): DI {fl}, DD {fr}, TI {rl}, TD {rr}.",
            ]),
            detailed: sv(&[
                "Presiones en caliente ({compound}): delantera izquierda {fl}, delantera derecha {fr}, trasera izquierda {rl}, trasera derecha {rr} PSI.{note}",
            ]),
            ..Default::default()
        },
    );

    m.insert(
        "track_conditions".to_string(),
        DialogueVariantSet {
            concise: sv(&[
                "Pista {road_temp} °C, aire {air_temp} °C, grip {grip}%.{wind_short}",
                "Asfalto a {road_temp} °C y grip al {grip}% (aire {air_temp} °C).{wind_short}",
            ]),
            detailed: sv(&[
                "Condiciones de pista: asfalto a {road_temp} °C, ambiente {air_temp} °C, agarre de superficie al {grip}%.{wind_detail}",
            ]),
            ..Default::default()
        },
    );

    m.insert(
        "segment_time_loss".to_string(),
        DialogueVariantSet {
            concise: sv(&[
                "Pierdes más en {segment}{corner_tag}: +{loss_s} s.{speed_note}",
                "Tu mayor pérdida está en {segment}{corner_tag} (+{loss_s} s).{speed_note}",
            ]),
            detailed: sv(&[
                "El segmento donde más tiempo pierdes es {segment}{corner_tag} con +{loss_s} s frente a {ref_label}.{speed_note}",
            ]),
            ..Default::default()
        },
    );

    m.insert(
        "track_benchmark".to_string(),
        DialogueVariantSet {
            concise: sv(&[
                "Récord {pb}{setup_tag}. Teórico {theoretical} (potencial {potential_s} s).",
                "Tu PB es {pb}{setup_tag}; mejor teórico {theoretical}, margen {potential_s} s.",
            ]),
            detailed: sv(&[
                "Tu récord aquí es {pb}{setup_tag}. Tu Mejor Teórico histórico está en {theoretical}, así que tienes {potential_s} segundos de potencial de pilotaje.",
            ]),
            ..Default::default()
        },
    );

    m.insert(
        "radio_silence_on".to_string(),
        DialogueVariantSet {
            concise: sv(&[
                "Copiado, silencio en radio {scope}. Solo te aviso ante alertas críticas.",
                "Entendido, mantengo radio cerrada {scope}.",
            ]),
            detailed: sv(&[
                "Copiado piloto, silencio en radio activado {scope}. Solo interrumpiré si surge una alerta crítica o si me llamas por PTT.",
            ]),
            ..Default::default()
        },
    );

    m.insert(
        "radio_silence_off".to_string(),
        DialogueVariantSet {
            concise: sv(&[
                "Radio activa de nuevo. Te escucho.",
                "Copiado, vuelvo a estar activo en radio.",
            ]),
            detailed: sv(&[
                "Radio reactivada por completo. Vuelvo a informarte con normalidad durante la sesión.",
            ]),
            ..Default::default()
        },
    );

    m.insert(
        "optimal_strategy".to_string(),
        DialogueVariantSet {
            concise: sv(&[
                "Óptima: {best_label}.{pit_summary}{runner_up}",
                "Mejor plan: {best_label}.{pit_summary}{runner_up}",
            ]),
            detailed: sv(&[
                "La estrategia óptima es {best_label}.{pit_summary}{runner_up}",
            ]),
            ..Default::default()
        },
    );

    m.insert(
        "fuel_save_viable".to_string(),
        DialogueVariantSet {
            concise: sv(&[
                "Ahorra {save_l} L/vta (objetivo {target_l} L/vta por {laps} vtas) y te ahorras una parada (+{gain_s} s).",
            ]),
            detailed: sv(&[
                "Faltan {deficit_l} litros: haciendo lift & coast a {target_l} L/vta (-{save_l} L/vta durante {laps} vueltas) evitas una parada completa y ganas {gain_s} segundos netos.",
            ]),
            ..Default::default()
        },
    );

    m.insert(
        "tyre_stint_life".to_string(),
        DialogueVariantSet {
            concise: sv(&[
                "Rueda limitante {wheel} al {life_pct}%: quedan ~{laps_left} vueltas seguras.{drift_note}",
            ]),
            detailed: sv(&[
                "La rueda que más sufre es {wheel} con {life_pct}% de vida restante; estimo {laps_left} vueltas antes del umbral de caída.{drift_note}",
            ]),
            ..Default::default()
        },
    );

    m
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn creates_loads_rotates_and_falls_back_cleanly() {
        let dir = std::env::temp_dir().join(format!("fda_dialogues_test_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let cat = DialogueCatalog::load_or_create(&dir);
        let st = cat.status();
        assert!(!st.using_fallback);
        assert!(st.loaded_keys >= 10);
        assert!(Path::new(&st.file_path).is_file());

        let ctx_concise = DialogueContext {
            brevity: RadioBrevity::RaceConcise,
            position: 4,
            session_type: SessionType::Race,
        };
        let vars = &[
            ("fuel", "32.5"),
            ("max_fuel", "100"),
            ("avg_burn", "3.10"),
            ("burn_note", ""),
            ("laps_safe", "9.5"),
        ];
        let r1 = cat.render("fuel_with_burn", ctx_concise, vars, "fallback");
        let r2 = cat.render("fuel_with_burn", ctx_concise, vars, "fallback");
        assert!(r1.contains("32.5"));
        assert_ne!(r1, r2, "anti-repetition must rotate variants");

        // Leader contextual override
        let ctx_leader = DialogueContext {
            brevity: RadioBrevity::RaceConcise,
            position: 1,
            session_type: SessionType::Race,
        };
        let leader_msg = cat.render("position_status", ctx_leader, &[("pos", "1"), ("lap", "8"), ("total_suffix", " de 20")], "fb");
        assert!(leader_msg.to_lowercase().contains("lideras") || leader_msg.to_lowercase().contains("primero"));

        // Corrupt JSON must fall back without crashing
        fs::write(cat.file_path().unwrap(), "{ invalid json").unwrap();
        let err_status = cat.reload();
        assert!(err_status.using_fallback);
        assert!(err_status.warning.is_some());
        let safe = cat.render("fuel_with_burn", ctx_concise, vars, "fallback");
        assert!(safe.contains("32.5"));

        let _ = fs::remove_dir_all(&dir);
    }
}
