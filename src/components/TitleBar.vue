<script setup lang="ts">
import { onMounted, onUnmounted, ref } from "vue";
import { getCurrentWindow } from "@tauri-apps/api/window";
import Icon from "./Icon.vue";
import { theme } from "../theme";

const win = getCurrentWindow();
const maximized = ref(false);
let unlisten: (() => void) | null = null;

async function sync() {
  try {
    maximized.value = await win.isMaximized();
  } catch {
    /* window may be closing */
  }
}

onMounted(async () => {
  await sync();
  unlisten = await win.onResized(() => {
    void sync();
  });
});
onUnmounted(() => unlisten?.());

async function toggleMax() {
  await win.toggleMaximize();
  await sync();
}
</script>

<template>
  <header class="titlebar">
    <div class="brand" data-tauri-drag-region>
      <img
        :src="theme === 'light' ? '/logo-light.png' : '/logo-dark.png'"
        class="logo"
        :class="theme"
        alt=""
        draggable="false"
      />
      <div class="brand-text" data-tauri-drag-region>
        <span class="name">流光</span>
        <span class="sub">LumoLink</span>
      </div>
    </div>
    <div class="drag-fill" data-tauri-drag-region></div>
    <div class="win-controls">
      <button class="wc" @click="win.minimize()">
        <Icon name="minimize" :size="15" />
      </button>
      <button class="wc" @click="toggleMax">
        <Icon :name="maximized ? 'restore' : 'maximize'" :size="14" />
      </button>
      <button class="wc close" @click="win.close()">
        <Icon name="x" :size="16" />
      </button>
    </div>
  </header>
</template>

<style scoped>
.titlebar {
  height: 38px;
  flex: none;
  display: flex;
  align-items: center;
  background: var(--titlebar-bg);
  border-bottom: 1px solid var(--line);
  position: relative;
  z-index: 30;
}
.brand {
  display: flex;
  align-items: center;
  gap: 9px;
  padding-left: 14px;
  height: 100%;
}
.logo {
  width: 20px;
  height: 20px;
  border-radius: 6px;
  box-shadow: 0 0 14px rgba(139, 92, 246, 0.45);
  transition: box-shadow var(--dur-2) var(--ease);
}
.logo.light {
  box-shadow: 0 3px 10px rgba(99, 102, 241, 0.28);
}
.brand-text {
  display: flex;
  align-items: baseline;
  gap: 7px;
  height: 100%;
  padding-top: 10px;
}
.name {
  font-size: 13.5px;
  font-weight: 700;
  letter-spacing: 0.08em;
  background: var(--grad);
  -webkit-background-clip: text;
  background-clip: text;
  color: transparent;
}
.sub {
  font-size: 11.5px;
  color: var(--text-3);
  letter-spacing: 0.06em;
  font-weight: 500;
}
.drag-fill {
  flex: 1;
  height: 100%;
}
.win-controls {
  display: flex;
  height: 100%;
}
.wc {
  width: 46px;
  height: 100%;
  display: grid;
  place-items: center;
  color: var(--text-2);
  transition: background var(--dur-2) var(--ease), color var(--dur-2) var(--ease);
}
.wc:hover {
  background: var(--surface-hover);
  color: var(--text-1);
}
.wc.close:hover {
  background: #e5484d;
  color: #fff;
}
</style>
