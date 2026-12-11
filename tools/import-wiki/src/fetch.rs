//! Polite, cached downloads from the wiki.
//!
//! File URLs are resolved in batches through the MediaWiki API and fetched
//! directly from /images/, each file once. HTTP 429 is retried after the
//! server's Retry-After.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::thread::sleep;
use std::time::Duration;

use anyhow::{bail, Context, Result};
use serde_json::Value;

use crate::WIKI;

/// Generic client name; no personal details in requests.
const USER_AGENT: &str = "embervale-notes-importer/0.1 (+https://github.com/camunoz2/enshrouded-map-rust)";
const PAUSE: Duration = Duration::from_millis(700);
const MAX_RETRIES: u32 = 6;

pub struct Client {
    http: reqwest::blocking::Client,
    cache: PathBuf,
    refresh: bool,
}

impl Client {
    pub fn new(cache: PathBuf, refresh: bool) -> Result<Self> {
        let http = reqwest::blocking::Client::builder()
            .user_agent(USER_AGENT)
            .timeout(Duration::from_secs(120))
            .build()?;
        Ok(Client { http, cache, refresh })
    }

    /// Raw JSON of a DataMaps page such as `Map:Embervale/Lore`.
    pub fn page_json(&self, title: &str) -> Result<Value> {
        let file = self.cache.join(format!("{}.json", title.trim_start_matches("Map:").replace('/', "_")));
        let text = if file.exists() && !self.refresh {
            std::fs::read_to_string(&file)?
        } else {
            let url = format!("{WIKI}/wiki/{}?action=raw", encode_title(title));
            let text = self.get(&url)?.text()?;
            std::fs::write(&file, &text)?;
            text
        };
        serde_json::from_str(&text).with_context(|| format!("{title} is not valid JSON"))
    }

    /// Raw wikitext of the article an `article_url` link points to (the
    /// `#anchor` is dropped). Cached in `<cache>/articles/`.
    pub fn article_wikitext(&self, url: &str) -> Result<String> {
        let url = url.split('#').next().unwrap_or(url);
        let path = url.strip_prefix(&format!("{WIKI}/wiki/")).context("not a wiki article link")?;
        let dir = self.cache.join("articles");
        std::fs::create_dir_all(&dir)?;
        let file = dir.join(format!("{}.txt", path.replace(['/', '%', ':'], "_")));
        if file.exists() && !self.refresh {
            return Ok(std::fs::read_to_string(&file)?);
        }
        let text = self.get(&format!("{WIKI}/wiki/{path}?action=raw"))?.text()?;
        std::fs::write(&file, &text)?;
        Ok(text)
    }

    /// Titles of all pages under `Lore/`.
    pub fn lore_pages(&self) -> Result<Vec<String>> {
        let mut titles = Vec::new();
        let mut from = String::new();
        loop {
            let mut query = vec![
                ("action", "query"),
                ("format", "json"),
                ("list", "allpages"),
                ("apprefix", "Lore/"),
                ("aplimit", "500"),
            ];
            if !from.is_empty() {
                query.push(("apcontinue", &from));
            }
            let resp: Value = self.http_get_with_query(&format!("{WIKI}/api.php"), &query)?.json()?;
            for p in resp["query"]["allpages"].as_array().into_iter().flatten() {
                if let Some(t) = p["title"].as_str() {
                    titles.push(t.to_string());
                }
            }
            match resp["continue"]["apcontinue"].as_str() {
                Some(next) => from = next.to_string(),
                None => return Ok(titles),
            }
        }
    }

    /// Downloads wiki files (by name, without `File:`) into `dir`, skipping
    /// ones already there. Returns name → local path for every file found;
    /// names the wiki doesn't know are reported and left out.
    pub fn cached_files(&self, names: &[String], dir: &Path) -> Result<HashMap<String, PathBuf>> {
        std::fs::create_dir_all(dir)?;
        let local = |name: &str| dir.join(name.replace(' ', "_"));
        let mut out = HashMap::new();
        let mut missing: Vec<String> = Vec::new();
        for n in names {
            if local(n).exists() && !self.refresh {
                out.insert(n.clone(), local(n));
            } else if !missing.contains(n) {
                missing.push(n.clone());
            }
        }
        if missing.is_empty() {
            return Ok(out);
        }
        let urls = self.resolve_file_urls(&missing)?;
        for (i, name) in missing.iter().enumerate() {
            let Some(url) = urls.get(name) else {
                eprintln!("  wiki has no file {name:?}");
                continue;
            };
            let bytes = self.get(url)?.bytes()?;
            std::fs::write(local(name), &bytes)?;
            out.insert(name.clone(), local(name));
            if (i + 1) % 10 == 0 {
                println!("  {}/{} files", i + 1, missing.len());
            }
        }
        Ok(out)
    }

