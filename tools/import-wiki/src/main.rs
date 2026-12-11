//! One-shot importer for the Embervale map on enshrouded.wiki.gg (DataMaps).
//!
//! Usage (from the repo root):
//!   cargo run --release -p import-wiki -- [--refresh] [--skip-tiles] [--skip-icons] [--preview]
//!
//! --preview also writes data/preview.png: every marker drawn on the map, to
//! check alignment by eye.
//!
//! Writes:
//!   data/raw/          cached wiki pages, lore articles and background images (re-used unless --refresh)
//!   data/seed.json     categories + markers, loaded by the app on start
//!   public/tiles/      Leaflet tile pyramid + meta.json
//!   public/icons/      one icon per category

mod fetch;
mod lore_images;
mod markers;
mod tiles;

use std::path::{Path, PathBuf};

use anyhow::{bail, Context, Result};
use serde_json::Value;

pub const WIKI: &str = "https://enshrouded.wiki.gg";
const ROOT_PAGE: &str = "Map:Embervale";
const BACKGROUND_PAGE: &str = "Map:Embervale/Background";
const WORLD_SIZE: f64 = enshrouded_core::WORLD_SIZE;

struct Opts {
    refresh: bool,
    skip_tiles: bool,
    skip_icons: bool,
    preview: bool,
}

fn main() -> Result<()> {
    let mut opts = Opts { refresh: false, skip_tiles: false, skip_icons: false, preview: false };
    for a in std::env::args().skip(1) {
        match a.as_str() {
            "--refresh" => opts.refresh = true,
            "--skip-tiles" => opts.skip_tiles = true,
            "--skip-icons" => opts.skip_icons = true,
            "--preview" => opts.preview = true,
            "-h" | "--help" => {
                println!("import-wiki [--refresh] [--skip-tiles] [--skip-icons] [--preview]");
                return Ok(());
            }
            other => bail!("unknown argument {other}"),
        }
    }

    let root = repo_root();
    let raw = root.join("data/raw");
    std::fs::create_dir_all(&raw)?;
    let client = fetch::Client::new(raw.clone(), opts.refresh)?;

    // 1. Data pages: the root page lists the fragments it includes.
    let root_page = client.page_json(ROOT_PAGE)?;
    check_crs(&root_page, ROOT_PAGE)?;
    let includes: Vec<String> = root_page["include"]
        .as_array()
        .context("root map page has no include list")?
        .iter()
        .filter_map(|v| v.as_str().map(String::from))
        .collect();
    let mut pages = vec![(ROOT_PAGE.to_string(), root_page)];
    for name in &includes {
        let page = client.page_json(name)?;
        if page.get("crs").is_some() {
            check_crs(&page, name)?;
        }
        pages.push((name.clone(), page));
    }
    println!("pages: {}", pages.iter().map(|(n, _)| n.as_str()).collect::<Vec<_>>().join(", "));

    // 2. Markers + categories → seed.json
    let mut seed = markers::build_seed(&pages)?;
    lore_images::fill_missing(&client, &mut seed)?;
    lore_images::direct_urls(&client, &mut seed)?;
    let seed_path = root.join("data/seed.json");
    std::fs::write(&seed_path, serde_json::to_string_pretty(&seed)?)?;
    println!(
        "seed: {} categories, {} markers → {}",
        seed.categories.len(),
        seed.markers.len(),
        seed_path.display()
    );
    for c in &seed.categories {
        let n = seed.markers.iter().filter(|m| m.category == c.key).count();
        println!("  {:<12} {:<45} {n}", c.kind, c.name);
    }

    // 3. Icons
    if !opts.skip_icons {
        let icons = root.join("public/icons");
        std::fs::create_dir_all(&icons)?;
        let wanted = markers::icon_files(&pages);
        let mut names: Vec<String> = seed
            .categories
            .iter()
            .filter_map(|c| wanted.get(&c.key).cloned())
            .collect();
        names.sort();
        names.dedup();
        let files = client.cached_files(&names, &raw.join("icons"))?;
        let mut copied = 0;
        for c in &seed.categories {
            let (Some(out_name), Some(src)) = (&c.icon, wanted.get(&c.key).and_then(|f| files.get(f))) else {
                continue;
            };
            std::fs::copy(src, icons.join(out_name))?;
            copied += 1;
        }
        println!("icons: {copied} → {}", icons.display());
    }

    // 4. Background tiles
    if !opts.skip_tiles {
        let bg = client.page_json(BACKGROUND_PAGE)?;
        check_crs(&bg, BACKGROUND_PAGE)?;
        tiles::build(&client, &bg, &raw.join("bg"), &root.join("public/tiles"))?;
    }

    if opts.preview {
        tiles::preview(&root.join("public/tiles"), &seed, &root.join("data/preview.png"))?;
    }

    println!("done. Map data © enshrouded.wiki.gg contributors, CC BY-SA 4.0.");
    Ok(())
}

/// The app assumes the wiki's Embervale coordinate system: x and y in
/// 0..=10240, y pointing north. Stop loudly if the wiki ever changes it.
fn check_crs(page: &Value, name: &str) -> Result<()> {
    let crs = &page["crs"];
    let nums = |k: &str| -> Option<(f64, f64)> {
        let a = crs[k].as_array()?;
        Some((a.first()?.as_f64()?, a.get(1)?.as_f64()?))
    };
    let expected = (Some((0.0, WORLD_SIZE)), Some((WORLD_SIZE, 0.0)));
    if (nums("topLeft"), nums("bottomRight")) != expected || crs["order"].as_str() != Some("xy") {
        bail!("{name}: unexpected coordinate system {crs}; the importer expects 0..{WORLD_SIZE} with y up");
    }
    Ok(())
}

fn repo_root() -> PathBuf {
    // tools/import-wiki → repo root
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..").canonicalize().expect("repo root")
}
