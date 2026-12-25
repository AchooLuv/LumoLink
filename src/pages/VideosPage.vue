<script setup lang="ts">
import { computed, nextTick, onActivated, onBeforeUnmount, onMounted, ref, watch } from "vue";
import { open } from "@tauri-apps/plugin-dialog";
import { type Item } from "../api";
import { useChunkedQuery } from "../composables/useChunkedQuery";
import { useLibraryStore } from "../stores/library";
import { toast } from "../toast";
import EmptyState from "../components/EmptyState.vue";
import Icon from "../components/Icon.vue";
import VideoCard from "../components/VideoCard.vue";
import VideoPlayer from "../components/VideoPlayer.vue";
import SortSelect from "../components/SortSelect.vue";
import RootSelect from "../components/RootSelect.vue";

const sortOptions = [
  { value: "mtime", label: "最近修改" },
  { value: "taken", label: "拍摄时间" },
  { value: "name", label: "文件名" },
  { value: "size", label: "文件大小" },
];

interface VRow {
  key: string;
  top: number;
  height: number;
  items: Item[];
}

const GAP = 14;
const MIN_W = 300;
const PAD_X = 36;

const library = useLibraryStore();
const roots = computed(() => library.roots("video"));

const rootFilter = ref<"all" | number>("all");
const sort = ref("mtime");
const searchInput = ref("");
const search = ref("");

const rootIds = computed<number[] | null>(() =>
  rootFilter.value === "all" ? null : [rootFilter.value as number],
);

const { items, total, loading, loadedOnce, hasMore, loadFirst, loadMore, refreshLoaded } =
  useChunkedQuery("video", rootIds, sort, search);

const scrollEl = ref<HTMLElement | null>(null);
const containerW = ref(0);
const viewportH = ref(0);
const scrollTop = ref(0);
const hoverId = ref<number | null>(null);
const player = ref<{ item: Item; rect: DOMRect } | null>(null);

let hoverTimer = 0;
let searchTimer = 0;
let scanTimer = 0;
let probeTimer = 0;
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
  hoverId.value = null;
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

watch(
  () => library.probeTick,
  () => {
    window.clearTimeout(probeTimer);
    probeTimer = window.setTimeout(() => void refreshLoaded(), 520);
  },
);

const grid = computed(() => {
  const W = containerW.value;
  if (!W) return { cols: 1, cardW: 300, cardH: 169 };
  const cols = Math.max(1, Math.floor((W + GAP) / (MIN_W + GAP)));
  const cardW = (W - GAP * (cols - 1)) / cols;
  const cardH = Math.round((cardW * 9) / 16);
  return { cols, cardW, cardH };
});

const rows = computed<VRow[]>(() => {
  const { cols, cardH } = grid.value;
  const list = items.value;
  if (!list.length) return [];
  const out: VRow[] = [];
  for (let i = 0; i < list.length; i += cols) {
    const chunk = list.slice(i, i + cols);
    out.push({
      key: `${chunk[0].id}-${i}`,
      top: out.length * (cardH + GAP),
      height: cardH,
      items: chunk,
    });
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
  const overscan = 420;
  return rows.value.filter((r) => r.top + r.height >= top - overscan && r.top <= bottom + overscan);
});

function onScroll() {
  const el = scrollEl.value;
  if (!el) return;
  scrollTop.value = el.scrollTop;
  if (el.scrollTop + el.clientHeight > totalHeight.value - 900) {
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
  window.clearTimeout(hoverTimer);
  window.clearTimeout(searchTimer);
  window.clearTimeout(scanTimer);
  window.clearTimeout(probeTimer);
});

const scanningRoot = computed(() => {
  for (const r of roots.value) {
    const s = library.scanning[r.id];
    if (s) return { name: r.name, done: s.done };
  }
  return null;
});

function onHover(id: number | null) {
  window.clearTimeout(hoverTimer);
  if (id === null) {
    hoverId.value = null;
    return;
  }
  if (hoverId.value === id) return;
  hoverId.value = null;
  hoverTimer = window.setTimeout(() => {
    hoverId.value = id;
  }, 260);
}

async function pickFolder() {
  const dir = await open({ directory: true, multiple: false, title: "选择视频文件夹" });
  if (typeof dir !== "string") return;
  try {
    const r = await library.addRoot("video", dir);
    toast(`已添加「${r.name}」，开始扫描`, "success");
  } catch (e) {
    toast(String(e), "error");
  }
}

function openPlayer(rect: DOMRect, item: Item) {
  hoverId.value = null;
  player.value = { item, rect };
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
    </header>

    <div class="content">
      <div ref="scrollEl" class="grid-scroll" @scroll.passive="onScroll">
        <div
          v-if="!items.length && (loading || !loadedOnce)"
          class="sk-grid"
          :style="{ gridTemplateColumns: `repeat(${grid.cols}, minmax(0, 1fr))` }"
        >
          <div v-for="i in grid.cols * 3" :key="i" class="sk-card skeleton" :style="{ height: grid.cardH + 'px' }" />
        </div>

        <div v-if="items.length" class="grid-canvas" :style="{ height: totalHeight + 'px' }">
          <div
            v-for="row in visibleRows"
            :key="row.key"
            class="vrow"
            :style="{ top: row.top + 'px', height: row.height + 'px' }"
          >
            <div
              v-for="it in row.items"
              :key="it.id"
              class="vcell"
              :style="{ width: grid.cardW + 'px' }"
            >
              <VideoCard :item="it" :active-preview="hoverId" @hover="onHover" @open="openPlayer" />
            </div>
          </div>
        </div>

        <div v-else-if="loadedOnce && !loading" class="empty-wrap">
          <EmptyState
            v-if="!roots.length"
            icon="film"
            title="还没有视频文件夹"
            desc="添加文件夹后自动生成封面与预览。"
            action-label="添加视频文件夹"
            @action="pickFolder"
          />
          <EmptyState
            v-else
            icon="search"
            title="没有找到视频"
            desc="换个关键词或根目录试试。"
          />
        </div>

        <div v-if="loading && items.length" class="load-more"><span class="spinner" /></div>
        <div v-if="!hasMore && items.length" class="end-hint">共 {{ total }} 个视频</div>
      </div>

      <div class="grid-fade" />

      <Transition name="scan">
        <div v-if="scanningRoot" class="scan-pill glass">
          <span class="spinner" />
          <span>正在扫描「{{ scanningRoot.name }}」… 已发现 {{ scanningRoot.done }} 项</span>
        </div>
      </Transition>
    </div>

    <VideoPlayer
      v-if="player"
      :item="player.item"
      :origin-rect="player.rect"
      :root-ids="rootIds"
      :sort="sort"
      :search="search"
      @close="player = null"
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
  gap: 14px;
}
.sk-card {
  border-radius: 14px;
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
.vrow {
  position: absolute;
  left: 0;
  right: 0;
  display: flex;
  gap: 14px;
}
.vcell {
  height: 100%;
  flex: none;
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
