<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, onMounted, ref, watch } from "vue";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import { api, formatBytes, formatDuration, thumbUrl, type Item, type VideoInfo } from "../api";
import Icon from "./Icon.vue";

interface SubTrack {
  id: number;
  title: string;
  lang: string;
  external: boolean;
}

const props = defineProps<{
  item: Item;
  originRect: DOMRect | null;
  rootIds: number[] | null;
  sort: string;
  search: string;
}>();
const emit = defineEmits<{ (e: "close"): void }>();

const SPEEDS = [0.5, 0.75, 1, 1.25, 1.5, 2, 3];

const overlayEl = ref<HTMLElement | null>(null);
const stageEl = ref<HTMLElement | null>(null);
const listEl = ref<HTMLElement | null>(null);
const timelineEl = ref<HTMLElement | null>(null);

const current = ref<Item>(props.item);
const playlist = ref<Item[]>([]);
const info = ref<VideoInfo | null>(null);
const infoLoading = ref(false);
const errorMsg = ref("");

const playing = ref(false);
const buffering = ref(true);
const curTime = ref(0);
const duration = ref(props.item.durationMs ? props.item.durationMs / 1000 : 0);
const bufferedRatio = ref(0);
const volume = ref(0.9);
const muted = ref(false);
const rate = ref(1);
const tab = ref<"list" | "info">("list");

const controlsVisible = ref(true);
const speedMenu = ref(false);
const subMenu = ref(false);

const subTracks = ref<SubTrack[]>([]);
const subKey = ref(0);
const subDelay = ref(0);

const dragging = ref(false);
const dragRatio = ref(0);
const fullscreen = ref(false);
const closing = ref(false);

let playerActive = false;
let hideTimer = 0;
let syncTimer = 0;
let infoTimer = 0;
let closingFlag = false;
let ro: ResizeObserver | null = null;
let unlisteners: UnlistenFn[] = [];
let loadSeq = 0;
let loadQueue: Promise<void> = Promise.resolve();

const progress = computed(() => {
  if (dragging.value) return dragRatio.value;
  return duration.value > 0 ? Math.min(1, curTime.value / duration.value) : 0;
});
const currentIndex = computed(() => playlist.value.findIndex((p) => p.id === current.value.id));

const infoRows = computed(() => {
  const i = info.value;
  if (!i) return [];
  return [
    { k: "文件名", v: i.name },
    { k: "容器", v: i.container || "—" },
    { k: "视频编码", v: i.vCodec + (i.pixFmt ? ` · ${i.pixFmt}` : "") },
    { k: "音频编码", v: i.aCodec || "无音轨" },
    { k: "分辨率", v: i.width && i.height ? `${i.width} × ${i.height}` : "—" },
    { k: "帧率", v: i.fps ? `${i.fps.toFixed(2)} fps` : "—" },
    { k: "码率", v: i.bitrate ? `${(i.bitrate / 1_000_000).toFixed(1)} Mbps` : "—" },
    { k: "时长", v: formatDuration(i.durationMs) },
    { k: "大小", v: formatBytes(i.size) },
    { k: "路径", v: i.path },
  ];
});

function fmtTime(sec: number): string {
  if (!isFinite(sec) || sec < 0) sec = 0;
  const total = Math.floor(sec);
  const h = Math.floor(total / 3600);
  const m = Math.floor((total % 3600) / 60);
  const s = total % 60;
  return h > 0 ? `${h}:${String(m).padStart(2, "0")}:${String(s).padStart(2, "0")}` : `${m}:${String(s).padStart(2, "0")}`;
}

function showControls() {
  controlsVisible.value = true;
  window.clearTimeout(hideTimer);
  hideTimer = window.setTimeout(() => {
    if (playing.value && !speedMenu.value && !subMenu.value && !dragging.value) {
      controlsVisible.value = false;
    }
  }, 2600);
}

/* ---------- mpv 原生窗口定位 ---------- */

function stageRect() {
  const el = stageEl.value;
  if (!el) return { x: 0, y: 0, w: 1, h: 1 };
  const r = el.getBoundingClientRect();
  const d = window.devicePixelRatio || 1;
  return {
    x: Math.round(r.left * d),
    y: Math.round(r.top * d),
    w: Math.max(1, Math.round(r.width * d)),
    h: Math.max(1, Math.round(r.height * d)),
  };
}

function syncRect() {
  if (!playerActive) return;
  void api.playerSetRect(stageRect()).catch(() => undefined);
}

function scheduleSync() {
  window.clearTimeout(syncTimer);
  syncTimer = window.setTimeout(syncRect, 30);
}

/* ---------- 播放控制 ---------- */

