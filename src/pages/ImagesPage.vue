<script setup lang="ts">
import { computed, nextTick, onActivated, onBeforeUnmount, onMounted, ref, watch } from "vue";
import { open } from "@tauri-apps/plugin-dialog";
import { thumbUrl, type Item } from "../api";
import { useChunkedQuery } from "../composables/useChunkedQuery";
import { rowsInView } from "../visibleRows";
import { useLibraryStore } from "../stores/library";
import { toast } from "../toast";
import EmptyState from "../components/EmptyState.vue";
import Icon from "../components/Icon.vue";
import ImageCard from "../components/ImageCard.vue";
import ImageViewer from "../components/ImageViewer.vue";
import SortSelect from "../components/SortSelect.vue";
import RootSelect from "../components/RootSelect.vue";

const sortOptions = [
  { value: "mtime", label: "最近修改" },
  { value: "taken", label: "拍摄时间" },
  { value: "name", label: "文件名" },
  { value: "size", label: "文件大小" },
];

interface Cell {
  item: Item;
  width: number;
}
interface Row {
  key: string;
  top: number;
  height: number;
  cells: Cell[];
}

const GAP = 10;
const PAD_X = 36;

const library = useLibraryStore();
const roots = computed(() => library.roots("image"));

const rootFilter = ref<"all" | number>("all");
const sort = ref("mtime");
const searchInput = ref("");
const search = ref("");
const rowHeight = ref(220);

const rootIds = computed<number[] | null>(() =>
  rootFilter.value === "all" ? null : [rootFilter.value as number],
);

const { items, total, loading, loadedOnce, hasMore, loadFirst, loadMore, refreshLoaded } =
  useChunkedQuery("image", rootIds, sort, search);

const scrollEl = ref<HTMLElement | null>(null);
const containerW = ref(0);
const viewportH = ref(0);
const scrollTop = ref(0);
const viewerIndex = ref<number | null>(null);
const originRect = ref<DOMRect | null>(null);

let searchTimer = 0;
let scanTimer = 0;
let ro: ResizeObserver | null = null;

watch(searchInput, (v) => {
  window.clearTimeout(searchTimer);
  searchTimer = window.setTimeout(() => {
    search.value = v;
  }, 220);
});

watch([rootIds, sort, search], async () => {
  if (scrollEl.value) scrollEl.value.scrollTop = 0;
  scrollTop.value = 0;
  await loadFirst();
  void maybeFill();
});

watch(
  () => roots.value.map((r) => r.id).join(","),
  (next, prev) => {
    if (rootFilter.value !== "all" && !roots.value.some((r) => r.id === rootFilter.value)) {
      // 当前筛选的文件夹已删除：切回「全部」，由 rootIds 监听触发重新加载
      rootFilter.value = "all";
      return;
    }
    // 页面被 KeepAlive 缓存，文件夹在设置页被删除后需主动重新查询
    const before = (prev || "").split(",").filter(Boolean);
    const now = next.split(",").filter(Boolean);
    if (before.some((id) => !now.includes(id))) void loadFirst();
  },
);

watch(
  () => library.scanTick,
  () => {
    window.clearTimeout(scanTimer);
    scanTimer = window.setTimeout(() => void refreshLoaded(), 420);
  },
);

const zoomFill = computed(() => `${((rowHeight.value - 140) / (320 - 140)) * 100}%`);

const rows = computed<Row[]>(() => {
  const W = containerW.value;
  const H = rowHeight.value;
  const list = items.value;
  if (!W || !list.length) return [];
  const out: Row[] = [];
  let cur: { item: Item; aspect: number }[] = [];
  let aspectSum = 0;
  let top = 0;

  const commit = (rowH: number, justify: boolean) => {
    if (!cur.length) return;
    const cells: Cell[] = cur.map((c) => ({ item: c.item, width: c.aspect * rowH }));
    if (justify) {
      const used = cells.reduce((s, c) => s + c.width, 0) + GAP * (cells.length - 1);
      cells[cells.length - 1].width += W - used;
    }
    out.push({
      key: `${cells[0].item.id}-${cells.length}-${out.length}`,
      top,
      height: rowH,
      cells,
    });
    top += rowH + GAP;
    cur = [];
    aspectSum = 0;
  };

  for (const it of list) {
    let a = it.width && it.height && it.height > 0 ? it.width / it.height : 1.5;
    a = Math.min(Math.max(a, 0.34), 4);
    cur.push({ item: it, aspect: a });
    aspectSum += a;
    if (aspectSum * H + GAP * (cur.length - 1) >= W) {
      const natural = (W - GAP * (cur.length - 1)) / aspectSum;
      const clamped = Math.min(Math.max(natural, H * 0.55), H * 1.3);
      commit(clamped, natural === clamped);
    }
  }
  if (cur.length && !hasMore.value) {
    commit(H, false);
  }
  return out;
});