    /// File name → direct URL, 50 names per API call.
    pub fn resolve_file_urls(&self, names: &[String]) -> Result<HashMap<String, String>> {
        let mut urls = HashMap::new();
        for chunk in names.chunks(50) {
            let titles: Vec<String> = chunk.iter().map(|n| format!("File:{n}")).collect();
            let resp: Value = self
                .http_get_with_query(
                    &format!("{WIKI}/api.php"),
                    &[
                        ("action", "query"),
                        ("format", "json"),
                        ("prop", "imageinfo"),
                        ("iiprop", "url"),
                        ("titles", &titles.join("|")),
                    ],
                )?
                .json()?;
            let q = &resp["query"];
            // Requested title → title the wiki uses (spaces, capital first letter).
            let mut canonical: HashMap<String, String> = HashMap::new();
            for n in q["normalized"].as_array().into_iter().flatten() {
                if let (Some(from), Some(to)) = (n["from"].as_str(), n["to"].as_str()) {
                    canonical.insert(from.to_string(), to.to_string());
                }
            }
            let mut by_title: HashMap<String, String> = HashMap::new();
            for page in q["pages"].as_object().into_iter().flat_map(|o| o.values()) {
                if let (Some(t), Some(u)) = (page["title"].as_str(), page["imageinfo"][0]["url"].as_str()) {
                    by_title.insert(t.to_string(), u.to_string());
                }
            }
            for (name, title) in chunk.iter().zip(&titles) {
                let t = canonical.get(title).unwrap_or(title);
                if let Some(u) = by_title.get(t) {
                    urls.insert(name.clone(), u.clone());
                }
            }
        }
        Ok(urls)
    }

    fn get(&self, url: &str) -> Result<reqwest::blocking::Response> {
        self.http_get_with_query(url, &[])
    }

    fn http_get_with_query(&self, url: &str, query: &[(&str, &str)]) -> Result<reqwest::blocking::Response> {
        for attempt in 0..=MAX_RETRIES {
            sleep(PAUSE);
            let resp = self.http.get(url).query(query).send().with_context(|| format!("GET {url}"))?;
            let status = resp.status();
            if status.is_success() {
                return Ok(resp);
            }
            if (status.as_u16() == 429 || status.is_server_error()) && attempt < MAX_RETRIES {
                let wait = resp
                    .headers()
                    .get(reqwest::header::RETRY_AFTER)
                    .and_then(|v| v.to_str().ok())
                    .and_then(|v| v.parse::<u64>().ok())
                    .unwrap_or(15 * (attempt as u64 + 1));
                eprintln!("  HTTP {status} for {url}; waiting {wait}s");
                sleep(Duration::from_secs(wait));
                continue;
            }
            bail!("GET {url}: HTTP {status}");
        }
        unreachable!()
    }
}

/// MediaWiki title → URL path segment: spaces become underscores, the rest is
/// percent-encoded except characters MediaWiki uses literally.
pub fn encode_title(title: &str) -> String {
    let mut out = String::with_capacity(title.len());
    for b in title.replace(' ', "_").bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' | b'/' | b':' | b'(' | b')'
            | b'!' | b',' => out.push(b as char),
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

/// Link to a wiki article, keeping a `#section` anchor.
pub fn article_url(article: &str) -> String {
    match article.split_once('#') {
        Some((page, anchor)) => format!("{WIKI}/wiki/{}#{}", encode_title(page), encode_title(anchor)),
        None => format!("{WIKI}/wiki/{}", encode_title(article)),
    }
}

/// Link to a wiki file through Special:FilePath. Fine for the importer, but
/// the wiki answers browsers there with a bot check (HTTP 403), so the seed
/// stores the direct /images/ URL instead (see `lore_images::direct_urls`).
pub fn file_url(name: &str) -> String {
    format!("{WIKI}/wiki/Special:FilePath/{}", encode_title(name))
}

pub const FILE_PATH_PREFIX: &str = "/wiki/Special:FilePath/";

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encodes_titles() {
        assert_eq!(encode_title("Lore/A Cry For Help"), "Lore/A_Cry_For_Help");
        assert_eq!(encode_title("Alchemist's Backpain"), "Alchemist%27s_Backpain");
        assert_eq!(encode_title("Ony's Map Piece.png"), "Ony%27s_Map_Piece.png");
    }

    #[test]
    fn article_with_anchor() {
        assert_eq!(
            article_url("Collectibles#Fossils"),
            "https://enshrouded.wiki.gg/wiki/Collectibles#Fossils"
        );
    }
}