function cmd(args: unknown[]) {
  if (!playerActive) return;
  void api.playerCmd(args).catch(() => undefined);
}

function togglePlay() {
  if (!playerActive || errorMsg.value) return;
  cmd(["cycle", "pause"]);
}

function seekTo(t: number) {
  if (!playerActive) return;
  t = Math.max(0, Math.min(Math.max(0, duration.value - 0.15), t));
  curTime.value = t;
  bufferedRatio.value = duration.value > 0 ? Math.min(1, t / duration.value) : 0;
  cmd(["seek", t, "absolute", "exact"]);
}

function seekBy(delta: number) {
  seekTo(curTime.value + delta);
}

function ratioFromEvent(e: PointerEvent): number {
  const el = timelineEl.value;
  if (!el) return 0;
  const r = el.getBoundingClientRect();
  return Math.min(1, Math.max(0, (e.clientX - r.left) / r.width));
}

function onTimelineDown(e: PointerEvent) {
  if (!duration.value) return;
  dragging.value = true;
  (e.currentTarget as HTMLElement).setPointerCapture(e.pointerId);
  dragRatio.value = ratioFromEvent(e);
}
function onTimelineMove(e: PointerEvent) {
  if (!dragging.value) return;
  dragRatio.value = ratioFromEvent(e);
}
function onTimelineUp() {
  if (!dragging.value) return;
  dragging.value = false;
  seekTo(dragRatio.value * duration.value);
}

function setRate(r: number) {
  rate.value = r;
  speedMenu.value = false;
  cmd(["set_property", "speed", r]);
}

function toggleMute() {
  muted.value = !muted.value;
}

watch([volume, muted], () => {
  cmd(["set_property", "volume", Math.round(volume.value * 100)]);
  cmd(["set_property", "mute", muted.value]);
});

function selectSub(id: number) {
  subMenu.value = false;
  subKey.value = id;
  if (!id) cmd(["set_property", "sid", "no"]);
  else cmd(["set_property", "sid", id]);
}

function nudgeDelay(d: number) {
  subDelay.value = Math.round((subDelay.value + d) * 10) / 10;
  cmd(["set_property", "sub-delay", subDelay.value]);
}

function subLabel(t: SubTrack, i: number): string {
  if (t.title) return t.title;
  if (t.lang) return t.lang;
  return t.external ? `外挂字幕 ${i + 1}` : `内嵌字幕 ${i + 1}`;
}

/* ---------- 播放器事件 ---------- */

function onMpvEvent(ev: any) {
  if (!ev || typeof ev !== "object") return;
  if (ev.event === "property-change") {
    const name = ev.name as string;
    const data = ev.data;
    switch (name) {
      case "time-pos":
        if (typeof data === "number") {
          if (!dragging.value) curTime.value = data;
          if (buffering.value && playing.value) buffering.value = false;
        }
        break;
      case "duration":
        if (typeof data === "number" && data > 0) duration.value = data;
        break;
      case "pause":
        if (typeof data === "boolean") {
          playing.value = !data;
          if (data) buffering.value = false;
        }
        break;
      case "track-list":
        if (Array.isArray(data)) {
          subTracks.value = data
            .filter((t: any) => t && t.type === "sub" && typeof t.id === "number")
            .map((t: any) => ({ id: t.id, title: t.title || "", lang: t.lang || "", external: !!t.external }));
        }
        break;
      case "volume":
        if (typeof data === "number") volume.value = Math.min(1, Math.max(0, data / 100));
        break;
      case "mute":
        if (typeof data === "boolean") muted.value = data;
        break;
      case "speed":
        if (typeof data === "number") rate.value = data;
        break;
      case "sub-delay":
        if (typeof data === "number") subDelay.value = Math.round(data * 10) / 10;
        break;
      case "sid":
        subKey.value = typeof data === "number" ? data : 0;
        break;
      case "paused-for-cache":
        if (typeof data === "boolean") buffering.value = data;
        break;
      case "demuxer-cache-time":
        if (typeof data === "number" && duration.value > 0) {
          bufferedRatio.value = Math.min(1, Math.max(0, (curTime.value + data) / duration.value));
        }
        break;
    }
  } else if (ev.event === "meta") {
    // 播放器 mpv 在 file-loaded 后直接回传的元数据（正常路径，无需二次探测）
    window.clearTimeout(infoTimer);
    const d = ev.data;
    if (d) {
      info.value = {
        id: current.value.id,
        name: current.value.name,
        path: current.value.path,
        size: current.value.size,
        durationMs: d.durationMs ?? 0,
        width: d.width ?? 0,
        height: d.height ?? 0,
        fps: d.fps ?? null,
        bitrate: d.bitrate ?? null,
        vCodec: d.vCodec ?? "",
        aCodec: d.aCodec ?? null,
        pixFmt: d.pixFmt ?? null,
        container: d.container ?? "",
      };
      if (d.durationMs > 0) duration.value = d.durationMs / 1000;
    } else {
      info.value = null;
    }
    infoLoading.value = false;
  } else if (ev.event === "file-loaded") {
    buffering.value = false;
  } else if (ev.event === "end-file") {
    if (ev.reason === "eof") onEnded();
    else if (ev.reason === "error") void playerFail("视频播放失败");
  }
}

