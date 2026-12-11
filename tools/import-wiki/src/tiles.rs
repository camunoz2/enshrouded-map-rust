//! Wiki background images → Leaflet tile pyramid.
//!
//! Tile scheme (matches the app's CRS in src/map.ts): at zoom `z` one world
//! unit is `2^z` pixels; pixel `(0,0)` is the north-west corner (world
//! `x = 0, y = WORLD_SIZE`). Tiles are 256 px JPEGs at `{z}/{x}/{y}.jpg`.

use std::path::{Path, PathBuf};

use anyhow::{bail, ensure, Context, Result};
use image::{imageops, ImageReader, Rgb, RgbImage};
use rayon::prelude::*;
use serde_json::{json, Value};

use crate::fetch::Client;
use crate::WORLD_SIZE;

pub const TILE: u32 = 256;
/// Same as the wiki map's backdrop color.
pub const BACKDROP: Rgb<u8> = Rgb([0x2e, 0x2e, 0x2c]);
const JPEG_QUALITY: u8 = 85;
/// Lowest zoom: the whole world fits in about three tiles (640 px).
const MIN_ZOOM: i32 = -4;

struct Source {
    path: PathBuf,
    /// World coordinates of the image's south-west corner.
    x0: f64,
    y0: f64,
}

pub fn build(client: &Client, page: &Value, cache: &Path, out: &Path) -> Result<()> {
    let bg = &page["background"];
    let at = pair(&bg["at"]).context("background.at")?;
    let size = pair(&bg["tileSize"]).context("background.tileSize")?;
    let list = bg["tiles"].as_array().context("background.tiles")?;

    println!("tiles: downloading {} background images (cached in {})", list.len(), cache.display());
    let names: Vec<String> = list
        .iter()
        .map(|t| t["image"].as_str().map(String::from).context("tile without image"))
        .collect::<Result<_>>()?;
    let files = client.cached_files(&names, cache)?;
    let mut sources = Vec::new();
    for (t, name) in list.iter().zip(&names) {
        let pos = pair(&t["position"]).context("tile position")?;
        let path = files.get(name).with_context(|| format!("background image {name} missing on the wiki"))?;
        sources.push(Source { path: path.clone(), x0: at.0 + pos.0 * size.0, y0: at.1 + pos.1 * size.1 });
    }

    // Pixel density of the source images decides the top zoom level.
    let first = ImageReader::open(&sources[0].path)?.into_dimensions()?;
    let scale = first.0 as f64 / size.0;
    let max_zoom = scale.log2().round() as i32;
    ensure!(
        max_zoom >= 0 && (2f64.powi(max_zoom) - scale).abs() < 1e-9,
        "source images are {scale} px per world unit; need a power of two >= 1"
    );

    if out.exists() {
        std::fs::remove_dir_all(out)?;
    }

    // Native zoom: cut every source image into 256 px tiles.
    println!("tiles: zoom {max_zoom} (native)");
    sources.par_iter().try_for_each(|s| -> Result<()> {
        let img = ImageReader::open(&s.path)?.with_guessed_format()?.decode()?.to_rgb8();
        let px0 = s.x0 * scale;
        let py0 = (WORLD_SIZE - (s.y0 + size.1)) * scale;
        let (tx0, ty0) = (px0 / TILE as f64, py0 / TILE as f64);
        if tx0.fract() != 0.0 || ty0.fract() != 0.0 || img.width() % TILE != 0 || img.height() % TILE != 0 {
            bail!("{} does not line up with the {TILE} px grid", s.path.display());
        }
        for ty in 0..img.height() / TILE {
            for tx in 0..img.width() / TILE {
                let tile = imageops::crop_imm(&img, tx * TILE, ty * TILE, TILE, TILE).to_image();
                save(&tile, out, max_zoom, tx0 as u32 + tx, ty0 as u32 + ty)?;
            }
        }
        Ok(())
    })?;

    // Lower zooms: each tile is its four children, halved.
    for z in (MIN_ZOOM..max_zoom).rev() {
        let n = tiles_per_side(z);
        println!("tiles: zoom {z} ({n}×{n})");
        (0..n * n).into_par_iter().try_for_each(|i| -> Result<()> {
            let (x, y) = (i % n, i / n);
            let mut canvas = RgbImage::from_pixel(TILE * 2, TILE * 2, BACKDROP);
            for (dx, dy) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
                let child = tile_path(out, z + 1, 2 * x + dx, 2 * y + dy);
                if child.exists() {
                    let img = image::open(&child)?.to_rgb8();
                    imageops::replace(&mut canvas, &img, (dx * TILE) as i64, (dy * TILE) as i64);
                }
            }
            let small = imageops::resize(&canvas, TILE, TILE, imageops::FilterType::CatmullRom);
            save(&small, out, z, x, y)
        })?;
    }

    let meta = json!({
        "worldSize": WORLD_SIZE,
        "tileSize": TILE,
        "minZoom": MIN_ZOOM,
        "maxNativeZoom": max_zoom,
        "ext": "jpg",
        "backdrop": format!("#{:02x}{:02x}{:02x}", BACKDROP[0], BACKDROP[1], BACKDROP[2]),
    });
    std::fs::write(out.join("meta.json"), serde_json::to_string_pretty(&meta)?)?;
    println!("tiles → {}", out.display());
    Ok(())
}

