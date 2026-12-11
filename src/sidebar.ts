// Sidebar: search results, nearest unfound, category toggles with progress.
import type { Category, Kind, Pin } from "./api";
import { h } from "./dom";
import type { PinLayer } from "./pins";
import type { Store } from "./state";

const GROUPS: { kind: Kind; title: string }[] = [
  { kind: "lore", title: "Lore notes" },
  { kind: "collectible", title: "Collectibles" },
  { kind: "quest", title: "Quests" },
  { kind: "poi", title: "Places" },
  { kind: "user", title: "My pins" },
];
const OPEN_KEY = "openGroups";
const OPEN_CATS_KEY = "openCategories";

export class Sidebar {
  private open = new Set<Kind>(JSON.parse(localStorage.getItem(OPEN_KEY) ?? '["lore"]'));
  /** Categories whose list of markers is unfolded. */
  private openCats = new Set<string>(JSON.parse(localStorage.getItem(OPEN_CATS_KEY) ?? "[]"));

  constructor(
    private store: Store,
    private pins: PinLayer,
  ) {
    const search = document.getElementById("search") as HTMLInputElement;
    search.addEventListener("input", () => store.setSearch(search.value));
    search.addEventListener("keydown", (e) => {
      if (e.key === "Escape" && search.value) {
        e.stopPropagation();
        search.value = "";
        store.setSearch("");
      }
    });
    const hideFound = document.getElementById("hide-found") as HTMLInputElement;
    hideFound.checked = store.hideFound;
    hideFound.addEventListener("change", () => store.setHideFound(hideFound.checked));

    const all = () => this.render();
    store.addEventListener("pins", all);
    store.addEventListener("filters", all);
    store.addEventListener("player", () => this.renderNearest());
  }

  render() {
    this.renderTally();
    this.renderResults();
    this.renderNearest();
    this.renderCategories();
  }

  private renderTally() {
    let total = 0;
    let found = 0;
    for (const p of this.store.pins.values()) {
      if (this.store.category(p)?.kind !== "lore") continue;
      total++;
      if (p.found) found++;
    }
    document.getElementById("tally-found")!.textContent = String(found);
    document.getElementById("tally-rest")!.textContent = `of ${total} lore notes found`;
  }

  private renderResults() {
    const el = document.getElementById("results")!;
    if (!this.store.search) {
      el.hidden = true;
      return;
    }
    const matches = [...this.store.pins.values()].filter((p) => this.store.isShown(p));
    el.hidden = false;
    el.replaceChildren(
      h("h2", {}, matches.length ? `${matches.length} matches` : "No matches"),
      matches.length === 0
        ? h("p", { class: "hint" }, this.store.hideFound ? "Found items are hidden. Untick “Hide what I've found” to search them too." : "Try part of a title or a place name.")
        : h("ol", { class: "pin-list" }, ...matches.slice(0, 60).map((p) => this.pinRow(p))),
    );
  }

  private renderNearest() {
    // Only once you've marked where you are (right-click → I'm here), and not while searching.
    const el = document.getElementById("nearest")!;
    const player = this.store.player;
    el.hidden = !player || !!this.store.search;
    if (el.hidden || !player) return;
    const list = this.store.nearestUnfound(player, 6);
    el.replaceChildren(
      h("h2", {}, "Closest to you"),
      list.length
        ? h("ol", { class: "pin-list" }, ...list.map(({ pin, dist }) => this.pinRow(pin, dist)))
        : h("p", { class: "hint" }, "Nothing left to find in the categories you're showing."),
    );
  }

  private pinRow(pin: Pin, dist?: number, meta?: string) {
    const cat = this.store.category(pin);
    return h(
      "li",
      {},
      h(
        "button",
        { class: `pin-row${pin.found ? " found" : ""}`, onclick: () => this.pins.focus(pin.id) },
        h("span", { class: "swatch", style: `--c:${cat?.color ?? "#999"}` }),
        h("span", { class: "row-title" }, pin.title),
        h(
          "span",
          { class: "row-meta" },
          meta ?? (dist === undefined ? (cat?.name ?? "") : `${Math.round(dist)} away`),
        ),
      ),
    );
  }

