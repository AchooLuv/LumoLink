<script setup lang="ts">
import { computed, onActivated, onMounted, onUnmounted, ref, watch } from "vue";
import { open } from "@tauri-apps/plugin-dialog";
import { api, formatBytes, type CloseAction, type Root, type Scope, type UpdateInfo } from "../api";
import { useLibraryStore } from "../stores/library";
import { copyText, toast } from "../toast";
import Icon from "../components/Icon.vue";
import Modal from "../components/Modal.vue";
import SortSelect from "../components/SortSelect.vue";

const library = useLibraryStore();

const depths = [1, 2, 3, 4, 5, 6, 7, 8, 9, 10];
const depthOptions = depths.map((d) => ({ value: String(d), label: `${d} 层` }));
const closeOptions = [
  { value: "ask", label: "每次询问" },
  { value: "tray", label: "最小化到托盘" },
  { value: "quit", label: "直接退出" },
];
const defaultDepth = ref(library.defaultDepth || 5);
const cacheBytes = ref(0);
const cacheFiles = ref(0);
const cacheBusy = ref(false);
const removeTarget = ref<Root | null>(null);
const removing = ref(false);
const clearConfirm = ref(false);

const info = computed(() => library.info);
const updateInfo = ref<UpdateInfo | null>(null);
const updateBusy = ref(false);
const closeAction = ref<CloseAction>("ask");
const autostart = ref(false);
const autostartBusy = ref(false);

async function loadAutostart() {
  try {
    autostart.value = await api.getAutostart();
  } catch {
    /* ignore */
  }
}

async function toggleAutostart() {
  if (autostartBusy.value) return;
  autostartBusy.value = true;
  const next = !autostart.value;
  try {
    autostart.value = await api.setAutostart(next);
    toast(next ? "已开启开机自启" : "已关闭开机自启", "success");
  } catch (e) {
    toast(String(e), "error");
  } finally {
    autostartBusy.value = false;
  }
}

async function loadCloseAction() {
  try {
    closeAction.value = await api.getCloseAction();
  } catch {
    /* ignore */
  }
}

async function changeCloseAction() {
  try {
    closeAction.value = await api.setCloseAction(closeAction.value);
    toast("关闭行为已更新", "success");
  } catch (e) {
    toast(String(e), "error");
  }
}

function pickCloseAction(v: string) {
  closeAction.value = v as CloseAction;
  void changeCloseAction();
}

function pickDepth(root: Root, v: string) {
  void changeDepth(root, Number(v));
}

function pickDefaultDepth(v: string) {
  defaultDepth.value = Number(v);
  void changeDefaultDepth();
}

const ffmpegLabel = computed(() => {
  if (!info.value?.ffmpeg) return "未找到（视频功能不可用）";
  const raw = info.value.ffmpegVersion || "";
  const token = raw.match(/ffmpeg version\s+(\S+)/i)?.[1] ?? "";
  const short = token.match(/^[Nn]-\d+/)?.[0] ?? token.match(/^\d+(?:\.\d+)+/)?.[0] ?? "";
  return short ? `已就绪 · ${short}` : "已就绪";
});

async function checkUpdate() {
  if (updateBusy.value) return;
  updateBusy.value = true;
  try {
    const res = await api.checkUpdate();
    updateInfo.value = res;
    if (res.hasUpdate) toast(`发现新版本 v${res.latest}`, "success");
    else toast(`已是最新版本 v${res.current}`, "success");
  } catch (e) {
    toast(String(e), "error");
  } finally {
    updateBusy.value = false;
  }
}

function openRelease() {
  if (updateInfo.value?.url) void api.openUrl(updateInfo.value.url);
}

const sections: { scope: Scope; title: string; icon: string; desc: string }[] = [
  { scope: "image", title: "图片库", icon: "image", desc: "仅扫描图片，含 RAW（NEF / CR2 / ARW 等）" },
  { scope: "video", title: "视频库", icon: "film", desc: "仅扫描视频，支持封面与预览播放" },
];

async function refreshCache() {
  try {
    const s = await api.cacheStats();
    cacheBytes.value = s.bytes;
    cacheFiles.value = s.files;
  } catch {
    /* ignore */
  }
}

let scanTimer = 0;
watch(
  () => library.scanTick,
  () => {
    window.clearTimeout(scanTimer);
    scanTimer = window.setTimeout(() => {
      void library.refreshRoots();
      void refreshCache();
    }, 600);
  },
);

watch(
  () => library.defaultDepth,
  (v) => {
    defaultDepth.value = v;
  },
);

