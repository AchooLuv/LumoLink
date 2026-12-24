<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, onMounted, ref, watch } from "vue";
import {
  api,
  formatBytes,
  formatDuration,
  mediaUrl,
  streamUrl,
  subtitleUrl,
  thumbUrl,
  type Item,
  type VideoInfo,
} from "../api";
import { toast } from "../toast";
import Icon from "./Icon.vue";

interface Cue {
  start: number;
  end: number;
  text: string;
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
const videoEl = ref<HTMLVideoElement | null>(null);
const listEl = ref<HTMLElement | null>(null);
const timelineEl = ref<HTMLElement | null>(null);

const current = ref<Item>(props.item);
const playlist = ref<Item[]>([]);
const info = ref<VideoInfo | null>(null);
const infoLoading = ref(false);
const errorMsg = ref("");

const src = ref("");
const offset = ref(0);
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

const subKey = ref("");
const subCues = ref<Cue[]>([]);
const subDelay = ref(0);
const subLoading = ref(false);

const dragging = ref(false);
const dragRatio = ref(0);
const fullscreen = ref(false);
const closing = ref(false);

let pendingAutoplay = false;
let hideTimer = 0;
let closingFlag = false;

const mode = computed<"direct" | "transcode">(() => (info.value?.directPlay ? "direct" : "transcode"));
const progress = computed(() => {
  if (dragging.value) return dragRatio.value;
  return duration.value > 0 ? Math.min(1, curTime.value / duration.value) : 0;
});
const currentCue = computed(() => {
  const t = curTime.value - subDelay.value;
  return subCues.value.find((c) => t >= c.start && t <= c.end)?.text ?? "";
});
const currentIndex = computed(() => playlist.value.findIndex((p) => p.id === current.value.id));

const infoRows = computed(() => {
  const i = info.value;
  if (!i) return [];
  const rows: { k: string; v: string }[] = [
    { k: "文件名", v: i.name },
    { k: "容器", v: i.container || "—" },
    { k: "视频编码", v: i.vCodec + (i.pixFmt ? ` · ${i.pixFmt}` : "") },
    { k: "音频编码", v: i.aCodec || "无音轨" },
    { k: "分辨率", v: i.width && i.height ? `${i.width} × ${i.height}` : "—" },
    { k: "帧率", v: i.fps ? `${i.fps.toFixed(2)} fps` : "—" },
    { k: "码率", v: i.bitrate ? `${(i.bitrate / 1_000_000).toFixed(1)} Mbps` : "—" },
    { k: "时长", v: formatDuration(i.durationMs) },
    { k: "大小", v: formatBytes(i.size) },
    { k: "播放方式", v: i.directPlay ? "直通播放" : "实时转码（H.264 / AAC）" },
    { k: "路径", v: i.path },
  ];
  return rows;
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

async function tryPlay() {
  const v = videoEl.value;
  if (!v) return;
  try {
    await v.play();
    playing.value = true;
  } catch {
    playing.value = false;
  }
}

function togglePlay() {
  const v = videoEl.value;
  if (!v || errorMsg.value) return;
  if (v.paused) void tryPlay();
  else v.pause();
}

function setSrc(url: string, autoplay: boolean) {
  pendingAutoplay = autoplay;
  buffering.value = true;
  errorMsg.value = "";
  src.value = url;
}

function onVideoError() {
  if (!src.value) return;
  errorMsg.value = "视频播放失败";
  buffering.value = false;
  infoLoading.value = false;
}

watch(src, async () => {
  await nextTick();
  videoEl.value?.load();
});

function onLoadedMetadata() {
  const v = videoEl.value;
  if (!v) return;
  infoLoading.value = false;
  v.playbackRate = rate.value;
  v.volume = volume.value;
  v.muted = muted.value;
  if (pendingAutoplay) {
    pendingAutoplay = false;
    void tryPlay();
  }
}

function updateBuffered() {
  const v = videoEl.value;
  if (!v) return;
  const b = v.buffered;
  if (!b.length || duration.value <= 0) {
    bufferedRatio.value = 0;
    return;
  }
  const end = b.end(b.length - 1);
  const abs = mode.value === "direct" ? end : offset.value + end;
  bufferedRatio.value = Math.min(1, abs / duration.value);
}

function onTimeUpdate() {
  const v = videoEl.value;
  if (!v) return;
  curTime.value = mode.value === "direct" ? v.currentTime : offset.value + v.currentTime;
  updateBuffered();
}

function seekTo(t: number) {
  const v = videoEl.value;
  if (!v || !info.value) return;
  t = Math.max(0, Math.min(Math.max(0, duration.value - 0.15), t));
  if (mode.value === "direct") {
    v.currentTime = t;
    curTime.value = t;
  } else {
    offset.value = t;
    curTime.value = t;
    setSrc(streamUrl(current.value, t), true);
  }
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
function onTimelineUp(e: PointerEvent) {
  if (!dragging.value) return;
  dragging.value = false;
  seekTo(dragRatio.value * duration.value);
}

function setRate(r: number) {
  rate.value = r;
  speedMenu.value = false;
  const v = videoEl.value;
  if (v) v.playbackRate = r;
}

function toggleMute() {
  muted.value = !muted.value;
}

watch([volume, muted], () => {
  const v = videoEl.value;
  if (!v) return;
  v.volume = volume.value;
  v.muted = muted.value;
});

function parseTime(s: string): number {
  const m = s.trim().match(/(?:(\d+):)?(\d{1,2}):(\d{2})[.,](\d{1,3})/);
  if (!m) return 0;
  const h = m[1] ? parseInt(m[1], 10) : 0;
  return h * 3600 + parseInt(m[2], 10) * 60 + parseInt(m[3], 10) + parseInt(m[4].padEnd(3, "0"), 10) / 1000;
}

function parseVtt(text: string): Cue[] {
  const cues: Cue[] = [];
  const blocks = text.replace(/\r/g, "").split(/\n{2,}/);
  for (const block of blocks) {
    const lines = block.split("\n");
    const idx = lines.findIndex((l) => l.includes("-->"));
    if (idx < 0) continue;
    const parts = lines[idx].split("-->");
    if (parts.length < 2) continue;
    const start = parseTime(parts[0]);
    const end = parseTime(parts[1].trim().split(/\s+/)[0]);
    const body = lines
      .slice(idx + 1)
      .join("\n")
      .replace(/<[^>]+>/g, "")
      .trim();
    if (body && end > start) cues.push({ start, end, text: body });
  }
  cues.sort((a, b) => a.start - b.start);
  return cues;
}

async function selectSub(key: string) {
  subMenu.value = false;
  if (!key) {
    subKey.value = "";
    subCues.value = [];
    return;
  }
  subLoading.value = true;
  try {
    const res = await fetch(subtitleUrl(current.value, key));
    if (!res.ok) throw new Error("字幕加载失败");
    const text = await res.text();
    const cues = parseVtt(text);
    subCues.value = cues;
    subKey.value = key;
    subDelay.value = 0;
    if (!cues.length) toast("该字幕没有可显示的文本", "error");
  } catch (e) {
    toast(String(e), "error");
  } finally {
    subLoading.value = false;
  }
}

function nudgeDelay(d: number) {
  subDelay.value = Math.round((subDelay.value + d) * 10) / 10;
}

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

async function loadCurrent(item: Item, autoplay: boolean) {
  const v = videoEl.value;
  if (v) v.pause();
  current.value = item;
  info.value = null;
  infoLoading.value = true;
  errorMsg.value = "";
  playing.value = false;
  buffering.value = true;
  curTime.value = 0;
  offset.value = 0;
  bufferedRatio.value = 0;
  duration.value = item.durationMs ? item.durationMs / 1000 : 0;
  subKey.value = "";
  subCues.value = [];
  subDelay.value = 0;
  speedMenu.value = false;
  subMenu.value = false;
  const id = item.id;
  try {
    const inf = await api.videoInfo(id);
    if (current.value.id !== id) return;
    info.value = inf;
    duration.value = inf.durationMs / 1000;
    if (inf.directPlay) {
      setSrc(mediaUrl(item), autoplay);
    } else {
      offset.value = 0;
      setSrc(streamUrl(item, 0), autoplay);
    }
  } catch (e) {
    if (current.value.id !== id) return;
    errorMsg.value = "读取视频信息失败：" + String(e);
    infoLoading.value = false;
    buffering.value = false;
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
}

function closeMenus() {
  speedMenu.value = false;
  subMenu.value = false;
}

function onKey(e: KeyboardEvent) {
  const tag = (e.target as HTMLElement | null)?.tagName;
  if (tag === "INPUT" || tag === "TEXTAREA") return;
  if (e.key === "Escape") {
    if (document.fullscreenElement) return;
    e.preventDefault();
    void close();
  } else if (e.key === " ") {
    e.preventDefault();
    togglePlay();
  } else if (e.key === "ArrowLeft") {
    e.preventDefault();
    seekBy(-5);
  } else if (e.key === "ArrowRight") {
    e.preventDefault();
    seekBy(5);
  } else if (e.key === "ArrowUp") {
    e.preventDefault();
    volume.value = Math.min(1, Math.round((volume.value + 0.05) * 100) / 100);
  } else if (e.key === "ArrowDown") {
    e.preventDefault();
    volume.value = Math.max(0, Math.round((volume.value - 0.05) * 100) / 100);
  } else if (e.key === "m" || e.key === "M") {
    toggleMute();
  }
  showControls();
}

async function close() {
  if (closingFlag) return;
  closingFlag = true;
  closing.value = true;
  window.clearTimeout(hideTimer);
  window.removeEventListener("keydown", onKey);
  window.removeEventListener("fullscreenchange", onFullscreenChange);
  const v = videoEl.value;
  if (v) v.pause();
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
  window.addEventListener("fullscreenchange", onFullscreenChange);
  showControls();
  void loadPlaylist();
  await nextTick();
  await loadCurrent(props.item, true);
});

onBeforeUnmount(() => {
  window.removeEventListener("keydown", onKey);
  window.removeEventListener("fullscreenchange", onFullscreenChange);
  window.clearTimeout(hideTimer);
  const v = videoEl.value;
  if (v) {
    v.pause();
    v.removeAttribute("src");
    v.load();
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
          {{ current.rootName }} · {{ current.relPath }}
        </span>
      </div>
      <div class="p-badges">
        <span class="tag" :class="mode">{{ mode === "direct" ? "直通播放" : "实时转码" }}</span>
        <span v-if="info?.vCodec" class="tag mono">{{ info.vCodec.toUpperCase() }}</span>
      </div>
    </header>

    <div class="p-main">
      <div ref="stageEl" class="p-stage" @click="togglePlay" @dblclick="toggleFullscreen">
        <video
          ref="videoEl"
          class="video"
          :src="src || undefined"
          playsinline
          preload="auto"
          @loadedmetadata="onLoadedMetadata"
          @play="playing = true"
          @pause="playing = false"
          @timeupdate="onTimeUpdate"
          @progress="updateBuffered"
          @waiting="buffering = true"
          @playing="buffering = false"
          @canplay="buffering = false"
          @ended="onEnded"
          @error="onVideoError"
        />
        <div v-if="buffering && !errorMsg" class="buffering">
          <span class="spinner" />
        </div>
        <div v-if="errorMsg" class="p-error">
          <Icon name="info" :size="26" />
          <span>{{ errorMsg }}</span>
        </div>
        <div v-if="currentCue" class="subtitle" :class="{ raised: controlsVisible }">
          {{ currentCue }}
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
          <template v-else>
            <div v-for="row in infoRows" :key="row.k" class="info-row">
              <span class="k">{{ row.k }}</span>
              <span class="v">{{ row.v }}</span>
            </div>
            <div v-if="info?.subtitles.length" class="info-row">
              <span class="k">字幕轨</span>
              <span class="v">{{ info.subtitles.map((s) => s.label).join("、") }}</span>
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
            <span v-if="subLoading" class="spinner" style="width: 11px; height: 11px" />
          </button>
          <Transition name="pop">
            <div v-if="subMenu" class="popover sub-pop">
              <div class="pop-title">字幕</div>
              <button class="pop-item" :class="{ active: !subKey }" @click="selectSub('')">
                <span>关闭</span>
                <Icon v-if="!subKey" name="check" :size="14" />
              </button>
              <button
                v-for="t in info?.subtitles ?? []"
                :key="t.key"
                class="pop-item"
                :class="{ active: subKey === t.key }"
                @click="selectSub(t.key)"
              >
                <span>{{ t.label }}</span>
                <Icon v-if="subKey === t.key" name="check" :size="14" />
              </button>
              <div v-if="!info?.subtitles.length" class="pop-empty">未找到同名字幕或内嵌文本字幕</div>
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
.tag.direct {
  border-color: rgba(52, 211, 153, 0.4);
  color: var(--state-on-text);
  background: rgba(52, 211, 153, 0.12);
}
.tag.transcode {
  border-color: rgba(251, 191, 36, 0.4);
  color: var(--warn-text);
  background: rgba(251, 191, 36, 0.1);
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
.video {
  width: 100%;
  height: 100%;
  display: block;
  object-fit: contain;
  background: #000;
}
.buffering {
  position: absolute;
  left: 50%;
  top: 50%;
  transform: translate(-50%, -50%);
  width: 54px;
  height: 54px;
  border-radius: 50%;
  display: grid;
  place-items: center;
  background: rgba(10, 12, 18, 0.55);
  backdrop-filter: blur(14px);
  border: 1px solid var(--line);
  pointer-events: none;
}
.buffering .spinner {
  width: 22px;
  height: 22px;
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
.subtitle {
  position: absolute;
  left: 50%;
  bottom: 34px;
  transform: translateX(-50%);
  max-width: 86%;
  padding: 5px 16px;
  border-radius: 10px;
  background: rgba(0, 0, 0, 0.52);
  backdrop-filter: blur(8px);
  color: #fff;
  font-size: 25px;
  font-weight: 600;
  line-height: 1.45;
  text-align: center;
  white-space: pre-wrap;
  text-shadow: 0 2px 6px rgba(0, 0, 0, 0.8);
  pointer-events: none;
  transition: bottom 260ms var(--ease);
  z-index: 3;
}
.subtitle.raised {
  bottom: 96px;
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