async function playerFail(msg: string) {
  if (errorMsg.value) return;
  errorMsg.value = msg;
  buffering.value = false;
  playing.value = false;
  infoLoading.value = false;
  window.clearTimeout(infoTimer);
  if (playerActive) {
    playerActive = false;
    await api.playerClose().catch(() => undefined);
  }
}

function playNext() {
  const idx = currentIndex.value;
  if (idx >= 0 && idx < playlist.value.length - 1) {
    void loadCurrent(playlist.value[idx + 1], true);
  }
}

function playPrev() {
  const idx = currentIndex.value;
  if (idx > 0) void loadCurrent(playlist.value[idx - 1], true);
}

function onEnded() {
  playing.value = false;
  playNext();
}

function toggleFullscreen() {
  const el = overlayEl.value;
  if (!el) return;
  if (!document.fullscreenElement) void el.requestFullscreen().catch(() => undefined);
  else void document.exitFullscreen().catch(() => undefined);
}

function onFullscreenChange() {
  fullscreen.value = !!document.fullscreenElement;
  scheduleSync();
  window.setTimeout(syncRect, 150);
}

function closeMenus() {
  speedMenu.value = false;
  subMenu.value = false;
}

/* ---------- 键盘 ---------- */

function handleKey(key: string) {
  if (key === "escape") {
    if (document.fullscreenElement) {
      void document.exitFullscreen().catch(() => undefined);
      return;
    }
    void close();
  } else if (key === "space") togglePlay();
  else if (key === "left") seekBy(-5);
  else if (key === "right") seekBy(5);
  else if (key === "up") volume.value = Math.min(1, Math.round((volume.value + 0.05) * 100) / 100);
  else if (key === "down") volume.value = Math.max(0, Math.round((volume.value - 0.05) * 100) / 100);
  else if (key === "m") toggleMute();
  else if (key === "f") toggleFullscreen();
  showControls();
}

function onKey(e: KeyboardEvent) {
  const tag = (e.target as HTMLElement | null)?.tagName;
  if (tag === "INPUT" || tag === "TEXTAREA") return;
  const map: Record<string, string> = {
    " ": "space",
    Escape: "escape",
    ArrowLeft: "left",
    ArrowRight: "right",
    ArrowUp: "up",
    ArrowDown: "down",
    m: "m",
    M: "m",
    f: "f",
    F: "f",
  };
  const k = map[e.key];
  if (!k) return;
  // 全屏时 Esc 由浏览器自己退出全屏，避免连带把播放器关掉
  if (k === "escape" && document.fullscreenElement) return;
  e.preventDefault();
  handleKey(k);
}

/* ---------- 数据加载 ---------- */

async function loadPlaylist() {
  try {
    playlist.value = await api.videoPlaylist({
      scope: "video",
      rootIds: props.rootIds,
      sort: props.sort,
      search: props.search || undefined,
      offset: 0,
      limit: 500,
    });
  } catch {
    playlist.value = [current.value];
  }
}

async function loadCurrentNow(item: Item, autoplay: boolean, seq: number) {
  if (closingFlag || seq !== loadSeq) return;
  const id = item.id;
  current.value = item;
  info.value = null;
  infoLoading.value = true;
  errorMsg.value = "";
  playing.value = false;
  buffering.value = true;
  curTime.value = 0;
  bufferedRatio.value = 0;
  duration.value = item.durationMs ? item.durationMs / 1000 : 0;
  subKey.value = 0;
  subDelay.value = 0;
  subTracks.value = [];
  speedMenu.value = false;
  subMenu.value = false;
  if (playerActive) {
    playerActive = false;
    await api.playerClose().catch(() => undefined);
  }
  if (closingFlag || seq !== loadSeq) return;
  // 视频信息由播放器 mpv 的 meta 事件回传；若 1.5s 内没收到（如事件丢失），
  // 再用独立的 mpv 探测兜底
  window.clearTimeout(infoTimer);
  infoTimer = window.setTimeout(() => {
    if (infoLoading.value && current.value.id === id) void loadInfo(id);
  }, 1500);
  await nextTick();
  if (closingFlag || seq !== loadSeq) return;
  try {
    await api.playerOpen(id, stageRect());
    if (closingFlag || seq !== loadSeq || current.value.id !== id) {
      await api.playerClose().catch(() => undefined);
      return;
    }
    playerActive = true;
    cmd(["set_property", "volume", Math.round(volume.value * 100)]);
    cmd(["set_property", "mute", muted.value]);
    cmd(["set_property", "speed", rate.value]);
    if (!autoplay) cmd(["set_property", "pause", true]);
  } catch (e) {
    if (current.value.id !== id) return;
    errorMsg.value = "视频播放失败：" + String(e);
    buffering.value = false;
    playing.value = false;
  }
}

