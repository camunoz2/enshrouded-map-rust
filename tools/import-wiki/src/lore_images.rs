//! Screenshots for lore notes the map data gives no image for.
//!
//! Every lore article (`Lore/<Series>`) has a "Location" gallery with one
//! in-game screenshot per note, captioned with the note's title. Markers
//! without an `image` get the gallery file whose caption (or file name)
//! matches their title.

use std::collections::{BTreeSet, HashMap};

use anyhow::Result;
use enshrouded_core::seed::Seed;

use crate::fetch::{article_url, file_url, Client, FILE_PATH_PREFIX};

/// `(file name, caption)` pairs of an article's galleries.
type Gallery = Vec<(String, String)>;

pub fn fill_missing(client: &Client, seed: &mut Seed) -> Result<()> {
    let lore: BTreeSet<&str> = seed
        .categories
        .iter()
        .filter(|c| c.kind == "lore")
        .map(|c| c.key.as_str())
        .collect();
    let missing = |m: &enshrouded_core::seed::SeedMarker| {
        m.image_url.is_none() && lore.contains(m.category.as_str()) && m.wiki_url.is_some()
    };
    let articles: BTreeSet<String> = seed
        .markers
        .iter()
        .filter(|m| missing(m))
        .filter_map(|m| m.wiki_url.clone())
        .collect();
    if articles.is_empty() {
        return Ok(());
    }
    println!("lore images: reading {} articles for notes without a screenshot", articles.len());

    // Article link → (working link, if it had to be corrected; gallery).
    let mut galleries: HashMap<String, (Option<String>, Gallery)> = HashMap::new();
    let mut lore_pages: Option<Vec<String>> = None;
    for url in &articles {
        if let Ok(text) = client.article_wikitext(url) {
            galleries.insert(url.clone(), (None, gallery(&text)));
            continue;
        }
        // Some map links have typos; look for the closest `Lore/` page.
        if lore_pages.is_none() {
            lore_pages = Some(client.lore_pages()?);
        }
        let Some(title) = closest_page(url, lore_pages.as_deref().unwrap_or_default()) else {
            eprintln!("  {url}: no such article");
            continue;
        };
        let fixed = article_url(title);
        match client.article_wikitext(&fixed) {
            Ok(text) => {
                println!("  {url} → {fixed}");
                galleries.insert(url.clone(), (Some(fixed), gallery(&text)));
            }
            Err(e) => eprintln!("  {fixed}: {e:#}"),
        }
    }

    let (mut found, mut total) = (0, 0);
    let lore_markers: Vec<usize> = (0..seed.markers.len()).filter(|&i| missing(&seed.markers[i])).collect();
    for i in lore_markers {
        total += 1;
        let m = &mut seed.markers[i];
        let Some((fixed, files)) = m.wiki_url.as_ref().and_then(|u| galleries.get(u)) else { continue };
        if fixed.is_some() {
            m.wiki_url = fixed.clone();
        }
        let title = key(&m.title);
        let hit = files
            .iter()
            .find(|(_, caption)| key(caption) == title)
            .or_else(|| files.iter().find(|(file, _)| key(&file_stem(file)) == title));
        if let Some((file, _)) = hit {
            m.image_url = Some(file_url(file));
            found += 1;
        }
    }
    println!("lore images: found {found} of {total}");
    Ok(())
}

/// Replaces Special:FilePath links with the files' direct /images/ URLs,
/// which the app's web view can load (Special:FilePath gets a bot check).
pub fn direct_urls(client: &Client, seed: &mut Seed) -> Result<()> {
    let name_of = |url: &str| url.split_once(FILE_PATH_PREFIX).map(|(_, n)| percent_decode(n));
    let mut names: Vec<String> = seed.markers.iter().filter_map(|m| m.image_url.as_deref().and_then(name_of)).collect();
    names.sort();
    names.dedup();
    if names.is_empty() {
        return Ok(());
    }
    let urls = client.resolve_file_urls(&names)?;
    let mut missing = 0;
    for m in &mut seed.markers {
        let Some(name) = m.image_url.as_deref().and_then(name_of) else { continue };
        match urls.get(&name) {
            Some(u) => m.image_url = Some(u.clone()),
            None => {
                eprintln!("  wiki has no file {name:?} ({})", m.title);
                m.image_url = None;
                missing += 1;
            }
        }
    }
    println!("images: {} direct links, {missing} files missing on the wiki", names.len() - missing);
    Ok(())
}

