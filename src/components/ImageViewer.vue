<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, onMounted, ref, watch } from "vue";
import { save } from "@tauri-apps/plugin-dialog";
import {
  api,
  proxyUrl,
  recipeCoverUrl,
  renderUrl,
  thumbUrl,
  type ImageDetail,
  type Item,
  type Recipe,
} from "../api";
import { useRecipeStore } from "../stores/recipes";
import { copyText, toast } from "../toast";
import Icon from "./Icon.vue";

const props = defineProps<{
  items: Item[];
  index: number;
  total: number;
  originRect: DOMRect | null;
}>();
const emit = defineEmits<{ (e: "update:index", v: number): void; (e: "close"): void }>();

const PANEL_W = 404;

const item = computed(() => props.items[props.index]);
const thumb = computed(() => (item.value ? thumbUrl(item.value, 480) : ""));
const proxySrc = computed(() => (item.value ? proxyUrl(item.value, 2560) : ""));

const recipeStore = useRecipeStore();

const overlayEl = ref<HTMLElement | null>(null);
const wrapEl = ref<HTMLElement | null>(null);
const imgEl = ref<HTMLImageElement | null>(null);

const stageSize = ref({ w: window.innerWidth, h: window.innerHeight });
const settled = ref(false);
const closing = ref(false);

const panel = ref<"info" | "filter" | null>(null);
const pickerOn = ref(false);
const pickerPos = ref<{ x: number; y: number } | null>(null);
const pickColor = ref<{ hex: string; r: number; g: number; b: number; hsl: { h: number; s: number; l: number } } | null>(null);
const samplePx = ref<{ x: number; y: number } | null>(null);
const loupeCanvas = ref<HTMLCanvasElement | null>(null);

const detail = ref<ImageDetail | null>(null);
const detailLoading = ref(false);

const activeRecipeId = ref<string | null>(null);
const strength = ref(100);
const appliedStrength = ref(100);
const comparing = ref(false);
const nonce = ref(0);
const saving = ref(false);
const recipeQuery = ref("");

const shownSrc = ref("");
const loadedSrc = ref("");
let preloadToken = 0;
let strengthTimer = 0;
let samplerCanvas: HTMLCanvasElement | null = null;
let samplerCtx: CanvasRenderingContext2D | null = null;
let samplerSrc = "";
let moveRaf = 0;
let moveEvent: MouseEvent | null = null;

const activeRecipe = computed<Recipe | null>(
  () => recipeStore.list.find((r) => r.id === activeRecipeId.value) ?? null,
);

const displaySrc = computed(() => {
  if (!item.value) return "";
  if (activeRecipeId.value && !comparing.value) {
    return renderUrl(item.value, activeRecipeId.value, appliedStrength.value, 1600, nonce.value);
  }
  return proxySrc.value;
});

const box = computed(() => {
  const panelW = panel.value ? PANEL_W : 0;
  const W = stageSize.value.w;
  const H = stageSize.value.h;
  const topPad = 64;
  const bottomPad = 92;
  const availW = Math.max(200, W - panelW - 48);
  const availH = Math.max(160, H - topPad - bottomPad);
  const iw = item.value?.width || 1600;
  const ih = item.value?.height || 1200;
  const scale = Math.min(availW / iw, availH / ih);
  const w = Math.max(120, Math.round(iw * scale));
  const h = Math.max(80, Math.round(ih * scale));
  return {
    left: Math.round((W - panelW - w) / 2),
    top: Math.round(topPad + (H - topPad - bottomPad - h) / 2),
    w,
    h,
  };
});

const wrapStyle = computed(() => ({
  left: `${box.value.left}px`,
  top: `${box.value.top}px`,
  width: `${box.value.w}px`,
  height: `${box.value.h}px`,
}));

const filteredRecipes = computed(() => {
  const q = recipeQuery.value.trim().toLowerCase();
  const favs = new Set(recipeStore.favorites);
  const list = recipeStore.list.filter((r) => {
    if (!q) return true;
    return (
      r.displayName.toLowerCase().includes(q) ||
      r.author.toLowerCase().includes(q) ||
      r.camera.toLowerCase().includes(q)
    );
  });
  return [...list].sort((a, b) => Number(favs.has(b.id)) - Number(favs.has(a.id)));
});

function updateStageSize() {
  stageSize.value = { w: window.innerWidth, h: window.innerHeight };
}

function preload(src: string) {
  if (!src) return;
  const token = ++preloadToken;
  const img = new Image();
  img.crossOrigin = "anonymous";
  img.onload = () => {
    if (token === preloadToken) shownSrc.value = src;
  };
  img.onerror = () => {
    if (token === preloadToken) shownSrc.value = src;
  };
  img.src = src;
}

watch(displaySrc, (src) => preload(src));

