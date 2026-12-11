// Markers, popups and the right-click menu.
import L from "leaflet";
import { api, type Category, type Pin } from "./api";
import { attempt, h, openExternal, toast } from "./dom";
import { fromLatLng, toLatLng } from "./map";
import type { Store } from "./state";

export class PinLayer {
  private layer = L.layerGroup();
  private markers = new Map<number, L.Marker>();
  private playerMarker: L.Marker | null = null;

  constructor(private map: L.Map, private store: Store) {
    this.layer.addTo(map);
    store.addEventListener("pins", (e) => this.sync((e as CustomEvent<number[] | null>).detail));
    store.addEventListener("filters", () => this.sync(null));
    store.addEventListener("player", () => this.drawPlayer());
    map.on("contextmenu", (e: L.LeafletMouseEvent) => this.openContextMenu(e.latlng));
    this.drawPlayer();
  }

  /** Re-creates markers for the given pin ids (all when null). */
  private sync(ids: number[] | null) {
    const todo = ids ?? [...new Set([...this.markers.keys(), ...this.store.pins.keys()])];
    for (const id of todo) {
      const pin = this.store.pins.get(id);
      const old = this.markers.get(id);
      const shown = pin && this.store.isShown(pin);
      if (old && (!shown || ids)) {
        // Keep an open popup open across the update.
        const reopen = old.isPopupOpen();
        this.layer.removeLayer(old);
        this.markers.delete(id);
        if (shown && pin) this.add(pin, reopen);
      } else if (!old && shown && pin) {
        this.add(pin, false);
      }
    }
  }

  private add(pin: Pin, openPopup: boolean) {
    const cat = this.store.category(pin);
    const m = L.marker(toLatLng(pin.x, pin.y), {
      icon: pinIcon(cat, pin.found),
      title: pin.title,
      riseOnHover: true,
    });
    // Notes with a screenshot get a wider popup so the note text stays legible.
    const wide = !!pin.imageUrl;
    m.bindPopup(() => this.popup(pin.id), {
      minWidth: wide ? 380 : 260,
      maxWidth: wide ? 420 : 340,
      autoPanPadding: [40, 40],
    });
    m.addTo(this.layer);
    this.markers.set(pin.id, m);
    if (openPopup) m.openPopup();
  }

  /** Pans to a pin, showing it even if its category is hidden, and opens it. */
  focus(id: number) {
    const pin = this.store.pins.get(id);
    if (!pin) return;
    if (!this.markers.has(id)) this.add(pin, false);
    const m = this.markers.get(id)!;
    this.map.flyTo(m.getLatLng(), Math.max(this.map.getZoom(), 0), { duration: 0.6 });
    this.map.once("moveend", () => m.openPopup());
  }

  private popup(id: number): HTMLElement {
    const pin = this.store.pins.get(id)!;
    const cat = this.store.category(pin);
    const isUser = pin.wikiId === null;

    const note = h("textarea", {
      class: "note",
      rows: 2,
      placeholder: "Your note (saved automatically)",
    });
    note.value = pin.userNote;
    note.addEventListener("change", () =>
      attempt(async () => this.store.upsertPin(await api.setUserNote(pin.id, note.value))),
    );

    const found = h("input", { type: "checkbox", checked: pin.found });
    found.addEventListener("change", () =>
      attempt(async () => this.store.upsertPin(await api.setFound(pin.id, found.checked))),
    );

    const shot = pin.imageUrl ? screenshot(pin.imageUrl, pin.title) : null;

    return h(
      "div",
      { class: "pin-popup" },
      h("div", { class: "kicker", style: `--c:${cat?.color ?? "#999"}` }, cat?.name ?? "Uncategorized"),
      h("h3", {}, pin.title),
      pin.body && h("p", { class: "desc" }, pin.body),
      shot,
      h("label", { class: "found" }, found, collectibleLabel(cat)),
      note,
      h(
        "div",
        { class: "actions" },
        pin.wikiUrl && h("button", { class: "link", onclick: () => openExternal(pin.wikiUrl!) }, "Open on wiki ↗"),
        isUser && h("button", { class: "link", onclick: () => this.editUserPin(pin) }, "Edit"),
        isUser && h("button", { class: "link danger", onclick: () => this.deleteUserPin(pin) }, "Delete"),
        h("span", { class: "coords" }, `${Math.round(pin.x)}, ${Math.round(pin.y)}`),
      ),
    );
  }

  private async deleteUserPin(pin: Pin) {
    if (!confirm(`Delete “${pin.title}”?`)) return;
    await attempt(async () => {
      await api.deletePin(pin.id);
      this.store.removePin(pin.id);
    });
  }

  private editUserPin(pin: Pin) {
    const m = this.markers.get(pin.id);
    if (!m) return;
    const form = this.pinForm(pin, async (values) => {
      const updated = await attempt(() => api.updatePin(pin.id, values));
      if (updated) this.store.upsertPin(updated);
    });
    m.setPopupContent(form);
  }