const totalHeight = computed(() => {
  const r = rows.value;
  return r.length ? r[r.length - 1].top + r[r.length - 1].height : 0;
});

const visibleRows = computed(() => {
  const top = scrollTop.value;
  const bottom = top + viewportH.value;
  const overscan = 500;
  return rowsInView(rows.value, top - overscan, bottom + overscan);
});

function onScroll() {
  const el = scrollEl.value;
  if (!el) return;
  scrollTop.value = el.scrollTop;
  if (el.scrollTop + el.clientHeight > totalHeight.value - 1100) {
    void loadMore();
  }
}

async function maybeFill() {
  await nextTick();
  const el = scrollEl.value;
  if (!el) return;
  if (hasMore.value && totalHeight.value < el.clientHeight + 200) {
    void loadMore();
  }
}

watch(
  () => [items.value.length, totalHeight.value],
  () => void maybeFill(),
);

watch(hasMore, () => void maybeFill());

function onResize() {
  const el = scrollEl.value;
  if (!el) return;
  // KeepAlive 失活时节点脱离文档，尺寸会变成 0，忽略掉避免网格被压成单列
  const w = el.clientWidth;
  const h = el.clientHeight;
  if (w <= 0 || h <= 0) return;
  containerW.value = Math.max(200, w - PAD_X);
  viewportH.value = h;
}

onActivated(() => {
  onResize();
  if (scrollEl.value) scrollTop.value = scrollEl.value.scrollTop;
});

onMounted(async () => {
  onResize();
  ro = new ResizeObserver(() => onResize());
  if (scrollEl.value) ro.observe(scrollEl.value);
  await loadFirst();
  void maybeFill();
});

onBeforeUnmount(() => {
  ro?.disconnect();
  window.clearTimeout(searchTimer);
  window.clearTimeout(scanTimer);
});

const scanningRoot = computed(() => {
  for (const r of roots.value) {
    const s = library.scanning[r.id];
    if (s) return { name: r.name, done: s.done };
  }
  return null;
});

async function pickFolder() {
  const dir = await open({ directory: true, multiple: false, title: "选择图片文件夹" });
  if (typeof dir !== "string") return;
  try {
    const r = await library.addRoot("image", dir);
    toast(`已添加「${r.name}」，开始扫描`, "success");
  } catch (e) {
    toast(String(e), "error");
  }
}

function openViewer(item: Item, rect: DOMRect) {
  const idx = items.value.findIndex((i) => i.id === item.id);
  if (idx < 0) return;
  originRect.value = rect;
  viewerIndex.value = idx;
}

function closeViewer() {
  viewerIndex.value = null;
  originRect.value = null;
}

async function onViewerIndex(idx: number) {
  if (idx < 0) return;
  if (idx >= items.value.length) {
    if (hasMore.value) {
      await loadMore();
      if (idx < items.value.length) viewerIndex.value = idx;
    }
    return;
  }
  viewerIndex.value = idx;
}
</script>

<template>
  <div class="page">
    <header class="toolbar">
      <RootSelect v-model="rootFilter" :roots="roots" :total="total" @add="pickFolder" />
      <div class="spacer" />
      <div class="search-box">
        <Icon name="search" :size="15" />
        <input v-model="searchInput" placeholder="搜索文件名…" spellcheck="false" />
        <button v-if="searchInput" class="clear" @click="searchInput = ''">
          <Icon name="x" :size="11" />
        </button>
      </div>
      <SortSelect v-model="sort" :options="sortOptions" />
      <div class="zoom">
        <Icon name="image" :size="14" />
        <input v-model.number="rowHeight" type="range" min="140" max="320" step="4" :style="{ '--fill': zoomFill }" />
      </div>
    </header>

    <div class="content">
      <div ref="scrollEl" class="grid-scroll" @scroll.passive="onScroll">
        <div v-if="!items.length && (loading || !loadedOnce)" class="sk-grid">
          <div v-for="i in 18" :key="i" class="sk-card skeleton" />
        </div>

        <div v-if="items.length" class="grid-canvas" :style="{ height: totalHeight + 'px' }">
          <div
            v-for="row in visibleRows"
            :key="row.key"
            class="jrow"
            :style="{ top: row.top + 'px', height: row.height + 'px' }"
          >
            <div
              v-for="cell in row.cells"
              :key="cell.item.id"
              class="jcell"
              :style="{ width: cell.width + 'px' }"
            >
              <ImageCard :item="cell.item" :thumb="thumbUrl(cell.item)" @open="openViewer(cell.item, $event)" />
            </div>
          </div>
        </div>

        <div v-else-if="loadedOnce && !loading" class="empty-wrap">
          <EmptyState
            v-if="!roots.length"
            icon="image"
            title="还没有图片文件夹"
            desc="添加文件夹后自动扫描生成图库。"
            action-label="添加图片文件夹"
            @action="pickFolder"
          />
          <EmptyState
            v-else
            icon="search"
            title="没有找到图片"
            desc="换个关键词或根目录试试。"
          />
        </div>

        <div v-if="loading && items.length" class="load-more">
          <span class="spinner" />
        </div>
        <div v-if="!hasMore && items.length" class="end-hint">共 {{ total }} 张图片</div>
      </div>

      <div class="grid-fade" />

      <Transition name="scan">
        <div v-if="scanningRoot" class="scan-pill glass">
          <span class="spinner" />
          <span>正在扫描「{{ scanningRoot.name }}」… 已发现 {{ scanningRoot.done }} 项</span>
        </div>
      </Transition>
    </div>

    <ImageViewer
      v-if="viewerIndex !== null && items[viewerIndex]"
      :items="items"
      :index="viewerIndex"
      :total="total"
      :origin-rect="originRect"
      @update:index="onViewerIndex"
      @close="closeViewer"
    />
  </div>
