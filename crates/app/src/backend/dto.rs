//! The types exchanged with the interface, mirrored in `ui/src/lib/types.ts`.

use serde::Serialize;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AppInfo {
    pub version: String,
    pub log_path: String,
    pub data_path: String,
}