// `player_open` 启动原生子窗口和 mpv 进程，必须串行执行。
// 否则连续切集时旧请求可能晚于新请求返回并误关掉新会话。
function loadCurrent(item: Item, autoplay: boolean): Promise<void> {
  const seq = ++loadSeq;
  const job = loadQueue.then(() => loadCurrentNow(item, autoplay, seq));
  loadQueue = job.catch(() => undefined);
  return job;
}

async function loadInfo(id: number) {
  try {
    const inf = await api.videoInfo(id);
    if (current.value.id !== id || info.value) return;
    info.value = inf;
    if (inf.durationMs > 0) duration.value = inf.durationMs / 1000;
  } catch {
    if (current.value.id === id && !info.value) info.value = null;
  } finally {
    if (current.value.id === id) infoLoading.value = false;
  }
}

async function close() {
  if (closingFlag) return;
  closingFlag = true;
  loadSeq++;
  closing.value = true;
  window.clearTimeout(hideTimer);
  window.clearTimeout(syncTimer);
  window.clearTimeout(infoTimer);
  window.removeEventListener("keydown", onKey);
  window.removeEventListener("resize", scheduleSync);
  window.removeEventListener("fullscreenchange", onFullscreenChange);
  ro?.disconnect();
  ro = null;
  for (const u of unlisteners) u();
  unlisteners = [];
  playerActive = false;
  await loadQueue.catch(() => undefined);
  await api.playerClose().catch(() => undefined);
  const el = overlayEl.value;
  if (el) {
    const anim = el.animate([{ opacity: 1, transform: "scale(1)" }, { opacity: 0, transform: "scale(.975)" }], {
      duration: 240,
      easing: "cubic-bezier(.4,0,1,1)",
      fill: "forwards",
    });
    await anim.finished.catch(() => undefined);
  }
  if (document.fullscreenElement) void document.exitFullscreen().catch(() => undefined);
  emit("close");
}

watch(current, async () => {
  await nextTick();
  listEl.value?.querySelector(".active")?.scrollIntoView({ block: "nearest", behavior: "smooth" });
});

watch(playing, (v) => {
  if (v) showControls();
  else {
    controlsVisible.value = true;
    window.clearTimeout(hideTimer);
  }
});

onMounted(async () => {
  window.addEventListener("keydown", onKey);
  window.addEventListener("resize", scheduleSync);
  window.addEventListener("fullscreenchange", onFullscreenChange);
  unlisteners.push(await listen<any>("mpv-event", (e) => onMpvEvent(e.payload)));
  unlisteners.push(await listen<string>("mpv-key", (e) => handleKey(e.payload)));
  unlisteners.push(await listen("mpv-mouse", () => showControls()));
  unlisteners.push(await listen("mpv-click", () => togglePlay()));
  unlisteners.push(await listen("mpv-dblclick", () => toggleFullscreen()));
  showControls();
  void loadPlaylist();
  await nextTick();
  if (stageEl.value) {
    ro = new ResizeObserver(() => scheduleSync());
    ro.observe(stageEl.value);
  }
  await loadCurrent(props.item, true);
});

onBeforeUnmount(() => {
  window.removeEventListener("keydown", onKey);
  window.removeEventListener("resize", scheduleSync);
  window.removeEventListener("fullscreenchange", onFullscreenChange);
  window.clearTimeout(hideTimer);
  window.clearTimeout(syncTimer);
  window.clearTimeout(infoTimer);
  ro?.disconnect();
  for (const u of unlisteners) u();
  unlisteners = [];
  if (playerActive) {
    playerActive = false;
    void api.playerClose().catch(() => undefined);
  }
});
</script>

