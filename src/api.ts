// Typed wrappers around the Rust commands in src-tauri/src/commands.rs.
import { invoke } from "@tauri-apps/api/core";

export type Kind = "lore" | "collectible" | "quest" | "poi" | "user";

export interface Category {
  id: number;
  key: string;
  name: string;
  kind: Kind;
  color: string;
  icon: string | null;
  collectible: boolean;
  defaultVisible: boolean;
  source: "wiki" | "user";
}

export interface Pin {
  id: number;
  /** World coordinates: x east, y north, 0..10240. */
  x: number;
  y: number;
  categoryId: number | null;
  title: string;
  body: string;
  wikiId: string | null;
  wikiUrl: string | null;
  imageUrl: string | null;
  found: boolean;
  userNote: string;
  createdAt: string;
  updatedAt: string;
}

export interface NewPin {
  x: number;
  y: number;
  categoryId: number | null;
  title: string;
  body: string;
}

export type PinPatch = Partial<Pick<Pin, "x" | "y" | "categoryId" | "title" | "body">>;

export interface Progress {
  categoryId: number;
  total: number;
  found: number;
}

export interface ImportReport {
  categories: number;
  upserted: number;
  removed: number;
}

export interface ProgressImportReport {
  foundMarked: number;
  notesSet: number;
  userPinsAdded: number;
  unknownWikiIds: string[];
}

export const api = {
  listCategories: () => invoke<Category[]>("list_categories"),
  listPins: () => invoke<Pin[]>("list_pins"),
  progress: () => invoke<Progress[]>("progress"),
  createPin: (pin: NewPin) => invoke<Pin>("create_pin", { pin }),
  updatePin: (id: number, patch: PinPatch) => invoke<Pin>("update_pin", { id, patch }),
  deletePin: (id: number) => invoke<void>("delete_pin", { id }),
  setFound: (id: number, found: boolean) => invoke<Pin>("set_found", { id, found }),
  setUserNote: (id: number, note: string) => invoke<Pin>("set_user_note", { id, note }),
  exportProgress: (path: string) => invoke<void>("export_progress", { path }),
  importProgress: (path: string) => invoke<ProgressImportReport>("import_progress", { path }),
  reseed: () => invoke<ImportReport>("reseed"),
};
