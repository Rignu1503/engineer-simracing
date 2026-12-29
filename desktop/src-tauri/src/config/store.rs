//! JSON-backed configuration store persisted under %APPDATA%\FDA Race Engineer\config\.

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::RwLock;

use crate::core::errors::DomainError;
use crate::core::models::{AppSettings, CarProfile};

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

    pub fn load_settings(&self) -> Result<AppSettings, DomainError> {
        if !self.settings_path.is_file() {
            let defaults = AppSettings::default();
            self.save_settings(&defaults)?;
            return Ok(defaults);
        }
        let raw = fs::read_to_string(&self.settings_path)
            .map_err(|e| DomainError::Configuration(format!("Error leyendo configuración: {e}")))?;
        serde_json::from_str(&raw)
            .map_err(|e| DomainError::Configuration(format!("Configuración inválida: {e}")))
    }

    pub fn save_settings(&self, settings: &AppSettings) -> Result<AppSettings, DomainError> {
        let json = serde_json::to_string_pretty(settings)
            .map_err(|e| DomainError::Configuration(format!("Error serializando configuración: {e}")))?;
        fs::write(&self.settings_path, json)
            .map_err(|e| DomainError::Configuration(format!("Error guardando configuración: {e}")))?;
        Ok(settings.clone())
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