watch(
  () => item.value?.id,
  (id) => {
    detail.value = null;
    samplerCanvas = null;
    samplerCtx = null;
    samplerSrc = "";
    pickerPos.value = null;
    pickColor.value = null;
    samplePx.value = null;
    if (!id) return;
    shownSrc.value = proxySrc.value;
    loadedSrc.value = "";
    preloadToken++;
    void loadDetail(id);
  },
  { immediate: true },
);

async function loadDetail(id: number) {
  detailLoading.value = true;
  try {
    const d = await api.imageDetail(id);
    if (item.value?.id === id) detail.value = d;
  } catch (e) {
    toast(String(e), "error");
  } finally {
    if (item.value?.id === id) detailLoading.value = false;
  }
}

watch(strength, (v) => {
  window.clearTimeout(strengthTimer);
  strengthTimer = window.setTimeout(() => {
    appliedStrength.value = v;
    nonce.value++;
  }, 70);
});

function slide(dir: number) {
  const el = wrapEl.value;
  if (!el) return;
  el.animate(
    [
      { opacity: 0.35, transform: `translateX(${dir * 28}px) scale(.985)` },
      { opacity: 1, transform: "none" },
    ],
    { duration: 260, easing: "cubic-bezier(.22,1,.36,1)" },
  );
}

watch(
  () => props.index,
  () => {
    slide(1);
  },
);

function go(delta: number) {
  const next = props.index + delta;
  if (next < 0 || next >= props.total) return;
  emit("update:index", next);
}

function togglePanel(p: "info" | "filter") {
  panel.value = panel.value === p ? null : p;
  if (panel.value === "filter") void recipeStore.load();
}

function togglePicker() {
  pickerOn.value = !pickerOn.value;
  if (!pickerOn.value) {
    pickerPos.value = null;
    pickColor.value = null;
  }
}

function getSampler(): HTMLCanvasElement | null {
  const img = imgEl.value;
  if (!img || !img.complete || img.naturalWidth === 0) return null;
  if (samplerCanvas && samplerSrc === shownSrc.value) return samplerCanvas;
  const c = document.createElement("canvas");
  c.width = img.naturalWidth;
  c.height = img.naturalHeight;
  const ctx = c.getContext("2d", { willReadFrequently: true });
  if (!ctx) return null;
  try {
    ctx.drawImage(img, 0, 0);
  } catch {
    return null;
  }
  samplerCanvas = c;
  samplerCtx = ctx;
  samplerSrc = shownSrc.value;
  return c;
}

function rgbToHsl(r: number, g: number, b: number) {
  r /= 255;
  g /= 255;
  b /= 255;
  const max = Math.max(r, g, b);
  const min = Math.min(r, g, b);
  let h = 0;
  let s = 0;
  const l = (max + min) / 2;
  if (max !== min) {
    const d = max - min;
    s = l > 0.5 ? d / (2 - max - min) : d / (max + min);
    switch (max) {
      case r:
        h = (g - b) / d + (g < b ? 6 : 0);
        break;
      case g:
        h = (b - r) / d + 2;
        break;
      default:
        h = (r - g) / d + 4;
    }
    h /= 6;
  }
  return { h: Math.round(h * 360), s: Math.round(s * 100), l: Math.round(l * 100) };
}

function onStageMove(e: MouseEvent) {
  if (!pickerOn.value) return;
  moveEvent = e;
  if (moveRaf) return;
  moveRaf = requestAnimationFrame(() => {
    moveRaf = 0;
    const ev = moveEvent;
    moveEvent = null;
    if (ev) processMove(ev);
  });
}

function processMove(e: MouseEvent) {
  const wrap = wrapEl.value;
  if (!wrap) return;
  const r = wrap.getBoundingClientRect();
  if (e.clientX < r.left || e.clientX > r.right || e.clientY < r.top || e.clientY > r.bottom) {
    pickerPos.value = null;
    return;
  }
  pickerPos.value = { x: e.clientX, y: e.clientY };
  const sampler = getSampler();
  if (!sampler || !samplerCtx) return;
  const u = (e.clientX - r.left) / r.width;
  const v = (e.clientY - r.top) / r.height;
  const sx = Math.min(sampler.width - 1, Math.max(0, Math.floor(u * sampler.width)));
  const sy = Math.min(sampler.height - 1, Math.max(0, Math.floor(v * sampler.height)));
  const data = samplerCtx.getImageData(sx, sy, 1, 1).data;
  const r0 = data[0];
  const g0 = data[1];
  const b0 = data[2];
  const hex = `#${[r0, g0, b0].map((n) => n.toString(16).padStart(2, "0")).join("").toUpperCase()}`;
  pickColor.value = { hex, r: r0, g: g0, b: b0, hsl: rgbToHsl(r0, g0, b0) };
  samplePx.value = { x: sx, y: sy };
}

