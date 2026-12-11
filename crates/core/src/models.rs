use serde::{Deserialize, Serialize};

/// Marker category. Wiki categories mirror the wiki's DataMaps groups.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Category {
    pub id: i64,
    pub key: String,
    pub name: String,
    /// "lore", "collectible", "quest", "poi" or "user".
    pub kind: String,
    pub color: String,
    /// File name under `/icons/`, if the importer downloaded one.
    pub icon: Option<String>,
    pub collectible: bool,
    pub default_visible: bool,
    /// "wiki" or "user".
    pub source: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Pin {
    pub id: i64,
    pub x: f64,
    pub y: f64,
    pub category_id: Option<i64>,
    pub title: String,
    pub body: String,
    pub wiki_id: Option<String>,
    pub wiki_url: Option<String>,
    pub image_url: Option<String>,
    pub found: bool,
    pub user_note: String,
    pub created_at: String,
    pub updated_at: String,
}

/// A pin the user adds by hand.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NewPin {
    pub x: f64,
    pub y: f64,
    pub category_id: Option<i64>,
    pub title: String,
    #[serde(default)]
    pub body: String,
}

/// Changes to a user pin. Absent fields stay as they are.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PinPatch {
    pub x: Option<f64>,
    pub y: Option<f64>,
    pub category_id: Option<i64>,
    pub title: Option<String>,
    pub body: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Progress {
    pub category_id: i64,
    pub total: i64,
    pub found: i64,
}

/// Portable backup of everything the user did: found flags, notes and own pins.
/// Wiki pins are referenced by `wiki_id`, so a backup survives re-imports.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProgressExport {
    pub version: u32,
    pub found: Vec<String>,
    pub notes: Vec<WikiNote>,
    pub user_pins: Vec<ExportedUserPin>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WikiNote {
    pub wiki_id: String,
    pub note: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExportedUserPin {
    pub x: f64,
    pub y: f64,
    /// Category key, not id: ids differ between databases.
    pub category: Option<String>,
    pub title: String,
    pub body: String,
    pub found: bool,
    pub user_note: String,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProgressImportReport {
    pub found_marked: usize,
    pub notes_set: usize,
    pub user_pins_added: usize,
    /// Wiki ids in the backup that the current database does not have.
    pub unknown_wiki_ids: Vec<String>,
}

/// Result of loading a seed file.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ImportReport {
    pub categories: usize,
    pub upserted: usize,
    pub removed: usize,
}