onMounted(async () => {
  await library.refreshRoots();
  void refreshCache();
  void loadCloseAction();
  void loadAutostart();
  window.addEventListener("focus", onWindowFocus);
});

onUnmounted(() => window.removeEventListener("focus", onWindowFocus));

function onWindowFocus() {
  void loadCloseAction();
  void loadAutostart();
}

onActivated(() => {
  void loadCloseAction();
  void loadAutostart();
});

async function pickFolder(scope: Scope) {
  const dir = await open({
    directory: true,
    multiple: false,
    title: scope === "image" ? "选择图片文件夹" : "选择视频文件夹",
  });
  if (typeof dir !== "string") return;
  try {
    const r = await library.addRoot(scope, dir);
    toast(`已添加「${r.name}」，开始扫描`, "success");
  } catch (e) {
    toast(String(e), "error");
  }
}

async function changeDepth(root: Root, depth: number) {
  if (depth === root.maxDepth) return;
  try {
    await library.updateDepth(root.id, depth);
    toast(`「${root.name}」深度已设为 ${depth} 层，重新扫描中`, "success");
  } catch (e) {
    toast(String(e), "error");
  }
}

async function rescan(root: Root) {
  try {
    await library.rescanRoot(root.id);
    toast(`正在重新扫描「${root.name}」`);
  } catch (e) {
    toast(String(e), "error");
  }
}

async function confirmRemove() {
  if (!removeTarget.value || removing.value) return;
  removing.value = true;
  try {
    await library.removeRoot(removeTarget.value.id);
    toast(`已移除「${removeTarget.value.name}」`, "success");
    removeTarget.value = null;
    void refreshCache();
  } catch (e) {
    toast(String(e), "error");
  } finally {
    removing.value = false;
  }
}

async function changeDefaultDepth() {
  try {
    library.defaultDepth = await api.setDefaultDepth(defaultDepth.value);
    toast(`新文件夹默认深度 ${library.defaultDepth} 层`, "success");
  } catch (e) {
    toast(String(e), "error");
  }
}

async function doClearCache() {
  if (cacheBusy.value) return;
  cacheBusy.value = true;
  try {
    const freed = await api.clearCache();
    clearConfirm.value = false;
    await refreshCache();
    toast(`已清理缓存，释放 ${formatBytes(freed)}`, "success");
  } catch (e) {
    toast(String(e), "error");
  } finally {
    cacheBusy.value = false;
  }
}
</script>