function drawLoupe() {
  const canvas = loupeCanvas.value;
  const pos = samplePx.value;
  if (!canvas || !pos) return;
  const sampler = getSampler();
  const ctx = canvas.getContext("2d");
  if (!ctx) return;
  const size = canvas.width;
  const cells = 13;
  const zoom = size / cells;
  const half = Math.floor(cells / 2);
  ctx.imageSmoothingEnabled = false;
  ctx.fillStyle = "#0a0b11";
  ctx.fillRect(0, 0, size, size);
  if (!sampler) return;
  const sx0 = pos.x - half;
  const sy0 = pos.y - half;
  const cx0 = Math.max(0, sx0);
  const cy0 = Math.max(0, sy0);
  const cx1 = Math.min(sampler.width, sx0 + cells);
  const cy1 = Math.min(sampler.height, sy0 + cells);
  if (cx1 > cx0 && cy1 > cy0) {
    ctx.drawImage(
      sampler,
      cx0,
      cy0,
      cx1 - cx0,
      cy1 - cy0,
      (cx0 - sx0) * zoom,
      (cy0 - sy0) * zoom,
      (cx1 - cx0) * zoom,
      (cy1 - cy0) * zoom,
    );
  }
}

watch([pickerPos, samplePx, loupeCanvas], async () => {
  await nextTick();
  drawLoupe();
});

const loupeStyle = computed(() => {
  const p = pickerPos.value;
  if (!p) return {};
  const W = window.innerWidth;
  const H = window.innerHeight;
  const cardW = 180;
  const cardH = 246;
  let left = p.x + 26;
  let top = p.y + 26;
  if (left + cardW > W - 12) left = p.x - cardW - 26;
  if (top + cardH > H - 12) top = p.y - cardH - 26;
  left = Math.max(10, left);
  top = Math.max(10, top);
  return { left: `${left}px`, top: `${top}px` };
});

function onStageClick() {
  if (!pickerOn.value || !pickColor.value) return;
  void copyText(pickColor.value.hex, `已复制 ${pickColor.value.hex}`);
}

async function selectRecipe(r: Recipe | null) {
  if (!r) {
    activeRecipeId.value = null;
    return;
  }
  if (activeRecipeId.value === r.id) {
    activeRecipeId.value = null;
    return;
  }
  try {
    await api.recipeParams(r.id);
    activeRecipeId.value = r.id;
    nonce.value++;
  } catch (e) {
    toast("滤镜参数获取失败：" + String(e), "error");
  }
}