</template>

<style scoped>
.page {
  position: relative;
  height: 100%;
  display: flex;
  flex-direction: column;
  min-height: 0;
}
.toolbar {
  flex: none;
  display: flex;
  align-items: center;
  gap: 10px;
  padding: 0 18px;
  height: 56px;
  border-bottom: 1px solid var(--line);
  background: var(--toolbar-bg);
  backdrop-filter: blur(18px);
  position: relative;
  z-index: 5;
}
.spacer {
  flex: 1;
}
.search-box {
  display: flex;
  align-items: center;
  gap: 6px;
  width: 196px;
  height: 32px;
  padding: 0 10px;
  border-radius: 10px;
  background: var(--surface-input);
  border: 1px solid var(--line);
  color: var(--text-3);
  transition: border-color var(--dur-2) var(--ease), box-shadow var(--dur-2) var(--ease), background var(--dur-2) var(--ease);
}
.search-box:focus-within {
  border-color: rgba(139, 140, 248, 0.6);
  box-shadow: 0 0 0 3px rgba(139, 92, 246, 0.14);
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
.zoom {
  display: flex;
  align-items: center;
  gap: 7px;
  color: var(--text-3);
  padding-left: 2px;
}
.zoom input {
  width: 86px;
}
.content {
  position: relative;
  flex: 1;
  min-height: 0;
}
.grid-scroll {
  position: absolute;
  inset: 0 4px 6px 0;
  overflow-y: auto;
  overflow-x: hidden;
  padding: 20px 18px 42px;
  scrollbar-gutter: stable;
}
.sk-grid {
  display: grid;
  grid-template-columns: repeat(auto-fill, minmax(280px, 1fr));
  gap: 10px;
}
.sk-card {
  aspect-ratio: 1.45;
  border-radius: 12px;
}
.grid-fade {
  position: absolute;
  left: 0;
  right: 14px;
  bottom: 6px;
  height: 30px;
  z-index: 4;
  pointer-events: none;
  background: linear-gradient(to top, var(--bg-0), transparent);
}
.grid-canvas {
  position: relative;
  width: 100%;
}
.jrow {
  position: absolute;
  left: 0;
  right: 0;
  display: flex;
  gap: 10px;
}
.jcell {
  height: 100%;
  flex: none;
  min-width: 0;
}
.empty-wrap {
  height: 100%;
  display: grid;
  place-items: center;
}
.load-more {
  display: flex;
  justify-content: center;
  padding: 18px;
}
.end-hint {
  text-align: center;
  color: var(--text-3);
  font-size: 12px;
  padding: 16px 0 6px;
  letter-spacing: 0.04em;
}
.scan-pill {
  position: absolute;
  right: 22px;
  bottom: 20px;
  z-index: 12;
  display: flex;
  align-items: center;
  gap: 9px;
  padding: 8px 15px 8px 12px;
  border-radius: 999px;
  font-size: 12.5px;
  color: var(--text-1);
  box-shadow: var(--shadow-1);
  pointer-events: none;
}
.scan-pill .spinner {
  width: 14px;
  height: 14px;
}
.scan-enter-active,
.scan-leave-active {
  transition: all var(--dur-3) var(--ease);
}
.scan-enter-from,
.scan-leave-to {
  opacity: 0;
  transform: translateY(10px);
}
</style>
