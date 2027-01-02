<script setup lang="ts">
import { onBeforeUnmount, onMounted, ref } from "vue";
import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import type { ScreenshotConfig } from "./screenshotActions";
import Icon from "./components/Icon.vue";
const screenshotEnabled = ref(false);
let unlisten: UnlistenFn | undefined;
async function syncScreenshot() {
  screenshotEnabled.value = (await invoke<ScreenshotConfig>("screenshot_config")).enabled;
}

function syncTheme() {
  document.documentElement.dataset.theme =
    localStorage.getItem("lumo.theme") === "light" ? "light" : "dark";
}

function act(action: "show" | "quit") {
  void invoke("tray_action", { action });
}

function onKey(e: KeyboardEvent) {
  if (e.key === "Escape") void invoke("hide_tray_menu");
}

async function capture() {
  await invoke("hide_tray_menu");
  await invoke("screenshot_start");
}

onMounted(async () => {
  document.documentElement.classList.add("tray-window");
  syncTheme();
  window.addEventListener("storage", syncTheme);
  window.addEventListener("focus", syncTheme);
  window.addEventListener("keydown", onKey);
  unlisten = await listen<ScreenshotConfig>("screenshot-config-changed", e => { screenshotEnabled.value = e.payload.enabled; });
  await syncScreenshot();
});

onBeforeUnmount(() => {
  unlisten?.();
  window.removeEventListener("storage", syncTheme);
  window.removeEventListener("focus", syncTheme);
  window.removeEventListener("keydown", onKey);
});
</script>

<template>
  <div class="tray-pop">
    <div class="tray-menu">
      <button class="tray-item" @click="act('show')">
        <Icon name="monitor" :size="15" />
        <span>显示主窗口</span>
      </button>
      <div class="tray-sep" />
      <button class="tray-item" :disabled="!screenshotEnabled" :title="screenshotEnabled ? '截图' : '请先在设置中开启截图与贴图'" @click="capture">
        <Icon name="crop" :size="15" />
        <span>截图</span>
      </button>
      <div class="tray-sep" />
      <button class="tray-item danger" @click="act('quit')">
        <Icon name="power" :size="15" />
        <span>退出流光</span>
      </button>
    </div>
  </div>
</template>

<style scoped>
.tray-pop {
  position: fixed;
  inset: 0;
  padding: 8px;
}
.tray-menu {
  height: 100%;
  padding: 5px;
  border-radius: 13px;
  background: var(--menu-bg);
  border: 1px solid var(--line-strong);
  box-shadow: 0 8px 20px rgba(0, 0, 0, 0.32);
  display: flex;
  flex-direction: column;
  gap: 2px;
}
.tray-item {
  display: flex;
  align-items: center;
  gap: 9px;
  flex: 1;
  min-height: 0;
  width: 100%;
  padding: 0 10px;
  border-radius: 8px;
  font-size: 12.5px;
  color: var(--text-2);
  text-align: left;
  transition: background var(--dur-1) var(--ease), color var(--dur-1) var(--ease);
}
.tray-item svg {
  flex: none;
  color: var(--text-3);
  transition: color var(--dur-1) var(--ease);
}
.tray-item:hover,
.tray-item:focus-visible {
  background: var(--surface-hover);
  color: var(--text-1);
  outline: none;
}
.tray-item:hover svg {
  color: var(--text-2);
}
.tray-item.danger:hover {
  background: var(--danger-bg-hover);
  color: var(--danger-text);
}
.tray-item.danger:hover svg {
  color: var(--danger-text);
}
.tray-sep {
  flex: none;
  height: 1px;
  margin: 2px 6px;
  background: var(--line);
}
</style>
