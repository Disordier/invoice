//! The settings that the interface reads and changes, and the imported
//! stylesheets.

use std::collections::BTreeMap;

use super::dto::{Stylesheet, ViewRef};
use super::{AppError, Backend};

/// Those of the interface. The store has others, which are internal.
const KEYS: [&str; 4] = ["columns", "theme", "view", "zoom"];

impl Backend {
    /// Those that have a value.
    pub fn get_settings(&self) -> Result<BTreeMap<String, String>, AppError> {
        let mut settings = self.store().all()?;
        settings.retain(|key, _| KEYS.contains(&key.as_str()));
        Ok(settings)
    }

    pub fn set_setting(&self, key: &str, value: &str) -> Result<(), AppError> {
        let valid = match key {
            "columns" => serde_json::from_str::<[f64; 3]>(value)
                .is_ok_and(|widths| widths.iter().all(|&width| width > 0.0)),
            "theme" => ["light", "dark", "system"].contains(&value),
            "view" => serde_json::from_str::<ViewRef>(value).is_ok(),
            "zoom" => value
                .parse()
                .is_ok_and(|zoom: u32| (50..=300).contains(&zoom)),
            _ => return Err(AppError::new("impostazione", "Impostazione sconosciuta.")),
        };
        if !valid {
            let message = "Valore non valido per un'impostazione.";
            return Err(AppError::new("impostazione", message));
        }
        Ok(self.store().set(key, value)?)
    }

    /// The imported stylesheets, by name.
    pub fn stylesheets(&self) -> Result<Vec<Stylesheet>, AppError> {
        let stylesheets = self.store().stylesheets()?.into_iter();
        Ok(stylesheets
            .map(|sheet| Stylesheet {
                id: sheet.id,
                name: sheet.name,
            })
            .collect())
    }
}