/// The `Lore/` page whose name is equal or nearly equal (a typo or two) to
/// the last part of a broken article link.
fn closest_page<'a>(url: &str, pages: &'a [String]) -> Option<&'a str> {
    let want = key(&percent_decode(url.rsplit('/').next()?));
    pages
        .iter()
        .map(|p| (p, edit_distance(&key(p.rsplit('/').next().unwrap_or(p)), &want)))
        .filter(|&(_, d)| d <= 2)
        .min_by_key(|&(_, d)| d)
        .map(|(p, _)| p.as_str())
}

fn percent_decode(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        let hex = bytes.get(i + 1..i + 3).and_then(|h| std::str::from_utf8(h).ok());
        match (bytes[i], hex.and_then(|h| u8::from_str_radix(h, 16).ok())) {
            (b'%', Some(b)) => {
                out.push(b);
                i += 3;
            }
            (b, _) => {
                out.push(b);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn edit_distance(a: &str, b: &str) -> usize {
    let b: Vec<char> = b.chars().collect();
    let mut row: Vec<usize> = (0..=b.len()).collect();
    for (i, ca) in a.chars().enumerate() {
        let mut prev = row[0];
        row[0] = i + 1;
        for (j, &cb) in b.iter().enumerate() {
            let cur = row[j + 1];
            row[j + 1] = (prev + usize::from(ca != cb)).min(row[j] + 1).min(cur + 1);
            prev = cur;
        }
    }
    row[b.len()]
}

/// `(file name, caption)` for every entry of every `<gallery>` in the page.
fn gallery(wikitext: &str) -> Gallery {
    let mut out = Vec::new();
    let mut inside = false;
    for line in wikitext.lines() {
        let line = line.trim();
        if line.starts_with("<gallery") {
            inside = true;
        } else if line.starts_with("</gallery") {
            inside = false;
        } else if inside && !line.is_empty() {
            let (file, caption) = line.split_once('|').unwrap_or((line, ""));
            let file = file.trim();
            let file = file
                .strip_prefix("File:")
                .or_else(|| file.strip_prefix("Image:"))
                .unwrap_or(file);
            out.push((file.to_string(), caption.trim().to_string()));
        }
    }
    out
}

/// File name without extension and the usual " Lore" suffix.
fn file_stem(file: &str) -> String {
    let stem = file.rsplit_once('.').map_or(file, |(s, _)| s).replace('_', " ");
    stem.trim_end_matches(" Lore").to_string()
}

/// Comparison key: letters and digits only, lower case.
fn key(s: &str) -> String {
    s.chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_gallery_and_matches_titles() {
        let text = "== Location ==\n<gallery widths=200px>\nFile:A_New_Era_Lore.png| A New Era\n\
                    File:Only Today Lore.png|Only Today: The Fabulous Godwin’s “Impalement Act!\n\
                    File:Dire_Times_Lore.png\n</gallery>\n";
        let g = gallery(text);
        assert_eq!(g.len(), 3);
        assert_eq!(g[0], ("A_New_Era_Lore.png".into(), "A New Era".into()));
        assert_eq!(key(&g[1].1), key("Only Today: The Fabulous Godwin's \"Impalement Act!\""));
        assert_eq!(key(&file_stem(&g[2].0)), key("Dire Times"));
    }

    #[test]
    fn finds_page_for_broken_links() {
        let pages = vec![
            "Lore/Embervale Museum Exhibits".to_string(),
            "Lore/Hearing Voices".to_string(),
            "Lore/Loraine Crim In Cinder’s Cradle".to_string(),
        ];
        let find = |u: &str| closest_page(u, &pages);
        assert_eq!(find("https://x/wiki/Lore/Embervalue_Museum_Exhibits"), Some("Lore/Embervale Museum Exhibits"));
        assert_eq!(find("https://x/wiki/Hearing_Voices"), Some("Lore/Hearing Voices"));
        assert_eq!(
            find("https://x/wiki/Lore/Loraine_Crim_In_Cinder%27s_Cradle"),
            Some("Lore/Loraine Crim In Cinder’s Cradle")
        );
        assert_eq!(find("https://x/wiki/Lore"), None);
    }
}