<template>
  <div ref="overlayEl" class="player" @mousemove="showControls">
    <div class="p-backdrop" :style="{ backgroundImage: `url(${thumbUrl(current, 480)})` }" />
    <div class="p-veil" />

    <header class="p-top" :class="{ hidden: !controlsVisible && playing }">
      <button class="icon-btn" @click="close">
        <Icon name="arrow-left" :size="19" />
      </button>
      <div class="p-title">
        <span class="name">{{ current.name }}</span>
        <span class="sub">
          {{ current.rootName }}
        </span>
      </div>
      <div class="p-badges">
        <span class="tag mpv">MPV 原生解码</span>
        <span v-if="info?.vCodec" class="tag mono">{{ info.vCodec.toUpperCase() }}</span>
      </div>
    </header>

    <div class="p-main">
      <div ref="stageEl" class="p-stage" @click="togglePlay" @dblclick="toggleFullscreen">
        <div v-if="errorMsg" class="p-error">
          <Icon name="info" :size="26" />
          <span>{{ errorMsg }}</span>
        </div>
      </div>

      <aside class="p-side">
        <div class="side-tabs">
          <button :class="{ active: tab === 'list' }" @click="tab = 'list'">列表 <span class="cnt">{{ playlist.length }}</span></button>
          <button :class="{ active: tab === 'info' }" @click="tab = 'info'">信息</button>
        </div>

        <div v-if="tab === 'list'" ref="listEl" class="playlist">
          <button
            v-for="(p, i) in playlist"
            :key="p.id"
            class="pl-item"
            :class="{ active: p.id === current.id }"
            @click="loadCurrent(p, true)"
          >
            <span class="pl-idx num">{{ i + 1 }}</span>
            <span class="pl-name">{{ p.name }}</span>
            <span class="pl-dur num">{{ formatDuration(p.durationMs) }}</span>
          </button>
          <div v-if="!playlist.length" class="side-empty">列表为空</div>
        </div>

        <div v-else class="info-list">
          <div v-if="infoLoading" class="side-empty"><span class="spinner" /></div>
          <div v-else-if="!info" class="side-empty">读取视频信息失败</div>
          <template v-else>
            <div v-for="row in infoRows" :key="row.k" class="info-row">
              <span class="k">{{ row.k }}</span>
              <span class="v">{{ row.v }}</span>
            </div>
          </template>
        </div>
      </aside>
    </div>

    <footer class="p-controls" :class="{ hidden: !controlsVisible && playing }" @click.stop>
      <div
        ref="timelineEl"
        class="timeline"
        @pointerdown="onTimelineDown"
        @pointermove="onTimelineMove"
        @pointerup="onTimelineUp"
        @pointercancel="onTimelineUp"
      >
        <div class="tl-track">
          <div class="tl-buffer" :style="{ width: bufferedRatio * 100 + '%' }" />
          <div class="tl-progress" :style="{ width: progress * 100 + '%' }" />
          <div class="tl-thumb" :class="{ show: dragging }" :style="{ left: progress * 100 + '%' }" />
        </div>
        <div v-if="dragging" class="tl-tip num" :style="{ left: progress * 100 + '%' }">
          {{ fmtTime(progress * duration) }}
        </div>
      </div>

      <div class="ctrl-row">
        <button class="cbtn" @click="togglePlay">
          <Icon :name="playing ? 'pause' : 'play'" :size="20" />
        </button>
        <button class="cbtn" :disabled="currentIndex <= 0" @click="playPrev">
          <Icon name="chevron-left" :size="19" />
        </button>
        <button class="cbtn" :disabled="currentIndex < 0 || currentIndex >= playlist.length - 1" @click="playNext">
          <Icon name="chevron-right" :size="19" />
        </button>
        <div class="time num">
          <span v-if="buffering" class="spinner buf-spin" />
          <span class="cur">{{ fmtTime(curTime) }}</span>
          <span class="sep">/</span>
          <span>{{ fmtTime(duration) }}</span>
        </div>
        <div class="spacer" />
        <div class="vol">
          <button class="cbtn" @click="toggleMute">
            <Icon :name="muted || volume === 0 ? 'volume-x' : 'volume'" :size="18" />
          </button>
          <input
            v-model.number="volume"
            type="range"
            min="0"
            max="1"
            step="0.01"
            :style="{ '--fill': (muted ? 0 : volume) * 100 + '%' }"
          />
        </div>
        <div class="menu-wrap">
          <button class="cbtn wide" :class="{ on: speedMenu }" @click="speedMenu = !speedMenu; subMenu = false">
            <Icon name="speed" :size="17" />
            <span class="num">{{ rate }}×</span>
          </button>
          <Transition name="pop">
            <div v-if="speedMenu" class="popover">
              <div class="pop-title">播放倍速</div>
              <button
                v-for="s in SPEEDS"
                :key="s"
                class="pop-item"
                :class="{ active: rate === s }"
                @click="setRate(s)"
              >
                <span class="num">{{ s }}×</span>
                <Icon v-if="rate === s" name="check" :size="14" />
              </button>
            </div>
          </Transition>
        </div>
        <div class="menu-wrap">
          <button
            class="cbtn wide"
            :class="{ on: subMenu || !!subKey }"
            @click="subMenu = !subMenu; speedMenu = false"
          >
            <Icon name="subtitles" :size="18" />
          </button>
          <Transition name="pop">
            <div v-if="subMenu" class="popover sub-pop">
              <div class="pop-title">字幕</div>
              <button class="pop-item" :class="{ active: !subKey }" @click="selectSub(0)">
                <span>关闭</span>
                <Icon v-if="!subKey" name="check" :size="14" />
              </button>
              <button
                v-for="(t, i) in subTracks"
                :key="t.id"
                class="pop-item"
                :class="{ active: subKey === t.id }"
                @click="selectSub(t.id)"
              >
                <span>{{ subLabel(t, i) }}</span>
                <Icon v-if="subKey === t.id" name="check" :size="14" />
              </button>
              <div v-if="!subTracks.length" class="pop-empty">未找到字幕</div>
              <template v-if="subKey">
                <div class="pop-title delay-title">字幕延迟</div>
                <div class="delay-row">
                  <button class="btn btn-sm" @click="nudgeDelay(-0.5)">−0.5s</button>
                  <span class="num delay-val">{{ subDelay > 0 ? "+" : "" }}{{ subDelay.toFixed(1) }}s</span>
                  <button class="btn btn-sm" @click="nudgeDelay(0.5)">+0.5s</button>
                </div>
              </template>
            </div>
          </Transition>
        </div>
        <button class="cbtn" @click="toggleFullscreen">
          <Icon name="fullscreen" :size="18" />
        </button>
      </div>
    </footer>

    <div v-if="speedMenu || subMenu" class="menu-mask" @click="closeMenus" />
  </div>
