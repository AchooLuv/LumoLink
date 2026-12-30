import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";

export type Scope = "image" | "video";

export interface Root {
  id: number;
  scope: Scope;
  path: string;
  name: string;
  color: string;
  maxDepth: number;
  createdAt: number;
  count: number;
}

export interface Item {
  id: number;
  rootId: number;
  rootName: string;
  rootColor: string;
  scope: Scope;
  relPath: string;
  name: string;
  path: string;
  kind: Scope;
  size: number;
  mtimeMs: number;
  width: number | null;
  height: number | null;
  takenAt: number | null;
  durationMs: number | null;
  vCodec: string | null;
  aCodec: string | null;
  probeState: number;
}

export interface QueryParams {
  scope: Scope;
  rootIds?: number[] | null;
  sort?: string;
  search?: string;
  offset?: number;
  limit?: number;
}

export interface QueryResult {
  total: number;
  items: Item[];
}

export interface AppInfo {
  httpPort: number;
  httpToken: string;
  mpv: boolean;
  mpvVersion: string | null;
  dataDir: string;
  cacheDir: string;
  defaultDepth: number;
  version: string;
}

export interface DetailRow {
  label: string;
  value: string;
}

export interface ImageDetail {
  item: Item;
  fileRows: DetailRow[];
  cameraRows: DetailRow[];
  extraRows: DetailRow[];
}

export interface Recipe {
  id: string;
  name: string;
  displayName: string;
  camera: string;
  author: string;
  date: string;
  coverUrl: string;
  params: Record<string, string>;
  paramsLoaded: boolean;
}

export interface VideoInfo {
  id: number;
  name: string;
  path: string;
  size: number;
  durationMs: number;
  width: number;
  height: number;
  fps: number | null;
  bitrate: number | null;
  vCodec: string;
  aCodec: string | null;
  pixFmt: string | null;
  container: string;
}

export interface UpdateInfo {
  current: string;
  latest: string;
  hasUpdate: boolean;
  notes: string;
  asset: { size: number } | null;
}

export type UpdateStatus =
  | { phase: "idle" | "cancelling" | "ready" | "installing" }
  | { phase: "downloading"; received: number; total: number }
  | { phase: "failed"; message: string };

export type CloseAction = "ask" | "tray" | "quit";

export interface DavStatus {
  running: boolean;
  port: number | null;
  urls: string[];
}

export interface Account {
  id: number;
  username: string;
  canWrite: boolean;
  enabled: boolean;
  createdAt: number;
}

let BASE = "";

export async function initApi(): Promise<AppInfo> {
  const info = await invoke<AppInfo>("app_info");
  BASE = `http://127.0.0.1:${info.httpPort}/m/${info.httpToken}`;
  return info;
}

export const thumbUrl = (it: Item, s = 480) => `${BASE}/thumb/${it.id}?s=${s}&v=${it.mtimeMs}`;
export const proxyUrl = (it: Item, s = 2560) => `${BASE}/proxy/${it.id}?s=${s}&v=${it.mtimeMs}`;
export const previewUrl = (it: Item) => `${BASE}/preview/${it.id}?v=${it.mtimeMs}`;
export const renderUrl = (it: Item, recipeId: string, strength: number, s = 1600, nonce = 0) =>
  `${BASE}/render/${it.id}?recipe=${encodeURIComponent(recipeId)}&strength=${strength}&s=${s}&v=${it.mtimeMs}&n=${nonce}`;
export const recipeCoverUrl = (r: Recipe) => `${BASE}/recipe-cover/${encodeURIComponent(r.id)}`;

export interface AppEvent {
  type: string;
  rootId?: number;
  scope?: Scope;
  done?: number;
}

export function onAppEvent(cb: (ev: AppEvent) => void) {
  return listen<AppEvent>("app-event", (e) => cb(e.payload));
}