<template>
  <div class="page-scroll">
    <div class="wrap">
      <header class="pg-head">
        <h1>设置</h1>
        <p>管理媒体库、缓存与运行设置</p>
      </header>

      <div class="lib-grid">
        <section v-for="sec in sections" :key="sec.scope" class="card">
          <header class="card-head">
            <div class="head-left">
              <div class="head-ic"><Icon :name="sec.icon" :size="18" /></div>
              <div>
                <h3>{{ sec.title }} <span class="cnt num">{{ library.roots(sec.scope).length }}</span></h3>
                <p>{{ sec.desc }}</p>
              </div>
            </div>
            <button class="btn btn-sm btn-primary" @click="pickFolder(sec.scope)">
              <Icon name="plus" :size="14" /> 添加文件夹
            </button>
          </header>

          <div v-if="!library.roots(sec.scope).length" class="empty">
            <Icon name="folder" :size="22" />
            <span>还没有{{ sec.title }}文件夹</span>
          </div>
          <div v-else class="root-list">
            <div v-for="r in library.roots(sec.scope)" :key="r.id" class="root-item">
              <div class="root-color" :style="{ background: r.color, boxShadow: `0 0 12px ${r.color}66` }" />
              <div class="root-main">
                <div class="root-top">
                  <span class="root-name">{{ r.name }}</span>
                  <span class="root-count num">{{ r.count }} 项</span>
                </div>
                <div class="root-path">{{ r.path }}</div>
              </div>
              <div class="root-depth">
                <span class="lbl">深度</span>
                <SortSelect
                  :model-value="String(r.maxDepth)"
                  :options="depthOptions"
                  icon=""
                  class="depth-sel"
                  @update:model-value="(v) => pickDepth(r, v)"
                />
              </div>
              <button class="icon-btn" @click="api.openInExplorer(r.path)">
                <Icon name="external" :size="16" />
              </button>
              <button class="icon-btn" @click="rescan(r)">
                <Icon name="refresh" :size="16" />
              </button>
              <button class="icon-btn danger" @click="removeTarget = r">
                <Icon name="trash" :size="16" />
              </button>
            </div>
          </div>
        </section>
      </div>

      <div class="two-col">
        <section class="card">
          <header class="card-head">
            <div class="head-left">
              <div class="head-ic"><Icon name="folder" :size="18" /></div>
              <div>
                <h3>扫描规则</h3>
                <p>仅对新添加的文件夹生效</p>
              </div>
            </div>
          </header>
          <div class="setting-row">
            <div>
              <div class="row-title">默认递归深度</div>
              <div class="row-sub">根目录为第 0 层，最多向下 {{ defaultDepth }} 层。</div>
            </div>
            <SortSelect
              :model-value="String(defaultDepth)"
              :options="depthOptions"
              icon=""
              @update:model-value="pickDefaultDepth"
            />
          </div>
          <div class="setting-row">
            <div>
              <div class="row-title">自动跳过</div>
              <div class="row-sub">跳过隐藏/系统文件及 .git、node_modules 等目录。</div>
            </div>
          </div>
        </section>

        <section class="card">
          <header class="card-head">
            <div class="head-left">
              <div class="head-ic"><Icon name="hard-drive" :size="18" /></div>
              <div>
                <h3>缓存</h3>
                <p>缩略图、代理图、视频封面与预览片段</p>
              </div>
            </div>
            <button class="btn btn-sm btn-danger" :disabled="cacheBusy || cacheBytes === 0" @click="clearConfirm = true">
              <Icon name="trash" :size="14" /> 清空缓存
            </button>
          </header>
          <div class="stat-row">
            <div class="stat">
              <div class="stat-val num">{{ formatBytes(cacheBytes) }}</div>
              <div class="stat-lbl">已占用</div>
            </div>
            <div class="stat">
              <div class="stat-val num">{{ cacheFiles }}</div>
              <div class="stat-lbl">缓存文件</div>
            </div>
            <div class="stat">
              <div class="stat-val num">2 GB</div>
              <div class="stat-lbl">自动清理上限</div>
            </div>
          </div>
          <div class="path-line">
            <span class="k">目录</span>
            <span class="v">{{ info?.cacheDir }}</span>
            <button class="icon-btn" @click="copyText(info?.cacheDir || '')">
              <Icon name="copy" :size="14" />
            </button>
          </div>
        </section>
      </div>

      <div class="two-col">
        <section class="card">
          <header class="card-head">
            <div class="head-left">
              <div class="head-ic"><Icon name="monitor" :size="18" /></div>
              <div>
                <h3>窗口</h3>
                <p>点击关闭按钮时的行为</p>
              </div>
            </div>
          </header>
          <div class="setting-row">
            <div>
              <div class="row-title">关闭主窗口时</div>
              <div class="row-sub">最小化到托盘后可从托盘图标重新打开。</div>
            </div>
            <SortSelect
              :model-value="closeAction"
              :options="closeOptions"
              icon=""
              @update:model-value="pickCloseAction"
            />
          </div>
        </section>

        <section class="card">
          <header class="card-head">
            <div class="head-left">
              <div class="head-ic"><Icon name="power" :size="18" /></div>
              <div>
                <h3>启动</h3>
                <p>开机后的运行方式</p>
              </div>
            </div>
          </header>
          <div class="setting-row">
            <div>
              <div class="row-title">开机自启</div>
              <div class="row-sub">登录 Windows 后自动在托盘后台运行，不弹出主窗口。</div>
            </div>
            <button
              class="switch"
              :class="{ on: autostart }"
              :disabled="autostartBusy"
              role="switch"
              :aria-checked="autostart"
              @click="toggleAutostart"
            />
          </div>
        </section>
      </div>

      <section class="card">
        <header class="card-head">
          <div class="head-left">
            <div class="head-ic"><Icon name="info" :size="18" /></div>
            <div>
              <h3>运行环境</h3>
              <p>版本、依赖与数据目录</p>
            </div>
          </div>
        </header>
        <div class="env-grid">
          <div class="env-item">
            <span class="k">版本</span>
            <span class="v ver-cell">
              <button class="ver-btn" :disabled="updateBusy" @click="checkUpdate">
                <span class="num">v{{ info?.version || "0.1.0" }}</span>
                <span v-if="updateBusy" class="spinner" />
                <Icon v-else name="refresh" :size="13" />
              </button>
              <button v-if="updateInfo?.hasUpdate" class="btn btn-sm btn-primary" @click="openRelease">
                <Icon name="download" :size="13" /> 更新到 v{{ updateInfo.latest }}
              </button>
              <span v-else-if="updateInfo" class="ver-ok">已是最新</span>
            </span>
          </div>
          <div class="env-item">
            <span class="k">FFmpeg</span>
            <span class="v" :class="{ bad: info && !info.ffmpeg }">{{ ffmpegLabel }}</span>
          </div>
          <div class="env-item">
            <span class="k">数据目录</span>
            <span class="v path">{{ info?.dataDir }}</span>
            <button class="icon-btn" @click="copyText(info?.dataDir || '')">
              <Icon name="copy" :size="14" />
            </button>
          </div>
          <div class="env-item">
            <span class="k">本地媒体服务</span>
            <span class="v num">127.0.0.1:{{ info?.httpPort }}（仅本机）</span>
          </div>
        </div>
      </section>
    </div>

    <Modal v-if="removeTarget" title="移除文件夹" :width="420" @close="removeTarget = null">
      <p class="confirm-text">
        从{{ removeTarget.scope === "image" ? "图片库" : "视频库" }}移除 <b>{{ removeTarget.name }}</b>？<br />
        仅删除索引与缓存记录，<b>不会删除磁盘文件</b>。
      </p>
      <template #footer>
        <button class="btn" @click="removeTarget = null">取消</button>
        <button class="btn btn-danger" :disabled="removing" @click="confirmRemove">移除</button>
      </template>
    </Modal>

    <Modal v-if="clearConfirm" title="清空缓存" :width="400" @close="clearConfirm = false">
      <p class="confirm-text">
        删除全部缓存（{{ formatBytes(cacheBytes) }}）？之后浏览时会按需重新生成，不影响原始文件。
      </p>
      <template #footer>
        <button class="btn" @click="clearConfirm = false">取消</button>
        <button class="btn btn-danger" :disabled="cacheBusy" @click="doClearCache">清空</button>
      </template>
    </Modal>
  </div>
