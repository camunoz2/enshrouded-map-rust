//! DataMaps groups/markers → seed categories/markers.

use std::collections::{BTreeMap, HashMap, HashSet};

use anyhow::Result;
use enshrouded_core::seed::{Seed, SeedCategory, SeedMarker};
use serde_json::Value;

use crate::fetch::{article_url, file_url};

/// Merged view of a group across all pages: the first page that gives a
/// `name` defines it.
#[derive(Default, Clone)]
struct Group {
    name: Option<String>,
    icon: Option<String>,
    collectible: bool,
    is_static: bool,
}

fn groups(pages: &[(String, Value)]) -> HashMap<String, Group> {
    let mut out: HashMap<String, Group> = HashMap::new();
    for (_, page) in pages {
        let Some(gs) = page["groups"].as_object() else { continue };
        for (key, g) in gs {
            let entry = out.entry(key.clone()).or_default();
            if entry.name.is_none() {
                if let Some(name) = g["name"].as_str() {
                    entry.name = Some(name.to_string());
                    entry.icon = g["icon"].as_str().map(String::from);
                    entry.collectible = g["isCollectible"].as_bool().unwrap_or(false);
                    entry.is_static = g["static"].as_bool().unwrap_or(false);
                }
            }
        }
    }
    out
}

/// Category key → wiki icon file name.
pub fn icon_files(pages: &[(String, Value)]) -> HashMap<String, String> {
    groups(pages).into_iter().filter_map(|(k, g)| g.icon.map(|i| (k, i))).collect()
}

/// The wiki puts building blocks in one group with station/decor unlocks.
/// Blocks get their own category so they can be shown on their own.
const UNLOCKS_GROUP: &str = "Fixed_Building";
pub const BLOCKS_KEY: &str = "BuildingBlocks";
const BLOCKS_NAME: &str = "Building Blocks";

fn is_building_block(title: &str) -> bool {
    title.contains("Block")
        || ["Desert City Wall", "Shell Limestone Shingles", "Temple Stones"].contains(&title)
}

/// Categories shown on first start, besides lore.
fn shown_by_default(key: &str) -> bool {
    key == BLOCKS_KEY || key == "QuestLocation"
}

fn kind_of(key: &str, g: &Group) -> &'static str {
    if key.starts_with("Lore") || key == "Physical_Inscription" {
        "lore"
    } else if key == "QuestLocation" {
        "quest"
    } else if g.is_static || !g.collectible {
        "poi"
    } else {
        "collectible"
    }
}

fn color_of(kind: &str) -> &'static str {
    match kind {
        "lore" => "#e8b64c",
        "collectible" => "#62c3e8",
        "quest" => "#d77bd9",
        _ => "#b9b4a8",
    }
}

pub fn build_seed(pages: &[(String, Value)]) -> Result<Seed> {
    let groups = groups(pages);
    let mut markers = Vec::new();
    let mut seen_ids: HashSet<String> = HashSet::new();
    let mut used: BTreeMap<String, ()> = BTreeMap::new();

    for (page_name, page) in pages {
        let Some(by_group) = page["markers"].as_object() else { continue };
        for (group_key, list) in by_group {
            for m in list.as_array().into_iter().flatten() {
                let (Some(x), Some(y)) = (m["x"].as_f64(), m["y"].as_f64()) else {
                    eprintln!("  skip marker without x/y in {page_name}/{group_key}: {m}");
                    continue;
                };
                let base_id = match m["id"].as_str() {
                    Some(id) => format!("{group_key}/{id}"),
                    None => format!("{group_key}/@{x:.1},{y:.1}"),
                };
                let mut wiki_id = base_id.clone();
                let mut n = 2;
                while !seen_ids.insert(wiki_id.clone()) {
                    wiki_id = format!("{base_id}#{n}");
                    n += 1;
                }
                let group_name = groups
                    .get(group_key)
                    .and_then(|g| g.name.clone())
                    .unwrap_or_else(|| group_key.replace('_', " "));
                let title = m["name"]
                    .as_str()
                    .map(strip_wikitext)
                    .filter(|t| !t.is_empty())
                    .unwrap_or(group_name);
                let category = if group_key == UNLOCKS_GROUP && is_building_block(&title) {
                    BLOCKS_KEY.to_string()
                } else {
                    group_key.clone()
                };
                used.insert(category.clone(), ());
                markers.push(SeedMarker {
                    wiki_id,
                    category,
                    x,
                    y,
                    title,
                    description: m["description"].as_str().map(strip_wikitext).unwrap_or_default(),
                    wiki_url: m["article"].as_str().map(article_url),
                    image_url: m["image"].as_str().map(file_url),
                });
            }
        }
    }

    let categories = used
        .keys()
        .map(|key| {
            // Blocks borrow the unlocks group's settings and icon file.
            let (group_key, name) = if key == BLOCKS_KEY {
                (UNLOCKS_GROUP, Some(BLOCKS_NAME.to_string()))
            } else {
                (key.as_str(), None)
            };
            let g = groups.get(group_key).cloned().unwrap_or_default();
            let kind = kind_of(group_key, &g);
            SeedCategory {
                key: key.clone(),
                name: name.or(g.name.clone()).unwrap_or_else(|| key.replace('_', " ")),
                kind: kind.into(),
                color: color_of(kind).into(),
                icon: g.icon.as_ref().map(|_| format!("{group_key}.png")),
                collectible: kind != "poi",
                default_visible: kind == "lore" || shown_by_default(key),
            }
        })
        .collect();

    Ok(Seed {
        source: format!("{}/wiki/Map", crate::WIKI),
        license: "CC BY-SA 4.0 (enshrouded.wiki.gg contributors)".into(),
        categories,
        markers,
    })
}