export const api = {
  listRoots: (scope: Scope) => invoke<Root[]>("list_roots", { scope }),
  addRoot: (scope: Scope, path: string, maxDepth?: number) =>
    invoke<Root>("add_root", { scope, path, maxDepth: maxDepth ?? null }),
  removeRoot: (id: number) => invoke<void>("remove_root", { id }),
  updateRootDepth: (id: number, depth: number) => invoke<void>("update_root_depth", { id, depth }),
  rescanRoot: (id: number) => invoke<void>("rescan_root", { id }),
  queryItems: (params: QueryParams) => invoke<QueryResult>("query_items", { params }),
  imageDetail: (id: number) => invoke<ImageDetail>("get_image_detail", { id }),
  listRecipes: (refresh: boolean) => invoke<Recipe[]>("list_recipes", { refresh }),
  recipeParams: (id: string) => invoke<Record<string, string>>("get_recipe_params", { id }),
  exportRecipeImage: (id: number, recipeId: string, strength: number, dest: string) =>
    invoke<void>("export_recipe_image", { id, recipeId, strength, dest }),
  videoPlaylist: (params: QueryParams) => invoke<Item[]>("get_video_playlist", { params }),
  playerOpen: (id: number, rect: { x: number; y: number; w: number; h: number }, playback: { volume: number; muted: boolean; speed: number }) =>
    invoke<void>("player_open", { id, ...rect, playback }),
  playerSetRect: (rect: { x: number; y: number; w: number; h: number }) => invoke<void>("player_set_rect", rect),
  playerCmd: (cmd: unknown[]) => invoke<void>("player_cmd", { cmd }),
  playerClose: () => invoke<void>("player_close"),
  davStatus: () => invoke<DavStatus>("dav_status"),
  davStart: (port?: number) => invoke<DavStatus>("dav_start", { port: port ?? null }),
  davStop: () => invoke<DavStatus>("dav_stop"),
  listAccounts: () => invoke<Account[]>("list_accounts"),
  saveAccount: (payload: { id?: number | null; username: string; password?: string | null; canWrite: boolean; enabled: boolean }) =>
    invoke<Account[]>("save_account", payload),
  deleteAccount: (id: number) => invoke<Account[]>("delete_account", { id }),
  cacheStats: () => invoke<{ bytes: number; files: number }>("cache_stats"),
  clearCache: () => invoke<number>("clear_cache"),
  setDefaultDepth: (depth: number) => invoke<number>("set_default_depth", { depth }),
  checkUpdate: () => invoke<UpdateInfo>("check_update"),
  updateStatus: () => invoke<UpdateStatus>("update_status"),
  startUpdate: () => invoke<void>("start_update"),
  cancelUpdate: () => invoke<void>("cancel_update"),
  installUpdate: () => invoke<void>("install_update"),
  openInExplorer: (path: string) => invoke<void>("open_in_explorer", { path }),
  openProjectHome: () => invoke<void>("open_project_home"),
  getCloseAction: () => invoke<CloseAction>("get_close_action"),
  setCloseAction: (action: CloseAction) => invoke<CloseAction>("set_close_action", { action }),
  getAutostart: () => invoke<boolean>("get_autostart"),
  setAutostart: (enabled: boolean) => invoke<boolean>("set_autostart", { enabled }),
  closeWindow: (action: CloseAction, remember: boolean) =>
    invoke<void>("close_window", { action, remember }),
};

export function formatBytes(bytes: number): string {
  if (bytes >= 1024 ** 3) return `${(bytes / 1024 ** 3).toFixed(2)} GB`;
  if (bytes >= 1024 ** 2) return `${(bytes / 1024 ** 2).toFixed(1)} MB`;
  if (bytes >= 1024) return `${(bytes / 1024).toFixed(0)} KB`;
  return `${bytes} B`;
}

export function formatDuration(ms: number | null | undefined): string {
  if (!ms || ms <= 0) return "0:00";
  const total = Math.floor(ms / 1000);
  const h = Math.floor(total / 3600);
  const m = Math.floor((total % 3600) / 60);
  const s = total % 60;
  if (h > 0) return `${h}:${String(m).padStart(2, "0")}:${String(s).padStart(2, "0")}`;
  return `${m}:${String(s).padStart(2, "0")}`;
}
