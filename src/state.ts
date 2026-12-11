// App state shared by the map layer and the sidebar.
import type { Category, Pin } from "./api";

export interface Point {
  x: number;
  y: number;
}

export interface CategoryProgress {
  total: number;
  found: number;
}

const VISIBLE_KEY = "visibleCategories";
const KNOWN_KEY = "knownCategories";
const HIDE_FOUND_KEY = "hideFound";
const PLAYER_KEY = "player";

/** Events: "pins" (detail: changed pin ids, or null for all), "filters", "player". */
export class Store extends EventTarget {
  categories: Category[] = [];
  catById = new Map<number, Category>();
  pins = new Map<number, Pin>();
  visible = new Set<string>();
  hideFound = localStorage.getItem(HIDE_FOUND_KEY) === "1";
  search = "";
  player: Point | null = readJson<Point>(PLAYER_KEY);

  setData(categories: Category[], pins: Pin[]) {
    this.categories = categories;
    this.catById = new Map(categories.map((c) => [c.id, c]));
    this.pins = new Map(pins.map((p) => [p.id, p]));
    const saved = readJson<string[]>(VISIBLE_KEY);
    this.visible = new Set(saved ?? categories.filter((c) => c.defaultVisible).map((c) => c.key));
    // Categories that became shown-by-default after the user saved filters
    // (e.g. building blocks, quests) start visible once; later choices stick.
    const known = new Set(readJson<string[]>(KNOWN_KEY) ?? []);
    if (saved) {
      for (const c of categories) if (c.defaultVisible && !known.has(c.key)) this.visible.add(c.key);
      localStorage.setItem(VISIBLE_KEY, JSON.stringify([...this.visible]));
    }
    localStorage.setItem(KNOWN_KEY, JSON.stringify(categories.map((c) => c.key)));
    this.emit("pins", null);
    this.emit("filters");
  }

  upsertPin(pin: Pin) {
    this.pins.set(pin.id, pin);
    this.emit("pins", [pin.id]);
  }

  removePin(id: number) {
    this.pins.delete(id);
    this.emit("pins", [id]);
  }

  setCategoryVisible(keys: string[], on: boolean) {
    for (const k of keys) on ? this.visible.add(k) : this.visible.delete(k);
    localStorage.setItem(VISIBLE_KEY, JSON.stringify([...this.visible]));
    this.emit("filters");
  }

  setHideFound(on: boolean) {
    this.hideFound = on;
    localStorage.setItem(HIDE_FOUND_KEY, on ? "1" : "0");
    this.emit("filters");
  }

  setSearch(q: string) {
    this.search = q.trim().toLowerCase();
    this.emit("filters");
  }

  setPlayer(p: Point | null) {
    this.player = p;
    if (p) localStorage.setItem(PLAYER_KEY, JSON.stringify(p));
    else localStorage.removeItem(PLAYER_KEY);
    this.emit("player");
  }

  category(pin: Pin): Category | undefined {
    return pin.categoryId == null ? undefined : this.catById.get(pin.categoryId);
  }

  matchesSearch(pin: Pin): boolean {
    if (!this.search) return true;
    const hay = `${pin.title}\n${pin.body}\n${pin.userNote}\n${this.category(pin)?.name ?? ""}`.toLowerCase();
    return this.search.split(/\s+/).every((w) => hay.includes(w));
  }

  /** A search shows matches from every category; otherwise the toggles decide. */
  isShown(pin: Pin): boolean {
    if (this.hideFound && pin.found) return false;
    if (this.search) return this.matchesSearch(pin);
    const cat = this.category(pin);
    return cat ? this.visible.has(cat.key) : true;
  }

  progress(): Map<number, CategoryProgress> {
    const out = new Map<number, CategoryProgress>();
    for (const p of this.pins.values()) {
      if (p.categoryId == null) continue;
      const e = out.get(p.categoryId) ?? { total: 0, found: 0 };
      e.total++;
      if (p.found) e.found++;
      out.set(p.categoryId, e);
    }
    return out;
  }

  /** Unfound pins in visible collectible categories, closest first. */
  nearestUnfound(from: Point, limit: number): { pin: Pin; dist: number }[] {
    const out: { pin: Pin; dist: number }[] = [];
    for (const p of this.pins.values()) {
      const cat = this.category(p);
      if (p.found || !cat?.collectible || !this.visible.has(cat.key)) continue;
      out.push({ pin: p, dist: Math.hypot(p.x - from.x, p.y - from.y) });
    }
    return out.sort((a, b) => a.dist - b.dist).slice(0, limit);
  }

  private emit(type: string, detail: unknown = null) {
    this.dispatchEvent(new CustomEvent(type, { detail }));
  }
}

function readJson<T>(key: string): T | null {
  try {
    const v = localStorage.getItem(key);
    return v ? (JSON.parse(v) as T) : null;
  } catch {
    return null;
  }
}
