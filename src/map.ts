// Leaflet map in world coordinates.
//
// Leaflet's (lat, lng) is (y, x) in world units. At zoom z one world unit is
// 2^z pixels and pixel (0, 0) is the north-west corner, which matches the
// tile pyramid tools/import-wiki writes to public/tiles.
import L from "leaflet";

export interface TileMeta {
  worldSize: number;
  tileSize: number;
  minZoom: number;
  maxNativeZoom: number;
  ext: string;
  backdrop: string;
}

export const toLatLng = (x: number, y: number) => L.latLng(y, x);
export const fromLatLng = (ll: L.LatLng) => ({ x: ll.lng, y: ll.lat });

export async function loadTileMeta(): Promise<TileMeta | null> {
  try {
    const res = await fetch("/tiles/meta.json");
    return res.ok ? ((await res.json()) as TileMeta) : null;
  } catch {
    return null;
  }
}

const VIEW_KEY = "view";

export function createMap(el: HTMLElement, meta: TileMeta): L.Map {
  const size = meta.worldSize;
  const crs = L.extend({}, L.CRS.Simple, {
    transformation: new L.Transformation(1, 0, -1, size),
  }) as L.CRS;
  const bounds = L.latLngBounds([0, 0], [size, size]);

  const map = L.map(el, {
    crs,
    minZoom: meta.minZoom,
    maxZoom: meta.maxNativeZoom + 2,
    zoomSnap: 0.5,
    zoomDelta: 0.5,
    wheelPxPerZoomLevel: 90,
    maxBounds: bounds.pad(0.1),
    maxBoundsViscosity: 0.8,
    attributionControl: true,
    zoomControl: false,
  });
  el.style.background = meta.backdrop;

  L.tileLayer(`/tiles/{z}/{x}/{y}.${meta.ext}`, {
    tileSize: meta.tileSize,
    minZoom: meta.minZoom,
    minNativeZoom: meta.minZoom,
    maxNativeZoom: meta.maxNativeZoom,
    maxZoom: meta.maxNativeZoom + 2,
    noWrap: true,
    bounds,
    attribution:
      'Map &amp; markers: <a href="https://enshrouded.wiki.gg/wiki/Map" data-external>enshrouded.wiki.gg</a> contributors, CC BY-SA 4.0',
  }).addTo(map);
  L.control.zoom({ position: "bottomright" }).addTo(map);

  // Restore the last view, or show the whole world.
  const saved = localStorage.getItem(VIEW_KEY);
  try {
    const v = saved ? JSON.parse(saved) : null;
    if (v) map.setView([v.lat, v.lng], v.zoom);
    else map.fitBounds(bounds);
  } catch {
    map.fitBounds(bounds);
  }
  // Marker size follows zoom (see .zoom-far / .zoom-mid in style.css).
  const zoomClass = () => {
    const z = map.getZoom();
    el.classList.toggle("zoom-far", z <= -2.5);
    el.classList.toggle("zoom-mid", z > -2.5 && z <= -1.5);
  };
  map.on("zoomend", zoomClass);
  zoomClass();

  map.on("moveend", () => {
    const c = map.getCenter();
    localStorage.setItem(VIEW_KEY, JSON.stringify({ lat: c.lat, lng: c.lng, zoom: map.getZoom() }));
  });
  return map;
}