/// Draws every marker as a dot on the zoom −3 tiles (1280 px), to check by
/// eye that markers and map line up.
pub fn preview(tiles: &Path, seed: &enshrouded_core::seed::Seed, out: &Path) -> Result<()> {
    let z = -3;
    let n = tiles_per_side(z);
    let mut img = RgbImage::from_pixel(n * TILE, n * TILE, BACKDROP);
    for y in 0..n {
        for x in 0..n {
            let t = image::open(tile_path(tiles, z, x, y))
                .context("tiles missing; run without --skip-tiles first")?
                .to_rgb8();
            imageops::replace(&mut img, &t, (x * TILE) as i64, (y * TILE) as i64);
        }
    }
    let scale = 2f64.powi(z);
    let colors: std::collections::HashMap<&str, Rgb<u8>> =
        seed.categories.iter().map(|c| (c.key.as_str(), hex(&c.color))).collect();
    for m in &seed.markers {
        let px = (m.x * scale) as i64;
        let py = ((WORLD_SIZE - m.y) * scale) as i64;
        let c = colors.get(m.category.as_str()).copied().unwrap_or(Rgb([255, 0, 0]));
        for dy in -2..=2 {
            for dx in -2..=2 {
                let (x, y) = (px + dx, py + dy);
                if x >= 0 && y >= 0 && (x as u32) < img.width() && (y as u32) < img.height() {
                    let edge = dx.abs() == 2 || dy.abs() == 2;
                    img.put_pixel(x as u32, y as u32, if edge { Rgb([0, 0, 0]) } else { c });
                }
            }
        }
    }
    img.save(out)?;
    println!("preview → {}", out.display());
    Ok(())
}

fn hex(s: &str) -> Rgb<u8> {
    let v = u32::from_str_radix(s.trim_start_matches('#'), 16).unwrap_or(0xff0000);
    Rgb([(v >> 16) as u8, (v >> 8) as u8, v as u8])
}

/// Number of tiles across the world at zoom `z`.
pub fn tiles_per_side(z: i32) -> u32 {
    (WORLD_SIZE * 2f64.powi(z) / TILE as f64).ceil() as u32
}

fn tile_path(out: &Path, z: i32, x: u32, y: u32) -> PathBuf {
    out.join(z.to_string()).join(x.to_string()).join(format!("{y}.jpg"))
}

fn save(img: &RgbImage, out: &Path, z: i32, x: u32, y: u32) -> Result<()> {
    let path = tile_path(out, z, x, y);
    std::fs::create_dir_all(path.parent().unwrap())?;
    let file = std::io::BufWriter::new(std::fs::File::create(&path)?);
    let mut enc = image::codecs::jpeg::JpegEncoder::new_with_quality(file, JPEG_QUALITY);
    enc.encode_image(img).with_context(|| format!("write {}", path.display()))?;
    Ok(())
}

fn pair(v: &Value) -> Option<(f64, f64)> {
    Some((v.get(0)?.as_f64()?, v.get(1)?.as_f64()?))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tile_counts() {
        assert_eq!(tiles_per_side(1), 80); // 20480 px
        assert_eq!(tiles_per_side(0), 40);
        assert_eq!(tiles_per_side(-3), 5); // 1280 px
        assert_eq!(tiles_per_side(-4), 3); // 640 px, last tile half-filled
    }
}
