<script setup lang="ts">
import { computed, onMounted, onUnmounted, ref } from "vue";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import { api, initApi, onAppEvent, type CloseAction } from "./api";
import { useLibraryStore } from "./stores/library";
import { toast } from "./toast";
import TitleBar from "./components/TitleBar.vue";
import NavRail from "./components/NavRail.vue";
import Modal from "./components/Modal.vue";
import Toasts from "./components/Toasts.vue";
import ImagesPage from "./pages/ImagesPage.vue";
import VideosPage from "./pages/VideosPage.vue";
import SharePage from "./pages/SharePage.vue";
import TransferPage from './pages/TransferPage.vue';
import SettingsPage from "./pages/SettingsPage.vue";

type PageKey = "images" | "videos" | "share" | "transfer" | "settings";

const page = ref<PageKey>("images");
const library = useLibraryStore();
const pages = { images: ImagesPage, videos: VideosPage, share: SharePage, transfer: TransferPage, settings: SettingsPage };
const scanningCount = computed(() => Object.keys(library.scanning).length);

const closePrompt = ref(false);
const rememberClose = ref(true);
let unlistenClose: UnlistenFn | null = null;
let unlistenEvents: UnlistenFn | null = null;

async function chooseClose(action: CloseAction) {
  closePrompt.value = false;
  try {
    await api.closeWindow(action, rememberClose.value);
  } catch (e) {
    toast(String(e), "error");
  }
}

onMounted(async () => {
  try {
    const info = await initApi();
    library.info = info;
    library.defaultDepth = info.defaultDepth;
    await library.refreshRoots();
    if (!info.mpv) toast("未找到 mpv 播放器组件，视频功能不可用", "error");
  } catch (e) {
    toast("初始化失败：" + String(e), "error");
  }
  unlistenEvents = await onAppEvent((ev) => {
    if (ev.type === "scanProgress" && ev.rootId != null) {
      library.scanning = {
        ...library.scanning,
        [ev.rootId]: { done: ev.done ?? 0, scope: ev.scope ?? "image" },
      };
    } else if (ev.type === "scanFinished" && ev.rootId != null) {
      const next = { ...library.scanning };
      delete next[ev.rootId];
      library.scanning = next;
      void library.refreshRoots();
      library.scanTick++;
    } else if (ev.type === "videoProbed") {
      library.probeTick++;
    }
  });
  unlistenClose = await listen("close-requested", () => {
    rememberClose.value = true;
    closePrompt.value = true;
  });
});

onUnmounted(() => {
  unlistenEvents?.();
  unlistenClose?.();
});
</script>

<template>
  <div class="app-shell">
    <TitleBar />
    <div class="app-body">
      <NavRail v-model="page" :scanning-count="scanningCount" />
      <main class="page-host">
        <KeepAlive>
          <component :is="pages[page]" />
        </KeepAlive>
      </main>
    </div>
    <Toasts />

    <Modal v-if="closePrompt" title="关闭流光" :width="430" @close="closePrompt = false">
      <p class="close-text">关闭主窗口时，最小化到托盘后台运行，还是直接退出？</p>
      <div class="close-remember">
        <div>
          <div class="lbl-main">记住我的选择</div>
          <div class="lbl-sub">可在「设置 → 窗口」中修改</div>
        </div>
        <button class="switch" :class="{ on: rememberClose }" @click="rememberClose = !rememberClose" />
      </div>
      <template #footer>
        <button class="btn" @click="closePrompt = false">取消</button>
        <button class="btn btn-danger" @click="chooseClose('quit')">直接退出</button>
        <button class="btn btn-primary" @click="chooseClose('tray')">最小化到托盘</button>
      </template>
    </Modal>
  </div>
</template>

<style scoped>
.app-shell {
  height: 100%;
  display: flex;
  flex-direction: column;
  background: var(--shell-bg);
  overflow: hidden;
}
.app-body {
  flex: 1;
  min-height: 0;
  display: flex;
}
.page-host {
  flex: 1;
  min-width: 0;
  min-height: 0;
  position: relative;
  overflow: hidden;
}
.close-text {
  margin: 0;
  font-size: 13px;
  line-height: 1.75;
  color: var(--text-2);
}
.close-remember {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 14px;
}
.lbl-main {
  font-size: 13px;
  font-weight: 500;
}
.lbl-sub {
  font-size: 11.5px;
  color: var(--text-3);
  margin-top: 2px;
}
</style>
