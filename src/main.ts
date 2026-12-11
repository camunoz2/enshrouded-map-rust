import "leaflet/dist/leaflet.css";
import "./style.css";

import { open, save } from "@tauri-apps/plugin-dialog";
import { api } from "./api";
import { attempt, h, openExternal, toast } from "./dom";
import { createMap, loadTileMeta } from "./map";
import { PinLayer } from "./pins";
import { Sidebar } from "./sidebar";
import { Store } from "./state";

async function main() {
  const mapEl = document.getElementById("map")!;
  const meta = await loadTileMeta();
  if (!meta) {
    mapEl.replaceChildren(
      h(
        "div",
        { class: "empty" },
        h("h2", {}, "The map hasn't been downloaded yet"),
        h("p", {}, "Run “npm run import-wiki” in the project folder, then start the app again."),
      ),
    );
    return;
  }

  const store = new Store();
  const map = createMap(mapEl, meta);
  const pins = new PinLayer(map, store);
  const sidebar = new Sidebar(store, pins);

  const reload = async () => {
    const [categories, all] = await Promise.all([api.listCategories(), api.listPins()]);
    store.setData(categories, all);
    if (!all.some((p) => p.wikiId)) {
      toast("No wiki markers loaded. Run “npm run import-wiki”, then restart the app.", "error");
    }
  };
  await attempt(reload);
  sidebar.render();

  // Esc closes an open popup.
  document.addEventListener("keydown", (e) => {
    if (e.key === "Escape") map.closePopup();
  });

  // Links marked data-external open in the browser, not in the app window.
  document.addEventListener("click", (e) => {
    const a = (e.target as HTMLElement).closest<HTMLAnchorElement>("a[data-external]");
    if (!a) return;
    e.preventDefault();
    openExternal(a.href);
  });

  document.getElementById("btn-export")!.addEventListener("click", async () => {
    const path = await save({
      defaultPath: `embervale-progress-${new Date().toISOString().slice(0, 10)}.json`,
      filters: [{ name: "Backup", extensions: ["json"] }],
    });
    if (path && (await attempt(() => api.exportProgress(path))) !== undefined) toast("Progress backed up");
  });

  document.getElementById("btn-import")!.addEventListener("click", async () => {
    const path = await open({ multiple: false, filters: [{ name: "Backup", extensions: ["json"] }] });
    if (typeof path !== "string") return;
    const r = await attempt(() => api.importProgress(path));
    if (!r) return;
    await attempt(reload);
    const skipped = r.unknownWikiIds.length ? ` ${r.unknownWikiIds.length} entries no longer exist on the wiki.` : "";
    toast(`Restored ${r.foundMarked} found items, ${r.notesSet} notes and ${r.userPinsAdded} pins.${skipped}`);
  });

  document.getElementById("btn-reseed")!.addEventListener("click", async () => {
    const r = await attempt(() => api.reseed());
    if (!r) return;
    await attempt(reload);
    toast(`Reloaded ${r.upserted} wiki markers. Your progress is kept.`);
  });
}

main();