  private renderCategories() {
    const el = document.getElementById("categories")!;
    const progress = this.store.progress();
    const groups = GROUPS.map(({ kind, title }) => {
      const cats = this.store.categories
        .filter((c) => c.kind === kind)
        .sort((a, b) => a.name.localeCompare(b.name));
      if (!cats.length) return null;
      let total = 0;
      let found = 0;
      for (const c of cats) {
        const p = progress.get(c.id);
        total += p?.total ?? 0;
        found += p?.found ?? 0;
      }
      const shown = cats.filter((c) => this.store.visible.has(c.key)).length;
      const toggleAll = h("input", {
        type: "checkbox",
        checked: shown === cats.length,
        title: "Show or hide the whole group",
        "aria-label": `Show all ${title}`,
      });
      toggleAll.indeterminate = shown > 0 && shown < cats.length;
      toggleAll.addEventListener("click", (e) => e.stopPropagation());
      toggleAll.addEventListener("change", () =>
        this.store.setCategoryVisible(cats.map((c) => c.key), toggleAll.checked),
      );

      const details = h(
        "details",
        { class: `group kind-${kind}`, open: this.open.has(kind) },
        h(
          "summary",
          {},
          toggleAll,
          h("span", { class: "group-title" }, title),
          kind !== "poi" && kind !== "user" && h("span", { class: "count" }, `${found}/${total}`),
        ),
        h("ul", {}, ...cats.map((c) => this.categoryRow(c, progress.get(c.id)))),
      );
      details.addEventListener("toggle", () => {
        details.open ? this.open.add(kind) : this.open.delete(kind);
        localStorage.setItem(OPEN_KEY, JSON.stringify([...this.open]));
      });
      return details;
    });
    el.replaceChildren(...groups.filter((g): g is HTMLDetailsElement => g !== null));
  }

  private categoryRow(c: Category, p: { total: number; found: number } | undefined) {
    const total = p?.total ?? 0;
    const found = p?.found ?? 0;
    const open = this.openCats.has(c.key);
    const box = h("input", {
      type: "checkbox",
      checked: this.store.visible.has(c.key),
      title: "Show on the map",
      "aria-label": `Show ${c.name} on the map`,
    });
    box.addEventListener("click", (e) => e.stopPropagation());
    box.addEventListener("change", () => this.store.setCategoryVisible([c.key], box.checked));
    const showProgress = c.collectible && total > 0;
    const pct = total ? (found / total) * 100 : 0;
    // Clicking the row (not the checkbox) unfolds the list of its markers.
    const row = h(
      "div",
      {
        class: `cat-row${total > 0 && found === total ? " complete" : ""}${open ? " open" : ""}`,
        role: "button",
        tabindex: 0,
        "aria-expanded": String(open),
        onclick: () => this.toggleCategory(c.key),
        onkeydown: (e: Event) => {
          const k = (e as KeyboardEvent).key;
          if (k === "Enter" || k === " ") {
            e.preventDefault();
            this.toggleCategory(c.key);
          }
        },
      },
      box,
      c.icon ? h("img", { src: `/icons/${c.icon}`, alt: "", class: "cat-icon" }) : h("span", { class: "swatch", style: `--c:${c.color}` }),
      h("span", { class: "cat-name" }, c.name.replace(/^Lore: /, "")),
      h("span", { class: "count" }, showProgress ? `${found}/${total}` : String(total)),
      h("span", { class: "chevron", "aria-hidden": "true" }, "›"),
      showProgress && h("span", { class: "burn", style: `--p:${pct}%` }),
    );
    return h("li", {}, row, open && this.categoryPins(c));
  }

  private toggleCategory(key: string) {
    this.openCats.has(key) ? this.openCats.delete(key) : this.openCats.add(key);
    localStorage.setItem(OPEN_CATS_KEY, JSON.stringify([...this.openCats]));
    this.renderCategories();
  }

  /** The category's markers, series together and in page order (wiki descriptions start with "Series (n/m)"). */
  private categoryPins(c: Category) {
    const pins = [...this.store.pins.values()]
      .filter((p) => p.categoryId === c.id && !(this.store.hideFound && p.found))
      .sort(
        (a, b) =>
          a.body.localeCompare(b.body, undefined, { numeric: true }) ||
          a.title.localeCompare(b.title, undefined, { numeric: true }),
      );
    if (!pins.length) {
      return h("p", { class: "hint cat-pins" }, this.store.hideFound ? "All found." : "Nothing here yet.");
    }
    return h("ol", { class: "pin-list cat-pins" }, ...pins.map((p) => this.pinRow(p, undefined, series(p.body))));
  }
}

/** "A Devious Performance (1/2). Inside…" → "1/2"; empty when the text has no page number. */
function series(body: string): string {
  return body.match(/\((\d+\/\d+)\)/)?.[1] ?? "";
}