/// Turns the bits of wikitext/HTML used in marker text into plain text.
pub fn strip_wikitext(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(start) = rest.find("[[") {
        out.push_str(&rest[..start]);
        match rest[start + 2..].find("]]") {
            Some(end) => {
                let inner = &rest[start + 2..start + 2 + end];
                out.push_str(inner.rsplit('|').next().unwrap_or(inner));
                rest = &rest[start + 2 + end + 2..];
            }
            None => {
                out.push_str(&rest[start..]);
                rest = "";
            }
        }
    }
    out.push_str(rest);

    let out = out.replace("'''", "").replace("''", "");
    let out = out.replace("<br>", "\n").replace("<br/>", "\n").replace("<br />", "\n");
    // Drop any remaining HTML tags.
    let mut plain = String::with_capacity(out.len());
    let mut in_tag = false;
    for ch in out.chars() {
        match ch {
            '<' => in_tag = true,
            '>' if in_tag => in_tag = false,
            _ if !in_tag => plain.push(ch),
            _ => {}
        }
    }
    plain.trim().to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn strips_wikitext() {
        assert_eq!(strip_wikitext("Near [[Fort Kelvin]]."), "Near Fort Kelvin.");
        assert_eq!(strip_wikitext("In [[Saline Quarry|the quarry]]"), "In the quarry");
        assert_eq!(strip_wikitext("'''Bold''' and <b>tag</b><br>next"), "Bold and tag\nnext");
        assert_eq!(strip_wikitext("broken [[link"), "broken [[link");
    }

    #[test]
    fn splits_building_blocks_from_unlocks() {
        let pages = vec![(
            "Map:Main".to_string(),
            json!({
                "groups": { "Fixed_Building": { "name": "Fixed Building and Unlock Sources", "icon": "b.png", "isCollectible": true } },
                "markers": { "Fixed_Building": [
                    { "x": 1, "y": 1, "id": "a", "name": "Obsidian Block" },
                    { "x": 2, "y": 2, "id": "b", "name": "Temple Stones" },
                    { "x": 3, "y": 3, "id": "c", "name": "Loom" }
                ]}
            }),
        )];
        let seed = build_seed(&pages).unwrap();
        let cat = |t: &str| seed.markers.iter().find(|m| m.title == t).unwrap().category.clone();
        assert_eq!(cat("Obsidian Block"), BLOCKS_KEY);
        assert_eq!(cat("Temple Stones"), BLOCKS_KEY);
        assert_eq!(cat("Loom"), "Fixed_Building");
        let blocks = seed.categories.iter().find(|c| c.key == BLOCKS_KEY).unwrap();
        assert_eq!(blocks.name, "Building Blocks");
        assert_eq!(blocks.icon.as_deref(), Some("Fixed_Building.png"));
        assert!(blocks.default_visible);
        let rest = seed.categories.iter().find(|c| c.key == "Fixed_Building").unwrap();
        assert!(!rest.default_visible);
    }

    #[test]
    fn builds_seed_with_unique_ids_and_kinds() {
        let pages = vec![
            (
                "Map:Groups".to_string(),
                json!({ "groups": {
                    "LoreGeneral": { "name": "Lore: General", "icon": "lore.png", "isCollectible": true },
                    "Fossil": { "name": "Fossil", "icon": "Big Ammonite.png", "isCollectible": true },
                    "Village": { "name": "Village", "static": true, "isCollectible": false }
                }}),
            ),
            (
                "Map:Markers".to_string(),
                json!({ "markers": {
                    "LoreGeneral": [
                        { "x": 1, "y": 2, "id": "A", "name": "Note A", "article": "Lore/A" },
                        { "x": 3, "y": 4, "id": "A", "name": "Note A again" }
                    ],
                    "Fossil": [ { "x": 5.5, "y": 6, "description": "In a [[cave]]" } ],
                    "Village": [ { "x": 7, "y": 8, "id": "V" } ]
                }}),
            ),
        ];
        let seed = build_seed(&pages).unwrap();
        let ids: Vec<_> = seed.markers.iter().map(|m| m.wiki_id.as_str()).collect();
        assert!(ids.contains(&"LoreGeneral/A"));
        assert!(ids.contains(&"LoreGeneral/A#2"));
        assert!(ids.contains(&"Fossil/@5.5,6.0"));

        let fossil = seed.markers.iter().find(|m| m.category == "Fossil").unwrap();
        assert_eq!(fossil.title, "Fossil", "falls back to the group name");
        assert_eq!(fossil.description, "In a cave");

        let kind = |k: &str| seed.categories.iter().find(|c| c.key == k).unwrap().kind.clone();
        assert_eq!(kind("LoreGeneral"), "lore");
        assert_eq!(kind("Fossil"), "collectible");
        assert_eq!(kind("Village"), "poi");
        let lore = seed.categories.iter().find(|c| c.key == "LoreGeneral").unwrap();
        assert!(lore.default_visible);
        assert_eq!(lore.icon.as_deref(), Some("LoreGeneral.png"));
    }
}