  private openContextMenu(latlng: L.LatLng) {
    const { x, y } = fromLatLng(latlng);
    const popup = L.popup({ minWidth: 240 }).setLatLng(latlng);
    const menu = h(
      "div",
      { class: "pin-popup" },
      h("h3", {}, "Here"),
      h(
        "div",
        { class: "menu" },
        h("button", { onclick: () => popup.setContent(this.newPinForm(x, y, popup)) }, "＋ Add pin"),
        h(
          "button",
          {
            onclick: () => {
              this.store.setPlayer({ x, y });
              this.map.closePopup(popup);
            },
          },
          "◎ I'm here",
        ),
      ),
      h("span", { class: "coords" }, `${Math.round(x)}, ${Math.round(y)}`),
    );
    popup.setContent(menu).openOn(this.map);
  }

  private newPinForm(x: number, y: number, popup: L.Popup): HTMLElement {
    return this.pinForm(null, async (values) => {
      const pin = await attempt(() =>
        api.createPin({ x, y, categoryId: values.categoryId ?? null, title: values.title ?? "", body: values.body ?? "" }),
      );
      if (!pin) return;
      this.map.closePopup(popup);
      const cat = this.store.category(pin);
      if (cat && !this.store.visible.has(cat.key)) this.store.setCategoryVisible([cat.key], true);
      this.store.upsertPin(pin);
      toast("Pin added");
    });
  }

  private pinForm(
    pin: Pin | null,
    save: (v: { title?: string; body?: string; categoryId?: number }) => Promise<void>,
  ): HTMLElement {
    const title = h("input", { type: "text", placeholder: "Title", required: true });
    title.value = pin?.title ?? "";
    const body = h("textarea", { rows: 3, placeholder: "Note" });
    body.value = pin?.body ?? "";
    const select = h("select", {});
    // Own pins go in "My pins" by default but can join any category.
    const cats = [...this.store.categories].sort((a, b) =>
      a.kind === "user" ? -1 : b.kind === "user" ? 1 : a.name.localeCompare(b.name),
    );
    for (const c of cats) select.append(h("option", { value: String(c.id) }, c.name));
    if (pin?.categoryId != null) select.value = String(pin.categoryId);

    const form = h(
      "form",
      { class: "pin-form" },
      h("h3", {}, pin ? "Edit pin" : "New pin"),
      title,
      select,
      body,
      h("div", { class: "actions" }, h("button", { type: "submit", class: "primary" }, "Save")),
    );
    form.addEventListener("submit", (e) => {
      e.preventDefault();
      save({ title: title.value, body: body.value, categoryId: Number(select.value) });
    });
    setTimeout(() => title.focus(), 50);
    return form;
  }

  private drawPlayer() {
    const p = this.store.player;
    if (!p) {
      this.playerMarker?.remove();
      this.playerMarker = null;
      return;
    }
    if (!this.playerMarker) {
      this.playerMarker = L.marker(toLatLng(p.x, p.y), {
        icon: L.divIcon({ className: "player-icon", html: "<span></span>", iconSize: [22, 22] }),
        draggable: true,
        zIndexOffset: 1000,
        title: "You (drag to move)",
      }).addTo(this.map);
      this.playerMarker.on("dragend", () => this.store.setPlayer(fromLatLng(this.playerMarker!.getLatLng())));
    } else {
      this.playerMarker.setLatLng(toLatLng(p.x, p.y));
    }
  }
}

/**
 * In-game screenshot of the note from the wiki: its text plus where it lies.
 * Click for full size. Hidden if it can't load (offline, file gone).
 */
function screenshot(url: string, title: string): HTMLElement {
  const img = h("img", { src: url, alt: `Screenshot: ${title}`, loading: "lazy", decoding: "async" });
  const box = h("button", { class: "lore-image", title: "Click to enlarge", onclick: () => openLightbox(url, title) }, img);
  img.addEventListener("error", () => box.remove());
  return box;
}

function openLightbox(url: string, title: string) {
  const close = () => {
    overlay.remove();
    document.removeEventListener("keydown", onKey, true);
  };
  const onKey = (e: KeyboardEvent) => {
    if (e.key !== "Escape") return;
    // Esc closes the picture only, not the popup behind it.
    e.stopImmediatePropagation();
    close();
  };
  const overlay = h("div", { class: "lightbox", onclick: close }, h("img", { src: url, alt: `Screenshot: ${title}` }));
  document.addEventListener("keydown", onKey, true);
  document.body.append(overlay);
}

function collectibleLabel(cat: Category | undefined): string {
  if (!cat) return "Done";
  if (cat.kind === "lore") return "Found / read";
  if (cat.kind === "poi") return "Visited";
  return "Found";
}

const iconCache = new Map<string, L.DivIcon>();

function pinIcon(cat: Category | undefined, found: boolean): L.DivIcon {
  const key = `${cat?.id ?? "none"}:${found}`;
  let icon = iconCache.get(key);
  if (!icon) {
    const big = cat?.kind === "poi";
    const size = big ? 30 : 24;
    const img = cat?.icon ? `<img src="/icons/${encodeURI(cat.icon)}" alt="" draggable="false">` : "";
    icon = L.divIcon({
      className: `pin-icon kind-${cat?.kind ?? "user"}${found ? " found" : ""}`,
      html: `<span style="--c:${cat?.color ?? "#7ee081"}">${img}</span>`,
      iconSize: [size, size],
      iconAnchor: [size / 2, size / 2],
      popupAnchor: [0, -size / 2],
    });
    iconCache.set(key, icon);
  }
  return icon;
}
