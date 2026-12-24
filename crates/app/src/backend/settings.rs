//! The settings that the interface reads and changes, and the imported
//! stylesheets.

use std::collections::BTreeMap;
use std::fs::{self, File};
use std::io::Read;
use std::path::Path;

use invoice_core::{CheckedStylesheet, MAX_STYLESHEET};

use super::dto::{Stylesheet, ViewRef};
use super::pec::{MAX_INTERVAL, PEC_INTERVAL};
use super::{AppError, Backend};

/// Those of the interface. The store has others, which are internal.
const KEYS: [&str; 6] = ["columns", "parties", PEC_INTERVAL, "theme", "view", "zoom"];

/// Longest value, in bytes: more than any of them needs.
const MAX_VALUE: usize = 200;

impl Backend {
    /// Those that have a value. A view with a stylesheet that is not there any
    /// more is given as the Semplificata.
    pub fn get_settings(&self) -> Result<BTreeMap<String, String>, AppError> {
        let store = self.store();
        let mut settings = store.all()?;
        settings.retain(|key, _| KEYS.contains(&key.as_str()));
        if let Some(ViewRef::Custom { id }) = view_of(settings.get("view").map(String::as_str))
            && store.stylesheet(id)?.is_none()
        {
            settings.insert("view".into(), default_view());
        }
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
        self.store().set(key, &value)?;
        if key == PEC_INTERVAL {
            self.pec.set_interval(Some(&value));
        }
        Ok(())
    }

    /// Imports the stylesheet file at `path`. Only that file is read: nothing
    /// that it refers to.
    pub fn import_stylesheet(&self, path: &str) -> Result<Stylesheet, AppError> {
        let path = Path::new(path);
        let content = read_stylesheet(path)?;
        let name = path.file_name().unwrap_or_default().to_string_lossy();
        // Before the store is locked: the rest of the application needs it.
        let checked = CheckedStylesheet::new(&content)?;
        let sheet = self.store().add_checked_stylesheet(&name, &checked)?;
        Ok(Stylesheet {
            id: sheet.id,
            name: sheet.name,
        })
    }

    /// Removes an imported stylesheet. If the invoices were shown with it, they
    /// are shown with the Semplificata from now on.
    pub fn remove_stylesheet(&self, id: i64) -> Result<(), AppError> {
        let store = self.store();
        store.remove_stylesheet(id)?;
        if view_of(store.get("view")?.as_deref()) == Some(ViewRef::Custom { id }) {
            store.set("view", &default_view())?;
        }
        Ok(())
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

fn view_of(setting: Option<&str>) -> Option<ViewRef> {
    serde_json::from_str(setting?).ok()
}

fn default_view() -> String {
    // A variant without data: it cannot fail.
    serde_json::to_string(&ViewRef::Semplificata).unwrap_or_default()
}

/// The content of the file, no more of it than it takes to know that it is
/// too large.
fn read_stylesheet(path: &Path) -> Result<Vec<u8>, AppError> {
    // Before opening: a pipe would be waited for.
    if !fs::metadata(path)?.is_file() {
        let message = "Il file scelto non è un foglio di stile.";
        return Err(AppError::new("foglio_non_valido", message));
    }
    let mut content = Vec::new();
    let limit = MAX_STYLESHEET as u64 + 1;
    File::open(path)?.take(limit).read_to_end(&mut content)?;
    Ok(content)
}

/// The value as it is to be kept; `None` if it is not valid.
fn normalized(key: &str, value: &str) -> Option<String> {
    let valid = match key {
        "columns" => serde_json::from_str::<[f64; 3]>(value)
            .is_ok_and(|widths| widths.iter().all(|&width| width > 0.0)),
        // How much of the height of the filters is of the suppliers, in hundredths.
        "parties" => value
            .parse()
            .is_ok_and(|share: u32| (10..=90).contains(&share)),
        PEC_INTERVAL => value
            .parse()
            .is_ok_and(|minutes: u32| minutes <= MAX_INTERVAL),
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
