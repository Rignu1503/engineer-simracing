//! JSON-backed configuration store persisted under %APPDATA%\FDA Race Engineer\config\.

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::RwLock;

use crate::core::errors::DomainError;
use crate::core::models::{AppSettings, CarProfile, CURRENT_CONFIG_VERSION};

const MAX_CACHED_CAR_PROFILES: usize = 512;

pub fn default_app_data_dir() -> PathBuf {
    if let Ok(appdata) = std::env::var("APPDATA") {
        let dir = PathBuf::from(appdata).join("FDA Race Engineer");
        if fs::create_dir_all(&dir).is_ok() {
            return dir;
        }
    }
    PathBuf::from("data")
}

pub struct ConfigStore {
    settings_path: PathBuf,
    cars_path: PathBuf,
    car_profiles_cache: RwLock<Option<HashMap<String, CarProfile>>>,
}

impl ConfigStore {
    pub fn new(config_dir: impl AsRef<Path>) -> Result<Self, DomainError> {
        let dir = config_dir.as_ref();
        fs::create_dir_all(dir)
            .map_err(|e| DomainError::Configuration(format!("No se pudo crear {dir:?}: {e}")))?;
        Ok(Self {
            settings_path: dir.join("settings.json"),
            cars_path: dir.join("car_profiles.json"),
            car_profiles_cache: RwLock::new(None),
        })
    }

    pub fn config_dir(&self) -> &Path {
        self.settings_path
            .parent()
            .unwrap_or_else(|| Path::new("."))
    }

    pub fn load_settings(&self) -> Result<AppSettings, DomainError> {
        if !self.settings_path.is_file() {
            let defaults = AppSettings::default();
            self.save_settings(&defaults)?;
            return Ok(defaults);
        }
        let raw = fs::read_to_string(&self.settings_path)
            .map_err(|e| DomainError::Configuration(format!("Error leyendo configuración: {e}")))?;
        let mut loaded: AppSettings = serde_json::from_str(&raw)
            .map_err(|e| DomainError::Configuration(format!("Configuración inválida: {e}")))?;

        // Migrate legacy v1 config ("base" default) to v2 ("auto" -> prefers Small Q5_1 when installed).
        if loaded.config_version < CURRENT_CONFIG_VERSION {
            if loaded.stt_model.eq_ignore_ascii_case("base") {
                loaded.stt_model = "auto".to_string();
            }
            loaded.config_version = CURRENT_CONFIG_VERSION;
            let _ = self.save_settings(&loaded);
        }
        loaded.mic_gain_boost_db = loaded.mic_gain_boost_db.clamp(0.0, 18.0);
        loaded.llm_max_tokens = loaded.llm_max_tokens.clamp(32, 220);
        loaded.llm_timeout_ms = loaded.llm_timeout_ms.clamp(800, 8000);
        Ok(loaded)
    }

    pub fn save_settings(&self, settings: &AppSettings) -> Result<AppSettings, DomainError> {
        let mut normalized = settings.clone();
        normalized.config_version = CURRENT_CONFIG_VERSION;
        normalized.mic_gain_boost_db = normalized.mic_gain_boost_db.clamp(0.0, 18.0);
        normalized.llm_max_tokens = normalized.llm_max_tokens.clamp(32, 220);
        normalized.llm_timeout_ms = normalized.llm_timeout_ms.clamp(800, 8000);
        normalized.audio_input_device = normalized
            .audio_input_device
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(ToOwned::to_owned);
        let json = serde_json::to_string_pretty(&normalized)
            .map_err(|e| DomainError::Configuration(format!("Error serializando configuración: {e}")))?;
        fs::write(&self.settings_path, json)
            .map_err(|e| DomainError::Configuration(format!("Error guardando configuración: {e}")))?;
        Ok(normalized)
    }

    fn read_car_profiles_from_disk(&self) -> HashMap<String, CarProfile> {
        let Ok(raw) = fs::read_to_string(&self.cars_path) else {
            return HashMap::new();
        };
        serde_json::from_str(&raw).unwrap_or_default()
    }

    pub fn get_car_profile(&self, car_model: &str) -> Option<CarProfile> {
        let key = car_model.trim().to_lowercase();
        if key.is_empty() {
            return None;
        }
        if let Ok(guard) = self.car_profiles_cache.read() {
            if let Some(map) = guard.as_ref() {
                return map.get(&key).cloned();
            }
        }
        let loaded = self.read_car_profiles_from_disk();
        let found = loaded.get(&key).cloned();
        if loaded.len() <= MAX_CACHED_CAR_PROFILES {
            if let Ok(mut guard) = self.car_profiles_cache.write() {
                *guard = Some(loaded);
            }
        }
        found
    }

    pub fn upsert_car_profile(&self, mut profile: CarProfile) -> Result<CarProfile, DomainError> {
        let key = profile.car_model.trim().to_lowercase();
        if key.is_empty() {
            return Err(DomainError::Configuration(
                "El identificador del vehículo es obligatorio.".to_string(),
            ));
        }
        profile.car_model = key.clone();
        let mut profiles = self.read_car_profiles_from_disk();
        profiles.insert(key, profile.clone());
        let json = serde_json::to_string_pretty(&profiles)
            .map_err(|e| DomainError::Configuration(format!("Error serializando perfiles: {e}")))?;
        fs::write(&self.cars_path, json)
            .map_err(|e| DomainError::Configuration(format!("Error guardando perfiles: {e}")))?;
        if profiles.len() <= MAX_CACHED_CAR_PROFILES {
            if let Ok(mut guard) = self.car_profiles_cache.write() {
                *guard = Some(profiles);
            }
        }
        Ok(profile)
    }
}