</template>

<style scoped>
.player {
  position: fixed;
  inset: 0;
  z-index: 110;
  background: var(--viewer-solid-bg);
  overflow: hidden;
  animation: playerIn 300ms var(--ease) both;
}
@keyframes playerIn {
  from {
    opacity: 0;
    transform: scale(0.985);
  }
  to {
    opacity: 1;
    transform: none;
  }
}
.p-backdrop {
  position: absolute;
  inset: -80px;
  background-size: cover;
  background-position: center;
  filter: var(--player-backdrop-filter);
  transform: scale(1.15);
}
.p-veil {
  position: absolute;
  inset: 0;
  background: var(--player-veil);
}
.p-top {
  position: absolute;
  top: 0;
  left: 0;
  right: 0;
  height: 64px;
  padding: 0 18px;
  display: flex;
  align-items: center;
  gap: 12px;
  z-index: 6;
  background: var(--viewer-top-grad);
  transition:
    opacity 260ms var(--ease),
    transform 260ms var(--ease);
}
.p-top.hidden {
  opacity: 0;
  transform: translateY(-8px);
  pointer-events: none;
}
.p-top .icon-btn {
  width: 38px;
  height: 38px;
  border-radius: 12px;
  color: var(--text-1);
  background: var(--float-btn-bg);
  border: 1px solid var(--line);
  backdrop-filter: blur(16px);
}
.p-title {
  display: flex;
  flex-direction: column;
  min-width: 0;
  line-height: 1.35;
}
.p-title .name {
  font-size: 14px;
  font-weight: 600;
  white-space: nowrap;
  overflow: hidden;
  text-overflow: ellipsis;
  max-width: 48vw;
}
.p-title .sub {
  font-size: 11.5px;
  color: var(--text-2);
  white-space: nowrap;
  overflow: hidden;
  text-overflow: ellipsis;
  max-width: 48vw;
}
.p-badges {
  margin-left: auto;
  display: flex;
  gap: 6px;
}
.tag {
  height: 24px;
  padding: 0 10px;
  display: inline-flex;
  align-items: center;
  border-radius: 999px;
  font-size: 11px;
  font-weight: 600;
  letter-spacing: 0.03em;
  border: 1px solid var(--line-strong);
  background: var(--surface-tile);
  backdrop-filter: blur(12px);
  color: var(--text-1);
}
.tag.mpv {
  border-color: rgba(110, 231, 249, 0.4);
  color: var(--accent-1);
  background: rgba(110, 231, 249, 0.1);
}
.tag.mono {
  font-family: var(--mono);
  font-size: 10.5px;
  letter-spacing: 0.06em;
  color: var(--text-2);
}
.p-main {
  position: absolute;
  inset: 0;
  display: flex;
  align-items: stretch;
  padding: 64px 12px 84px 12px;
  gap: 12px;
}
.p-stage {
  position: relative;
  flex: 1;
  min-width: 0;
  border-radius: 16px;
  overflow: hidden;
  background: #000;
  box-shadow: var(--stage-shadow);
  cursor: pointer;
}
.p-error {
  position: absolute;
  inset: 0;
  display: flex;
  flex-direction: column;
  align-items: center;
  justify-content: center;
  gap: 10px;
  color: var(--text-2);
  font-size: 13px;
  background: rgba(6, 7, 11, 0.7);
}
.p-side {
  flex: none;
  width: 316px;
  border-radius: 16px;
  background: var(--panel-bg);
  backdrop-filter: blur(26px) saturate(150%);
  border: 1px solid var(--line);
  display: flex;
  flex-direction: column;
  overflow: hidden;
  z-index: 4;
}
.side-tabs {
  flex: none;
  display: flex;
  gap: 4px;
  padding: 10px 10px 8px;
  border-bottom: 1px solid var(--line);
}
.side-tabs button {
  flex: 1;
  height: 30px;
  border-radius: 9px;
  font-size: 12.5px;
  font-weight: 500;
  color: var(--text-2);
  display: inline-flex;
  align-items: center;
  justify-content: center;
  gap: 6px;
  transition: all var(--dur-2) var(--ease);
}
.side-tabs button:hover {
  color: var(--text-1);
  background: var(--surface-tile);
}
.side-tabs button.active {
  color: var(--text-1);
  background: var(--surface-strong);
  box-shadow: var(--seg-shadow);
}
.side-tabs .cnt {
  font-size: 10.5px;
  color: var(--text-3);
  font-variant-numeric: tabular-nums;
}
.playlist,
.info-list {
  flex: 1;
  min-height: 0;
  overflow-y: auto;
  padding: 8px;
}
.pl-item {
  width: 100%;
  display: flex;
  align-items: center;
  gap: 9px;
  padding: 8px 9px;
  border-radius: 10px;
  text-align: left;
  color: var(--text-2);
  transition: background var(--dur-2) var(--ease), color var(--dur-2) var(--ease);
}
.pl-item:hover {
  background: var(--surface-tile-hover);
  color: var(--text-1);
}
.pl-item.active {
  background: rgba(139, 92, 246, 0.16);
  color: var(--text-1);
  box-shadow: inset 0 0 0 1px rgba(139, 140, 248, 0.35);
}
.pl-idx {
  width: 22px;
  flex: none;
  font-size: 10.5px;
  color: var(--text-3);
  text-align: right;
}
.pl-item.active .pl-idx {
  color: var(--accent-1);
}
.pl-name {
  flex: 1;
  min-width: 0;
  font-size: 12.5px;
  white-space: nowrap;
  overflow: hidden;
  text-overflow: ellipsis;
}
.pl-dur {
  flex: none;
  font-size: 10.5px;
  color: var(--text-3);
}
.info-list {
  padding: 12px 14px;
  user-select: text;
}
.info-row {
  display: flex;
  justify-content: space-between;
  gap: 12px;
  padding: 8px 0;
  border-bottom: 1px dashed var(--line);
  font-size: 12px;
  line-height: 1.5;
}
.info-row:last-child {
  border-bottom: none;
}
.info-row .k {
  flex: none;
  color: var(--text-3);
  min-width: 58px;
}
.info-row .v {
  text-align: right;
  color: var(--text-1);
  word-break: break-all;
}
.side-empty {
  display: flex;
  justify-content: center;
  padding: 36px 0;
  color: var(--text-3);
  font-size: 12.5px;
}
.p-controls {
  position: absolute;
  left: 0;
  right: 0;
  bottom: 0;
  z-index: 7;
  padding: 34px 22px 14px;
  background: var(--player-controls-grad);
  transition:
    opacity 260ms var(--ease),
    transform 260ms var(--ease);
}
.p-controls.hidden {
  opacity: 0;
  transform: translateY(8px);
  pointer-events: none;
}
.timeline {
  position: relative;
  height: 20px;
  display: flex;
  align-items: center;
  cursor: pointer;
  touch-action: none;
}
.tl-track {
  position: relative;
  width: 100%;
  height: 4px;
  border-radius: 999px;
  background: var(--track);
  overflow: visible;
  transition: height 150ms var(--ease);
}
.timeline:hover .tl-track {
  height: 6px;
}
.tl-buffer {
  position: absolute;
  left: 0;
  top: 0;
  bottom: 0;
  border-radius: 999px;
  background: var(--tl-buffer);
  transition: width 200ms linear;
}
.tl-progress {
  position: absolute;
  left: 0;
  top: 0;
  bottom: 0;
  border-radius: 999px;
  background: var(--grad);
  box-shadow: 0 0 12px rgba(139, 92, 246, 0.55);
}
.tl-thumb {
  position: absolute;
  top: 50%;
  width: 13px;
  height: 13px;
  margin: -6.5px 0 0 -6.5px;
  border-radius: 50%;
  background: #fff;
  box-shadow: 0 2px 10px rgba(0, 0, 0, 0.6), 0 0 0 3px rgba(139, 92, 246, 0.35);
  opacity: 0;
  transition: opacity 150ms var(--ease), transform 150ms var(--ease);
}
.timeline:hover .tl-thumb,
.tl-thumb.show {
  opacity: 1;
}
.tl-thumb.show {
  transform: scale(1.25);
}
.tl-tip {
  position: absolute;
  bottom: 24px;
  transform: translateX(-50%);
  padding: 2px 8px;
  border-radius: 6px;
  background: var(--menu-bg);
  border: 1px solid var(--line-strong);
  font-size: 11px;
  pointer-events: none;
  white-space: nowrap;
}
.ctrl-row {
  display: flex;
  align-items: center;
  gap: 6px;
  margin-top: 8px;
}
.cbtn {
  height: 36px;
  min-width: 36px;
  padding: 0 8px;
  border-radius: 10px;
  display: inline-flex;
  align-items: center;
  justify-content: center;
  gap: 5px;
  color: var(--text-1);
  transition: background var(--dur-2) var(--ease), color var(--dur-2) var(--ease), transform var(--dur-1) var(--ease);
}
.cbtn:hover {
  background: var(--surface-hover);
}
.cbtn:active {
  transform: scale(0.93);
}
.cbtn:disabled {
  opacity: 0.3;
  pointer-events: none;
}
.cbtn.wide {
  padding: 0 11px;
  font-size: 12px;
  font-weight: 600;
}
.cbtn.on {
  color: var(--accent-1);
  background: var(--tag-read-bg);
}
.time {
  display: flex;
  align-items: baseline;
  gap: 5px;
  margin-left: 8px;
  font-size: 12px;
  color: var(--text-2);
}
.time .cur {
  color: var(--text-1);
  font-weight: 600;
}
.time .sep {
  opacity: 0.4;
}
.buf-spin {
  width: 11px;
  height: 11px;
  align-self: center;
  margin-right: 2px;
}
.spacer {
  flex: 1;
}
.vol {
  display: flex;
  align-items: center;
  gap: 4px;
  margin-right: 4px;
}
.vol input {
  width: 78px;
}
.menu-wrap {
  position: relative;
}
.popover {
  position: absolute;
  bottom: 46px;
  right: 0;
  min-width: 150px;
  padding: 7px;
  border-radius: 14px;
  background: var(--menu-bg);
  backdrop-filter: blur(26px);
  border: 1px solid var(--line-strong);
  box-shadow: var(--shadow-2);
  z-index: 20;
}
.sub-pop {
  min-width: 210px;
  max-height: 360px;
  overflow-y: auto;
}
.pop-title {
  padding: 5px 9px 6px;
  font-size: 10.5px;
  letter-spacing: 0.1em;
  color: var(--text-3);
  text-transform: uppercase;
}
.pop-item {
  width: 100%;
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 12px;
  height: 32px;
  padding: 0 10px;
  border-radius: 8px;
  font-size: 12.5px;
  color: var(--text-2);
  transition: background var(--dur-1) var(--ease), color var(--dur-1) var(--ease);
}
.pop-item:hover {
  background: var(--surface-hover);
  color: var(--text-1);
}
.pop-item.active {
  color: var(--accent-1);
  background: var(--tag-read-bg);
}
.pop-empty {
  padding: 6px 9px 8px;
  font-size: 11.5px;
  color: var(--text-3);
  max-width: 220px;
  line-height: 1.6;
}
.delay-title {
  margin-top: 4px;
  border-top: 1px solid var(--line);
  padding-top: 9px;
}
.delay-row {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 8px;
  padding: 2px 4px 4px;
}
.delay-row .btn {
  padding: 0 9px;
}
.delay-val {
  font-size: 12px;
  color: var(--text-1);
  min-width: 44px;
  text-align: center;
}
.pop-enter-active,
.pop-leave-active {
  transition: opacity 160ms var(--ease), transform 160ms var(--ease);
  transform-origin: bottom right;
}
.pop-enter-from,
.pop-leave-to {
  opacity: 0;
  transform: translateY(6px) scale(0.96);
}
.menu-mask {
  position: fixed;
  inset: 0;
  z-index: 5;
}
</style>