async function saveAs() {
  if (!activeRecipe.value || !item.value || saving.value) return;
  const base = item.value.name.replace(/\.[^.]+$/, "");
  const safe = activeRecipe.value.displayName.replace(/[\\/:*?"<>|]/g, "_");
  const dest = await save({
    title: "另存为 JPEG",
    defaultPath: `${base}_${safe}.jpg`,
    filters: [{ name: "JPEG 图片", extensions: ["jpg", "jpeg"] }],
  });
  if (!dest) return;
  saving.value = true;
  try {
    await api.exportRecipeImage(item.value.id, activeRecipe.value.id, appliedStrength.value, dest);
    toast("已导出到 " + dest, "success");
  } catch (e) {
    toast("导出失败：" + String(e), "error");
  } finally {
    saving.value = false;
  }
}

function onKey(e: KeyboardEvent) {
  const tag = (e.target as HTMLElement | null)?.tagName;
  if (tag === "INPUT" || tag === "TEXTAREA") return;
  if (e.key === "Escape") {
    e.preventDefault();
    void close();
  } else if (e.key === "ArrowLeft") {
    e.preventDefault();
    go(-1);
  } else if (e.key === "ArrowRight") {
    e.preventDefault();
    go(1);
  } else if (e.key === "i" || e.key === "I") {
    togglePanel("info");
  }
}

async function close() {
  if (closing.value) return;
  closing.value = true;
  window.removeEventListener("keydown", onKey);
  window.removeEventListener("resize", updateStageSize);
  const tasks: Promise<unknown>[] = [];
  if (wrapEl.value && props.originRect) {
    const from = wrapEl.value.getBoundingClientRect();
    const to = props.originRect;
    const anim = wrapEl.value.animate(
      [
        { left: `${from.left}px`, top: `${from.top}px`, width: `${from.width}px`, height: `${from.height}px`, opacity: 1 },
        { left: `${to.left}px`, top: `${to.top}px`, width: `${to.width}px`, height: `${to.height}px`, opacity: 0.6 },
      ],
      { duration: 300, easing: "cubic-bezier(.22,1,.36,1)", fill: "forwards" },
    );
    tasks.push(anim.finished.catch(() => undefined));
  }
  if (overlayEl.value) {
    const anim = overlayEl.value.animate([{ opacity: 1 }, { opacity: 0 }], {
      duration: 260,
      easing: "ease",
      fill: "forwards",
    });
    tasks.push(anim.finished.catch(() => undefined));
  }
  await Promise.all(tasks);
  emit("close");
}

onMounted(async () => {
  window.addEventListener("keydown", onKey);
  window.addEventListener("resize", updateStageSize);
  updateStageSize();
  void recipeStore.load();
  await nextTick();
  if (wrapEl.value && props.originRect) {
    const from = props.originRect;
    const to = box.value;
    const anim = wrapEl.value.animate(
      [
        {
          left: `${from.left}px`,
          top: `${from.top}px`,
          width: `${from.width}px`,
          height: `${from.height}px`,
          borderRadius: "12px",
        },
        { left: `${to.left}px`, top: `${to.top}px`, width: `${to.w}px`, height: `${to.h}px`, borderRadius: "10px" },
      ],
      { duration: 420, easing: "cubic-bezier(.22,1,.36,1)" },
    );
    anim.onfinish = () => {
      settled.value = true;
    };
  } else {
    settled.value = true;
  }
});

onBeforeUnmount(() => {
  window.removeEventListener("keydown", onKey);
  window.removeEventListener("resize", updateStageSize);
  window.clearTimeout(strengthTimer);
  if (moveRaf) cancelAnimationFrame(moveRaf);
});
</script>

<template>
  <div v-if="item" ref="overlayEl" class="viewer" :class="{ 'panel-open': !!panel }">
    <div class="backdrop" :style="{ backgroundImage: `url(${thumb})` }" />
    <div class="backdrop-veil" />

    <header class="v-top">
      <button class="icon-btn" @click="close">
        <Icon name="arrow-left" :size="19" />
      </button>
      <div class="v-title">
        <span class="name">{{ item.name }}</span>
        <span class="sub">{{ item.rootName }}</span>
      </div>
      <div class="v-actions">
        <button class="icon-btn" :class="{ active: pickerOn }" @click="togglePicker">
          <Icon name="pipette" :size="18" />
        </button>
        <button class="icon-btn" :class="{ active: panel === 'info' }" @click="togglePanel('info')">
          <Icon name="info" :size="18" />
        </button>
        <button class="icon-btn" :class="{ active: panel === 'filter' }" @click="togglePanel('filter')">
          <Icon name="palette" :size="18" />
        </button>
      </div>
    </header>

    <div class="stage" @mousemove="onStageMove" @mouseleave="pickerPos = null" @click="onStageClick">
      <div
        ref="wrapEl"
        class="img-wrap"
        :class="{ smooth: settled, contain: settled, picking: pickerOn }"
        :style="wrapStyle"
      >
        <img class="ph" :src="thumb" alt="" draggable="false" />
        <img
          ref="imgEl"
          class="main"
          :class="{ ready: loadedSrc === shownSrc }"
          :src="shownSrc"
          crossorigin="anonymous"
          alt=""
          draggable="false"
          @load="loadedSrc = shownSrc"
        />
      </div>

      <button class="nav prev" :disabled="index <= 0" @click.stop="go(-1)">
        <Icon name="chevron-left" :size="28" />
      </button>
      <button class="nav next" :disabled="index >= total - 1" @click.stop="go(1)">
        <Icon name="chevron-right" :size="28" />
      </button>
    </div>

    <footer class="v-bottom">
      <div class="counter glass">
        <span class="num cur">{{ index + 1 }}</span>
        <span class="sep">/</span>
        <span class="num">{{ total }}</span>
      </div>
      <div v-if="activeRecipe" class="active-chip glass">
        <span class="dot" :style="{ background: '#6EE7F9', color: '#6EE7F9' }" />
        {{ activeRecipe.displayName }}
        <span class="pct num">{{ appliedStrength }}%</span>
      </div>
    </footer>

    <div v-if="pickerOn && pickerPos && pickColor" class="loupe glass" :style="loupeStyle">
      <canvas ref="loupeCanvas" width="156" height="156" />
      <div class="loupe-info">
        <div class="swatch" :style="{ background: pickColor.hex }" />
        <div class="vals">
          <div class="hex num">{{ pickColor.hex }}</div>
          <div class="row num">RGB {{ pickColor.r }}, {{ pickColor.g }}, {{ pickColor.b }}</div>
          <div class="row num">HSL {{ pickColor.hsl.h }}°, {{ pickColor.hsl.s }}%, {{ pickColor.hsl.l }}%</div>
        </div>
      </div>
      <div class="loupe-hint">点击画面复制色值</div>
    </div>

    <Transition name="panel">
      <aside v-if="panel" class="panel">
        <div class="panel-head">
          <div class="tabs">
            <button :class="{ active: panel === 'info' }" @click="panel = 'info'">信息</button>
            <button :class="{ active: panel === 'filter' }" @click="panel = 'filter'">滤镜</button>
          </div>
          <button class="icon-btn" @click="panel = null">
            <Icon name="x" :size="16" />
          </button>
        </div>

        <div v-if="panel === 'info'" class="panel-body info-body">
          <template v-if="detail">
            <section class="group">
              <h4>文件</h4>
              <div v-for="row in detail.fileRows" :key="row.label" class="row-item">
                <span class="k">{{ row.label }}</span>
                <span class="v">{{ row.value }}</span>
              </div>
            </section>
            <section v-if="detail.cameraRows.length" class="group">
              <h4>拍摄与器材</h4>
              <div v-for="row in detail.cameraRows" :key="row.label" class="row-item">
                <span class="k">{{ row.label }}</span>
                <span class="v">{{ row.value }}</span>
              </div>
            </section>
            <section v-else class="group">
              <h4>拍摄与器材</h4>
              <p class="muted">没有可读取的 EXIF 信息。</p>
            </section>
            <section v-if="detail.extraRows.length" class="group">
              <h4>其它</h4>
              <div v-for="row in detail.extraRows" :key="row.label" class="row-item">
                <span class="k">{{ row.label }}</span>
                <span class="v">{{ row.value }}</span>
              </div>
            </section>
          </template>
          <div v-else class="panel-loading">
            <span class="spinner" />
            <span>正在读取信息…</span>
          </div>
        </div>

        <div v-else class="filter-body">
          <div class="filter-head">
            <div class="search-box">
              <Icon name="search" :size="14" />
              <input v-model="recipeQuery" placeholder="搜索滤镜/作者" spellcheck="false" />
              <button v-if="recipeQuery" class="clear" @click="recipeQuery = ''">
                <Icon name="x" :size="11" />
              </button>
            </div>
            <button class="icon-btn" :disabled="recipeStore.loading" @click="recipeStore.load(true)">
              <span v-if="recipeStore.loading" class="spinner" style="width: 14px; height: 14px" />
              <Icon v-else name="refresh" :size="16" />
            </button>
          </div>

          <div class="recipe-scroll">
            <div v-if="recipeStore.loading && !recipeStore.list.length" class="panel-loading">
              <span class="spinner" />
              <span>正在获取尼康云创滤镜…</span>
            </div>
            <div v-else-if="recipeStore.error && !recipeStore.list.length" class="panel-loading col">
              <span class="muted">滤镜目录加载失败：{{ recipeStore.error }}</span>
              <button class="btn btn-sm" @click="recipeStore.load(true)">重试</button>
            </div>
            <div v-else class="recipe-grid">
              <button class="recipe-card original" :class="{ active: !activeRecipeId }" @click="selectRecipe(null)">
                <div class="cover original-cover">
                  <img :src="thumb" alt="" draggable="false" />
                </div>
                <div class="r-name">原图</div>
                <div class="r-sub">不套用滤镜</div>
              </button>
              <div
                v-for="r in filteredRecipes"
                :key="r.id"
                class="recipe-card"
                role="button"
                tabindex="0"
                :class="{ active: activeRecipeId === r.id }"
                @click="selectRecipe(r)"
                @keydown.enter="selectRecipe(r)"
              >
                <div class="cover">
                  <img :src="recipeCoverUrl(r)" loading="lazy" alt="" draggable="false" />
                  <span class="check" v-if="activeRecipeId === r.id"><Icon name="check" :size="12" /></span>
                </div>
                <div class="r-name">{{ r.displayName }}</div>
                <div class="r-sub">{{ r.author }}</div>
                <button
                  class="fav"
                  :class="{ on: recipeStore.favorites.includes(r.id) }"
                  @click.stop="recipeStore.toggleFavorite(r.id)"
                >
                  <Icon name="star" :size="13" :filled="recipeStore.favorites.includes(r.id)" />
                </button>
              </div>
            </div>
          </div>

          <div class="filter-foot">
            <template v-if="activeRecipe">
              <div class="strength-row">
                <span class="lbl">强度</span>
                <input v-model.number="strength" type="range" min="0" max="100" step="1" :style="{ '--fill': strength + '%' }" />
                <span class="val num">{{ strength }}%</span>
              </div>
              <div class="foot-btns">
                <button
                  class="btn btn-sm"
                  :class="{ 'compare-on': comparing }"
                  @pointerdown="comparing = true"
                  @pointerup="comparing = false"
                  @pointerleave="comparing = false"
                  @pointercancel="comparing = false"
                >
                  <Icon name="compare" :size="15" /> 按住看原图
                </button>
                <button class="btn btn-sm btn-primary" :disabled="saving" @click="saveAs">
                  <span v-if="saving" class="spinner" style="width: 13px; height: 13px" />
                  <Icon v-else name="download" :size="15" /> 另存为 JPEG
                </button>
              </div>
            </template>
            <div v-else class="foot-hint">选择滤镜即可预览，按住对比原图。</div>
          </div>
        </div>
      </aside>
    </Transition>
  </div>
</template>

<style scoped>
.viewer {
  position: fixed;
  inset: 0;
  z-index: 100;
  overflow: hidden;
  animation: viewerIn 280ms var(--ease) both;
}
@keyframes viewerIn {
  from {
    opacity: 0;
  }
  to {
    opacity: 1;
  }
}
.backdrop {
  position: absolute;
  inset: -80px;
  background-size: cover;
  background-position: center;
  filter: var(--viewer-backdrop-filter);
  transform: scale(1.12);
  transition: background-image 300ms ease;
}
.backdrop-veil {
  position: absolute;
  inset: 0;
  background: var(--viewer-veil);
}
.v-top {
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
}
.v-top .icon-btn {
  width: 38px;
  height: 38px;
  border-radius: 12px;
  color: var(--text-1);
  background: var(--float-btn-bg);
  border: 1px solid var(--line);
  backdrop-filter: blur(16px);
}
.v-top .icon-btn:hover {
  background: var(--float-btn-bg-hover);
}
.v-top .icon-btn.active {
  color: var(--on-grad);
  background: var(--grad);
  border-color: transparent;
  box-shadow: 0 4px 20px rgba(139, 92, 246, 0.45);
}
.v-title {
  display: flex;
  flex-direction: column;
  min-width: 0;
  line-height: 1.35;
}
.v-title .name {
  font-size: 14px;
  font-weight: 600;
  white-space: nowrap;
  overflow: hidden;
  text-overflow: ellipsis;
  max-width: 46vw;
}
.v-title .sub {
  font-size: 11.5px;
  color: var(--text-2);
  white-space: nowrap;
  overflow: hidden;
  text-overflow: ellipsis;
  max-width: 46vw;
}
.v-actions {
  margin-left: auto;
  display: flex;
  gap: 8px;
}
.stage {
  position: absolute;
  inset: 0;
  z-index: 2;
}
.img-wrap {
  position: absolute;
  overflow: hidden;
  border-radius: 10px;
  background: var(--surface-tile);
  box-shadow: 0 30px 90px rgba(0, 0, 0, 0.35);
  cursor: default;
  will-change: left, top, width, height;
}
.img-wrap.smooth {
  transition:
    left 340ms var(--ease),
    top 340ms var(--ease),
    width 340ms var(--ease),
    height 340ms var(--ease);
}
.img-wrap.picking {
  cursor: crosshair;
  box-shadow:
    0 30px 90px rgba(0, 0, 0, 0.35),
    0 0 0 1px rgba(110, 231, 249, 0.55),
    0 0 30px rgba(110, 231, 249, 0.18);
}
.img-wrap img {
  position: absolute;
  inset: 0;
  width: 100%;
  height: 100%;
  pointer-events: none;
  -webkit-user-drag: none;
}
.img-wrap .ph {
  object-fit: cover;
  filter: var(--img-ph-filter);
  transform: scale(1.12);
  opacity: 0.9;
}
.img-wrap .main {
  object-fit: cover;
  opacity: 0;
  transition: opacity 260ms var(--ease);
}
.img-wrap.contain .main {
  object-fit: contain;
}
.img-wrap .main.ready {
  opacity: 1;
}
.nav {
  position: absolute;
  top: 50%;
  transform: translateY(-50%);
  width: 46px;
  height: 46px;
  border-radius: 50%;
  display: grid;
  place-items: center;
  color: var(--text-1);
  background: var(--float-btn-bg);
  border: 1px solid var(--line);
  backdrop-filter: blur(16px);
  z-index: 5;
  opacity: 0.55;
  transition:
    opacity var(--dur-2) var(--ease),
    background var(--dur-2) var(--ease),
    right 320ms var(--ease),
    transform var(--dur-2) var(--ease);
}
.nav:hover {
  opacity: 1;
  background: var(--float-btn-bg-hover);
}
.nav:active {
  transform: translateY(-50%) scale(0.93);
}
.nav:disabled {
  opacity: 0.12;
  pointer-events: none;
}
.nav.prev {
  left: 20px;
}
.nav.next {
  right: 20px;
}
/* 右侧面板展开时，把「下一张」让到面板左侧 */
.viewer.panel-open .nav.next {
  right: 420px;
}
.v-bottom {
  position: absolute;
  left: 0;
  right: 0;
  bottom: 0;
  height: 76px;
  display: flex;
  align-items: center;
  justify-content: center;
  gap: 12px;
  z-index: 6;
  background: var(--viewer-bottom-grad);
  pointer-events: none;
}
.v-bottom > * {
  pointer-events: auto;
}
.counter {
  display: flex;
  align-items: center;
  justify-content: center;
  line-height: 1;
  gap: 6px;
  height: 34px;
  padding: 0 15px;
  border-radius: 999px;
  font-size: 12.5px;
  color: var(--text-2);
}
.counter .cur {
  color: var(--text-1);
  font-size: 14px;
  font-weight: 600;
}
.counter .sep {
  opacity: 0.4;
}
.active-chip {
  display: flex;
  align-items: center;
  gap: 7px;
  height: 34px;
  padding: 0 14px;
  border-radius: 999px;
  font-size: 12.5px;
}
.active-chip .pct {
  color: var(--accent-1);
  margin-left: 2px;
}
.loupe {
  position: fixed;
  z-index: 120;
  width: 180px;
  padding: 11px;
  border-radius: 16px;
  box-shadow: var(--shadow-2);
  pointer-events: none;
  animation: riseIn 160ms var(--ease) both;
}
.loupe canvas {
  display: block;
  width: 156px;
  height: 156px;
  border-radius: 10px;
  image-rendering: pixelated;
  border: 1px solid var(--line-strong);
}
.loupe-info {
  display: flex;
  gap: 9px;
  align-items: center;
  margin-top: 10px;
}
.swatch {
  width: 34px;
  height: 34px;
  border-radius: 9px;
  border: 1px solid var(--line-strong);
  flex: none;
  box-shadow: 0 0 14px rgba(0, 0, 0, 0.4);
}
.vals {
  min-width: 0;
  line-height: 1.35;
}
.vals .hex {
  font-size: 13px;
  font-weight: 700;
  letter-spacing: 0.03em;
}
.vals .row {
  font-size: 10.5px;
  color: var(--text-2);
  white-space: nowrap;
}
.loupe-hint {
  margin-top: 8px;
  font-size: 10.5px;
  color: var(--text-3);
  text-align: center;
  letter-spacing: 0.03em;
}

.panel {
  position: absolute;
  top: 64px;
  right: 12px;
  bottom: 12px;
  width: 392px;
  z-index: 8;
  border-radius: 20px;
  background: var(--panel-bg);
  backdrop-filter: blur(30px) saturate(150%);
  border: 1px solid var(--line-strong);
  box-shadow: var(--shadow-2);
  display: flex;
  flex-direction: column;
  overflow: hidden;
}
.panel-enter-active,
.panel-leave-active {
  transition:
    transform 320ms var(--ease),
    opacity 260ms var(--ease);
}
.panel-enter-from,
.panel-leave-to {
  transform: translateX(26px);
  opacity: 0;
}
.panel-head {
  flex: none;
  display: flex;
  align-items: center;
  justify-content: space-between;
  padding: 12px 12px 10px 14px;
  border-bottom: 1px solid var(--line);
}
.tabs {
  display: flex;
  gap: 4px;
  padding: 3px;
  border-radius: 10px;
  background: var(--surface-tile);
}
.tabs button {
  height: 28px;
  padding: 0 16px;
  border-radius: 8px;
  font-size: 12.5px;
  font-weight: 500;
  color: var(--text-2);
  transition: all var(--dur-2) var(--ease);
}
.tabs button.active {
  color: var(--text-1);
  background: var(--surface-strong);
  box-shadow: var(--seg-shadow);
}
.panel-body {
  flex: 1;
  min-height: 0;
  overflow-y: auto;
  padding: 16px;
}
.info-body {
  user-select: text;
}
.group {
  margin-bottom: 20px;
}
.group h4 {
  margin: 0 0 8px;
  font-size: 11px;
  font-weight: 600;
  letter-spacing: 0.12em;
  color: var(--text-3);
  text-transform: uppercase;
}
.row-item {
  display: flex;
  justify-content: space-between;
  gap: 14px;
  padding: 7px 0;
  border-bottom: 1px dashed var(--line);
  font-size: 12.5px;
  line-height: 1.5;
}
.row-item:last-child {
  border-bottom: none;
}
.row-item .k {
  color: var(--text-3);
  flex: none;
  min-width: 64px;
}
.row-item .v {
  color: var(--text-1);
  text-align: right;
  word-break: break-all;
}
.muted {
  color: var(--text-3);
  font-size: 12.5px;
  margin: 0;
}
.panel-loading {
  display: flex;
  align-items: center;
  justify-content: center;
  gap: 10px;
  height: 160px;
  color: var(--text-2);
  font-size: 12.5px;
}
.panel-loading.col {
  flex-direction: column;
}
.filter-body {
  flex: 1;
  min-height: 0;
  display: flex;
  flex-direction: column;
}
.filter-head {
  flex: none;
  display: flex;
  align-items: center;
  gap: 8px;
  padding: 12px 14px 10px;
}
.search-box {
  flex: 1;
  display: flex;
  align-items: center;
  gap: 7px;
  height: 32px;
  padding: 0 10px;
  border-radius: 10px;
  background: var(--surface-input);
  border: 1px solid var(--line);
  color: var(--text-3);
}
.search-box:focus-within {
  border-color: rgba(139, 140, 248, 0.6);
  color: var(--text-2);
}
.search-box input {
  flex: 1;
  min-width: 0;
  background: transparent;
  border: none;
  outline: none;
  color: var(--text-1);
  font-size: 12.5px;
}
.search-box input::placeholder {
  color: var(--text-3);
}
.search-box .clear {
  display: grid;
  place-items: center;
  width: 18px;
  height: 18px;
  border-radius: 50%;
  background: var(--surface-strong);
  color: var(--text-2);
}
.recipe-scroll {
  flex: 1;
  min-height: 0;
  overflow-y: auto;
  padding: 4px 14px 14px;
}
.recipe-grid {
  display: grid;
  grid-template-columns: repeat(2, minmax(0, 1fr));
  gap: 10px;
}
.recipe-card {
  position: relative;
  min-width: 0;
  text-align: left;
  padding: 7px;
  border-radius: 14px;
  background: var(--surface-tile);
  border: 1px solid var(--line);
  transition:
    transform var(--dur-2) var(--ease),
    border-color var(--dur-2) var(--ease),
    background var(--dur-2) var(--ease),
    box-shadow var(--dur-2) var(--ease);
}
.recipe-card:hover {
  transform: translateY(-2px);
  background: var(--surface-tile-hover);
  border-color: var(--line-strong);
}
.recipe-card.active {
  border-color: rgba(139, 140, 248, 0.75);
  background: rgba(139, 92, 246, 0.13);
  box-shadow: 0 0 0 1px rgba(139, 140, 248, 0.28), 0 8px 26px rgba(139, 92, 246, 0.22);
}
.recipe-card .cover {
  position: relative;
  aspect-ratio: 4 / 3;
  border-radius: 9px;
  overflow: hidden;
  background: var(--recipe-cover-bg);
  margin-bottom: 7px;
}
.recipe-card .cover img {
  width: 100%;
  height: 100%;
  object-fit: cover;
  display: block;
  transition: transform 400ms var(--ease);
}
.recipe-card:hover .cover img {
  transform: scale(1.06);
}
.recipe-card.original .cover img {
  object-fit: cover;
  filter: none;
}
.recipe-card .check {
  position: absolute;
  top: 6px;
  right: 6px;
  width: 20px;
  height: 20px;
  border-radius: 50%;
  display: grid;
  place-items: center;
  background: var(--grad);
  color: var(--on-grad);
  box-shadow: 0 2px 10px rgba(0, 0, 0, 0.3);
}
.r-name {
  font-size: 12.5px;
  font-weight: 600;
  color: var(--text-1);
  white-space: nowrap;
  overflow: hidden;
  text-overflow: ellipsis;
  padding-right: 18px;
}
.r-sub {
  font-size: 10.5px;
  color: var(--text-3);
  white-space: nowrap;
  overflow: hidden;
  text-overflow: ellipsis;
  margin-top: 1px;
}
.fav {
  position: absolute;
  top: 11px;
  right: 11px;
  width: 24px;
  height: 24px;
  border-radius: 50%;
  display: grid;
  place-items: center;
  color: var(--media-chip-text);
  background: var(--media-chip-bg);
  backdrop-filter: blur(10px);
  opacity: 0;
  transition: opacity var(--dur-2) var(--ease), color var(--dur-2) var(--ease), transform var(--dur-1) var(--ease);
}
.recipe-card:hover .fav,
.fav.on {
  opacity: 1;
}
.fav.on {
  color: #fbbf24;
}
.fav:active {
  transform: scale(0.88);
}
.filter-foot {
  flex: none;
  padding: 12px 14px 14px;
  border-top: 1px solid var(--line);
  background: var(--toolbar-bg);
}
.strength-row {
  display: flex;
  align-items: center;
  gap: 10px;
  margin-bottom: 11px;
}
.strength-row .lbl {
  font-size: 12px;
  color: var(--text-2);
  flex: none;
}
.strength-row input {
  flex: 1;
}
.strength-row .val {
  width: 40px;
  text-align: right;
  font-size: 12px;
  color: var(--text-1);
  flex: none;
}
.foot-btns {
  display: flex;
  gap: 8px;
}
.foot-btns .btn {
  flex: 1;
}
.compare-on {
  background: rgba(110, 231, 249, 0.18) !important;
  border-color: rgba(110, 231, 249, 0.55) !important;
  color: var(--tag-read-text);
}
.foot-hint {
  font-size: 12px;
  color: var(--text-3);
  text-align: center;
  padding: 2px 0;
}
</style>
