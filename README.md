<p align="center">
  <img src="docs/icon.png" width="128" height="128" alt="Embervale Notes icon: a lore page and an ember map pin">
</p>

<h1 align="center">Embervale Notes</h1>

<p align="center">
  A desktop map of every lore note in <b>Enshrouded</b>, with a checklist of what you've already read.<br>
  Rust + Tauri 2 + Leaflet. Windows first; runs on Linux too.
</p>

> Open the map, click a note, see the in-game screenshot of where it lies, tick it off.

Embervale Notes is a small desktop app you keep open next to the game, for example on a second
Windows virtual desktop. It doesn't touch the game's files or memory, and it doesn't draw over the
game: it's an ordinary window that uses very little while you're playing.

## Who it's for

**Players hunting lore notes.** Enshrouded has 535 lore entries (notes, inscriptions and a few that
come from looting an item), spread over the whole of Embervale. The in-game journal tells you which
series you're missing, not where the pages are. This app shows every one of them on the map, groups
them by series and remembers which ones you've found.

**People who want to build it or change it.** The map and the marker data come from the community
[Enshrouded Wiki](https://enshrouded.wiki.gg/wiki/Map) and are not in this repository. You download
them once with the importer (`npm run import-wiki`); after that the build works offline.

## What it does

**Shows where each note is, with the in-game screenshot.** Clicking a marker opens a popup with the
note's title, its series and page (`A Devious Performance (1/2)`), and the wiki's screenshot of the
note in place, text included. Click the picture to see it full size. 530 of the 535 lore notes have
one. The popup is built in `popup()` and `screenshot()` in `src/pins.ts`. Screenshots load from the
wiki when you open a note; with no connection they simply don't appear.

**Keeps your progress.** Each marker has a *Found* checkbox and a personal note field. Both are
stored in SQLite (`pins.sqlite` in the app data folder) by `crates/core/src/db.rs`. The header counts
found lore notes, and each category in the sidebar shows `found/total` with a progress line.

**Lists the notes of a category.** Click a category in the sidebar to unfold its markers, series
together and in page order. Click one to fly to it. The checkbox next to the category only shows or
hides it on the map (`categoryRow()` and `categoryPins()` in `src/sidebar.ts`).

**Finds things.** The search box matches titles, wiki descriptions, category names and your own notes, in every category, shown or not. *Hide what
I've found* removes found markers from the map, the search results and the category lists.

**Tells you what's closest.** Right-click the map → *I'm here* drops a gold marker you can drag.
The sidebar then lists the six closest unfound markers in the categories you're showing
(`nearestUnfound()` in `src/state.ts`). There is no automatic position tracking.

**Lets you add your own pins.** Right-click → *Add pin*. Own pins can go in any category and can be
edited or deleted; wiki pins can't, only marked.

**Survives wiki updates.** Re-running the importer and restarting the app updates titles, positions
and pictures, but never your found flags or notes. A wiki marker that disappears is removed unless
you marked it or wrote a note on it (`apply_seed()` in `crates/core/src/db.rs`). The app re-applies
the seed only when the file changed; *Reload wiki data* forces it.

**Backs up your progress.** *Back up progress* writes found flags, notes and own pins to a JSON file;
*Restore backup* reads it back, also into a fresh install.

**Stays light in the background.** When the window loses focus, the app asks WebView2 for its
low-memory mode (`set_low_memory()` in `src-tauri/src/window.rs`). A second launch focuses the window
that's already open. The window remembers its size, position and maximized state, and ignores a
saved position on a monitor that's no longer there.

### Categories

| Group | What's in it |
|---|---|
| Lore notes | 535 entries in 15 categories, by region or theme. *Lore Acquisition Locations* are the 6 entries you get by looting an item (a weapon on a body, a chest) instead of reading a page. *Physical Inscriptions* are carved texts. |
| Collectibles | Fossils, paintings, music sheets, miniature models, map pieces and more. |
| Quests | Quest locations. |
| Places | Villages, caves, Flame Shrines, Ancient Vaults, fast travel points, unlocks. Hidden by default. |
| My pins | Your own pins. |

## How the data gets in

`tools/import-wiki` is a one-shot Rust program. It:

1. Reads the wiki's DataMaps pages (`Map:Embervale` and the pages it includes) and turns their
   groups and markers into `data/seed.json` (`tools/import-wiki/src/markers.rs`).
2. Fills in screenshots the map data lacks from the "Location" gallery of each lore article,
   matching captions to note titles, and works around a few broken article links on the wiki
   (`tools/import-wiki/src/lore_images.rs`).
3. Replaces `Special:FilePath` links with the direct `/images/` URLs: the wiki answers web views on
   `Special:FilePath` with a bot check (HTTP 403), so those pictures would never load in the app.
4. Downloads the category icons into `public/icons/` and cuts the map background into a Leaflet
   tile pyramid in `public/tiles/` (`tools/import-wiki/src/tiles.rs`).

Downloads are cached in `data/raw/` and requested slowly, one at a time, with a descriptive
User-Agent (`tools/import-wiki/src/fetch.rs`). HTTP 429 is retried after the server's `Retry-After`.

Coordinates everywhere are the wiki's world coordinates: x east and y north, from 0 to 10240. The
importer stops if the wiki ever changes that coordinate system.

## Technologies

| What | For |
|---|---|
| [Tauri 2](https://v2.tauri.app/) | Desktop shell; WebView2 on Windows, WebKitGTK on Linux. Plugins: single-instance, dialog, opener. |
| Rust + [rusqlite](https://github.com/rusqlite/rusqlite) (`bundled`) | Storage, migrations via `PRAGMA user_version`, all reads and writes behind Tauri commands. |
| TypeScript + [Vite](https://vite.dev/) | Frontend build. No UI framework: a 20-line `h()` helper in `src/dom.ts` builds the DOM, and wiki text always goes in as text, never as HTML. |
| [Leaflet](https://leafletjs.com/) | The map, with `L.CRS.Simple` in world coordinates. |
| `reqwest`, `image`, `rayon` | Importer: downloads, tiling, parallel resizing. |

## Layout

```
crates/core/         SQLite storage, data model, seed loading. Tested; needs no Tauri.
tools/import-wiki/   wiki → data/seed.json, public/tiles/, public/icons/
src-tauri/           Tauri app: commands (src/commands.rs), window behaviour (src/window.rs), icons
src/                 frontend: map.ts (Leaflet setup), pins.ts (markers, popups), sidebar.ts, state.ts
data/                seed.json and the download cache (git-ignored)
public/              tiles and icons from the importer (git-ignored)
```

The rule: everything that comes from the wiki is generated by the importer and stays out of git.
Everything in git is code, the app icon and docs.

## Building it

Requirements: Rust (stable) and Node 20+.
On Windows: the MSVC build tools; WebView2 is part of Windows 10 and 11.
On Linux: WebKitGTK 4.1 and the other [Tauri prerequisites](https://v2.tauri.app/start/prerequisites/).

```sh
npm install
npm run import-wiki     # ~140 MB download, cached in data/raw; writes seed, tiles, icons
npm run tauri build     # Windows installer in target/release/bundle/nsis
```

The import has to run before the first build: the app bundles `data/seed.json` and the tiles, and
the build fails without them.

| Command | What it does |
|---|---|
| `npm run tauri dev` | Runs the app with hot reload. |
| `npm run tauri build -- --no-bundle` | Builds `target/release/enshrouded-map.exe` without an installer. |
| `npm run import-wiki` | Re-imports, using the cache. |
| `cargo run --release -p import-wiki -- --refresh` | Re-downloads everything. |
| `… -- --skip-tiles --skip-icons` | Only rebuilds `seed.json`. |
| `… -- --preview` | Also writes `data/preview.png` with every marker drawn on the map, to check alignment. |
| `cargo test` | Core and importer tests (the Tauri crate is not a default member, so this runs without WebKitGTK). |
| `npm run typecheck` | TypeScript check. |

There are no environment variables. The app keeps its data in the platform's app data folder
(`%APPDATA%\local.enshrouded-map.overlay` on Windows).

## Credits and licence

The code is under the [MIT licence](LICENSE).

The map markers, descriptions and screenshots come from the
[Enshrouded Wiki](https://enshrouded.wiki.gg/) and its contributors, under
[CC BY-SA 4.0](https://creativecommons.org/licenses/by-sa/4.0/). The app credits them in its sidebar.
The map art and screenshots show Enshrouded, which belongs to Keen Games. None of it is in this
repository; the importer downloads it to your machine for your own use. This is a fan project, not
affiliated with Keen Games or wiki.gg.

## Known gaps

- 5 lore notes have no screenshot: *Assembly Record — 391st Council Proceedings*, and *Orpheus*,
  *Ony*, *Mae* and *Polaris*, which the wiki map links to the general Lore page.
- Screenshots need an internet connection; they're not cached by the app.
- Your position is set by hand. Matching a capture of the in-game map against the wiki map was
  planned but not attempted.
- Only tested on Windows 11 and on Arch Linux under WSLg. No macOS build.
- No screenshot of the app in this README yet: the map art would have to be shown under the game's
  copyright.

## Contributing

See [CONTRIBUTING.md](CONTRIBUTING.md).
