//! The seed file written by `tools/import-wiki` and loaded into the database.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Seed {
    pub source: String,
    pub license: String,
    pub categories: Vec<SeedCategory>,
    pub markers: Vec<SeedMarker>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SeedCategory {
    pub key: String,
    pub name: String,
    pub kind: String,
    pub color: String,
    pub icon: Option<String>,
    pub collectible: bool,
    pub default_visible: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SeedMarker {
    /// Stable id: "<group>/<wiki marker id>".
    pub wiki_id: String,
    pub category: String,
    pub x: f64,
    pub y: f64,
    pub title: String,
    pub description: String,
    pub wiki_url: Option<String>,
    pub image_url: Option<String>,
}
