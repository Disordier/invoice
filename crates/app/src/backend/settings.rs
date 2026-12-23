//! The settings that the interface reads and changes, and the imported
//! stylesheets.

use std::collections::BTreeMap;

use super::dto::{Stylesheet, ViewRef};
use super::{AppError, Backend};

/// Those of the interface. The store has others, which are internal.
const KEYS: [&str; 4] = ["columns", "theme", "view", "zoom"];

/// Longest value, in bytes: more than any of them needs.
const MAX_VALUE: usize = 200;

impl Backend {
    /// Those that have a value.
    pub fn get_settings(&self) -> Result<BTreeMap<String, String>, AppError> {
        let mut settings = self.store().all()?;
        settings.retain(|key, _| KEYS.contains(&key.as_str()));
        Ok(settings)
    }

    pub fn set_setting(&self, key: &str, value: &str) -> Result<(), AppError> {
        if !KEYS.contains(&key) {
            return Err(AppError::new("impostazione", "Impostazione sconosciuta."));
        }
        let value = (value.len() <= MAX_VALUE)
            .then(|| normalized(key, value))
            .flatten()
            .ok_or_else(|| {
                let message = "Valore non valido per un'impostazione.";
                AppError::new("impostazione", message)
            })?;
        Ok(self.store().set(key, &value)?)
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

/// The value as it is to be kept; `None` if it is not valid.
fn normalized(key: &str, value: &str) -> Option<String> {
    let valid = match key {
        "columns" => serde_json::from_str::<[f64; 3]>(value)
            .is_ok_and(|widths| widths.iter().all(|&width| width > 0.0)),
        "theme" => ["light", "dark", "system"].contains(&value),
        "view" => {
            // Without whatever else there is in it.
            let view: ViewRef = serde_json::from_str(value).ok()?;
            return serde_json::to_string(&view).ok();
        }
        "zoom" => value
            .parse()
            .is_ok_and(|zoom: u32| (50..=300).contains(&zoom)),
        _ => false,
    };
    valid.then(|| value.to_owned())
}