</template>

<style scoped>
.page-scroll {
  height: 100%;
  overflow-y: auto;
  padding: 28px 30px 48px;
}
.wrap {
  max-width: 1080px;
  margin: 0 auto;
  display: flex;
  flex-direction: column;
  gap: 16px;
}
.pg-head h1 {
  margin: 0 0 6px;
  font-size: 24px;
  font-weight: 700;
}
.pg-head p {
  margin: 0;
  color: var(--text-2);
  font-size: 13px;
}
.lib-grid {
  display: grid;
  grid-template-columns: 1fr 1fr;
  gap: 16px;
  align-items: start;
}
.two-col {
  display: grid;
  grid-template-columns: 1fr 1fr;
  gap: 16px;
  align-items: stretch;
}
@media (max-width: 980px) {
  .lib-grid,
  .two-col {
    grid-template-columns: 1fr;
  }
}
.card {
  border-radius: 20px;
  background: var(--surface-card);
  border: 1px solid var(--line);
  padding: 18px 18px 16px;
  backdrop-filter: blur(20px);
}
.card-head {
  display: flex;
  align-items: flex-start;
  justify-content: space-between;
  gap: 12px;
  margin-bottom: 14px;
}
.head-left {
  display: flex;
  gap: 11px;
  min-width: 0;
}
.head-ic {
  width: 36px;
  height: 36px;
  flex: none;
  border-radius: 11px;
  display: grid;
  place-items: center;
  color: var(--accent-1);
  background: var(--tag-read-bg);
  border: 1px solid var(--tag-read-border);
}
.card-head h3 {
  margin: 1px 0 3px;
  font-size: 15px;
  font-weight: 650;
  display: flex;
  align-items: center;
  gap: 7px;
}
.cnt {
  font-size: 11px;
  font-weight: 600;
  color: var(--text-2);
  background: var(--surface-strong);
  border-radius: 999px;
  padding: 1px 7px;
}
.card-head p {
  margin: 0;
  font-size: 12px;
  color: var(--text-3);
  line-height: 1.55;
}
.empty {
  display: flex;
  flex-direction: column;
  align-items: center;
  gap: 8px;
  padding: 26px 10px;
  color: var(--text-3);
  font-size: 12.5px;
}
.root-list {
  display: flex;
  flex-direction: column;
  gap: 6px;
}
.root-item {
  display: flex;
  align-items: center;
  gap: 8px;
  padding: 9px 8px 9px 12px;
  border-radius: 14px;
  background: var(--surface-tile);
  border: 1px solid transparent;
  transition: background var(--dur-2) var(--ease), border-color var(--dur-2) var(--ease);
}
.root-item:hover {
  background: var(--surface-tile-hover);
  border-color: var(--line);
}
.root-color {
  width: 4px;
  height: 30px;
  border-radius: 4px;
  flex: none;
}
.root-main {
  flex: 1;
  min-width: 0;
}
.root-top {
  display: flex;
  align-items: baseline;
  gap: 8px;
}
.root-name {
  font-size: 13px;
  font-weight: 600;
  white-space: nowrap;
  overflow: hidden;
  text-overflow: ellipsis;
}
.root-count {
  flex: none;
  font-size: 11px;
  color: var(--text-3);
}
.root-path {
  font-size: 11.5px;
  color: var(--text-3);
  white-space: nowrap;
  overflow: hidden;
  text-overflow: ellipsis;
  margin-top: 1px;
}
.root-depth {
  display: flex;
  align-items: center;
  gap: 5px;
  flex: none;
}
.root-depth .lbl {
  font-size: 11px;
  color: var(--text-3);
}
.depth-sel :deep(.sort-btn) {
  height: 28px;
  padding: 0 7px 0 9px;
  font-size: 12px;
  border-radius: 8px;
  gap: 5px;
}
.icon-btn {
  width: 30px;
  height: 30px;
  flex: none;
}
.icon-btn.danger:hover {
  color: var(--danger-text);
  background: var(--danger-bg-hover);
}
.setting-row {
  display: flex;
  align-items: flex-start;
  justify-content: space-between;
  gap: 16px;
  padding: 12px 0;
  border-top: 1px solid var(--line);
}
.setting-row:first-of-type {
  border-top: none;
  padding-top: 2px;
}
.setting-row:last-child {
  padding-bottom: 2px;
}
.row-title {
  font-size: 13px;
  font-weight: 550;
  margin-bottom: 3px;
}
.row-sub {
  font-size: 12px;
  color: var(--text-3);
  line-height: 1.65;
}
.setting-row .sort-select {
  margin-top: 2px;
}
.stat-row {
  display: flex;
  gap: 10px;
  margin-bottom: 12px;
}
.stat {
  flex: 1;
  padding: 11px 12px;
  border-radius: 13px;
  background: var(--surface-tile);
  border: 1px solid var(--line);
}
.stat-val {
  font-size: 16px;
  font-weight: 650;
  letter-spacing: 0.01em;
}
.stat-lbl {
  font-size: 11px;
  color: var(--text-3);
  margin-top: 2px;
}
.path-line {
  display: flex;
  align-items: center;
  gap: 8px;
  padding: 8px 8px 8px 12px;
  border-radius: 11px;
  background: var(--surface-tile);
  border: 1px solid var(--line);
}
.path-line .k {
  flex: none;
  font-size: 11.5px;
  color: var(--text-3);
}
.path-line .v {
  flex: 1;
  min-width: 0;
  font-size: 11.5px;
  color: var(--text-2);
  white-space: nowrap;
  overflow: hidden;
  text-overflow: ellipsis;
  font-family: var(--mono);
  user-select: text;
}
.env-grid {
  display: grid;
  grid-template-columns: 1fr 1fr;
  gap: 8px 22px;
}
@media (max-width: 860px) {
  .env-grid {
    grid-template-columns: 1fr;
  }
}
.env-item {
  display: flex;
  align-items: center;
  gap: 10px;
  padding: 8px 0;
  border-bottom: 1px dashed var(--line);
  font-size: 12.5px;
  min-width: 0;
}
.env-item .k {
  flex: none;
  min-width: 86px;
  color: var(--text-3);
}
.env-item .v {
  flex: 1;
  min-width: 0;
  color: var(--text-1);
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
  user-select: text;
}
.env-item .v.path {
  font-family: var(--mono);
  font-size: 11.5px;
}
.env-item .v.bad {
  color: var(--warn-text);
}
.ver-cell {
  display: flex;
  align-items: center;
  gap: 8px;
  overflow: visible;
}
.ver-btn {
  display: inline-flex;
  align-items: center;
  gap: 6px;
  height: 26px;
  padding: 0 9px;
  border-radius: 8px;
  background: var(--surface-tile);
  border: 1px solid var(--line);
  color: var(--text-1);
  font-size: 12.5px;
  font-weight: 600;
  transition:
    background var(--dur-2) var(--ease),
    border-color var(--dur-2) var(--ease),
    color var(--dur-2) var(--ease);
}
.ver-btn:hover {
  background: var(--surface-tile-hover);
  border-color: var(--line-strong);
  color: var(--accent-1);
}
.ver-btn:disabled {
  opacity: 0.6;
  pointer-events: none;
}
.ver-btn .spinner {
  width: 12px;
  height: 12px;
  border-width: 1.5px;
}
.ver-ok {
  font-size: 11.5px;
  color: var(--text-3);
}
.confirm-text {
  margin: 0;
  font-size: 13px;
  line-height: 1.75;
  color: var(--text-2);
}
.confirm-text b {
  color: var(--text-1);
}
</style>
