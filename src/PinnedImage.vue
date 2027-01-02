<script setup lang="ts">
import { onBeforeUnmount, onMounted, ref } from "vue";
import { invoke } from "@tauri-apps/api/core";
import {
  getCurrentWindow,
  PhysicalPosition,
  PhysicalSize,
} from "@tauri-apps/api/window";
import Icon from "./components/Icon.vue";
import { saveScreenshot } from "./screenshotActions";
const win = getCurrentWindow();
const data = ref<{ image: string; width: number; height: number } | null>(null),
  menu = ref(false),
  top = ref(true),
  opacity = ref(100),
  error = ref("");
let original = { width: 0, height: 0 };
async function run(action: "copy" | "save" | "reset" | "close" | "top") {
  try {
    error.value = "";
    if (action === "close") await win.close();
    else if (action === "copy")
      await invoke("screenshot_copy", { data: data.value!.image });
    else if (action === "save") await saveScreenshot(data.value!.image);
    else if (action === "reset")
      await win.setSize(new PhysicalSize(original.width, original.height));
    else {
      top.value = !top.value;
      await settings();
    }
    if (action !== "top") menu.value = false;
  } catch (e) {
    error.value = String(e);
  }
}
async function settings() {
  try {
    await invoke("screenshot_pin_settings", {
      settings: { top: top.value, opacity: opacity.value / 100 },
    });
  } catch (e) {
    error.value = String(e);
  }
}
async function wheel(e: WheelEvent) {
  e.preventDefault();
  const size = await win.innerSize(),
    position = await win.outerPosition();
  const factor = e.deltaY < 0 ? 1.08 : 1 / 1.08;
  const w = Math.max(
      80,
      Math.min(data.value!.width * 4, Math.round(size.width * factor)),
    ),
    h = Math.max(60, Math.round((w * data.value!.height) / data.value!.width));
  await win.setSize(new PhysicalSize(w, h));
  await win.setPosition(
    new PhysicalPosition(
      position.x + (size.width - w) / 2,
      position.y + (size.height - h) / 2,
    ),
  );
}
function key(e: KeyboardEvent) {
  if (e.key === "Escape") void run("close");
  else if (e.key === "1") void run("reset");
  else if (e.ctrlKey && e.key.toLowerCase() === "c") {
    e.preventDefault();
    void run("copy");
  } else if (e.ctrlKey && e.key.toLowerCase() === "s") {
    e.preventDefault();
    void run("save");
  }
}
onMounted(async () => {
  data.value = await invoke("screenshot_pin_data");
  const img = new Image();
  img.src = "data:image/png;base64," + data.value!.image;
  await img.decode();
  original = { width: data.value!.width, height: data.value!.height };
  await invoke("screenshot_ready");
  window.addEventListener("keydown", key);
});
onBeforeUnmount(() => window.removeEventListener("keydown", key));
</script>
<template>
  <div
    class="pin-window"
    @contextmenu.prevent="menu = !menu"
    @wheel="wheel"
    @pointerdown="
      if (
        $event.button === 0 &&
        ($event.target as HTMLElement).closest('img')
      ) {
        menu = false;
        void win.startDragging();
      }
    "
  >
    <img
      v-if="data"
      :src="'data:image/png;base64,' + data.image"
      alt="桌面贴图"
      draggable="false"
    />
    <div class="pin-tools">
      <button title="置顶" :class="{ active: top }" @click="run('top')">
        <Icon name="pin" /></button
      ><button title="复制 Ctrl + C" @click="run('copy')">
        <Icon name="copy" /></button
      ><button title="保存 Ctrl + S" @click="run('save')">
        <Icon name="download" /></button
      ><button title="恢复大小 1" @click="run('reset')">
        <Icon name="refresh" /></button
      ><button title="更多" @click="menu = !menu"><Icon name="more" /></button
      ><button title="关闭 Esc" @click="run('close')"><Icon name="x" /></button>
    </div>
    <div v-if="menu" class="pin-menu">
      <button @click="run('top')">
        保持置顶 <Icon v-if="top" name="check" :size="14" /></button
      ><button @click="run('reset')">恢复原始大小 <small>1</small></button
      ><button @click="run('copy')">复制图片 <small>Ctrl + C</small></button
      ><button @click="run('save')">另存为… <small>Ctrl + S</small></button
      ><label
        >透明度 {{ opacity }}%
        <input
          v-model.number="opacity"
          type="range"
          min="20"
          max="100"
          step="1"
          @input="settings" /></label
      ><button @click="run('close')">关闭贴图 <small>Esc</small></button>
    </div>
    <div v-if="error" class="pin-error" role="alert">{{ error }}</div>
  </div>
</template>
<style scoped>
.pin-window {
  position: fixed;
  inset: 0;
  background: #07080c;
  overflow: hidden;
  user-select: none;
}
.pin-window > img {
  width: 100%;
  height: 100%;
  object-fit: contain;
  display: block;
  cursor: grab;
}
.pin-tools {
  position: absolute;
  top: 6px;
  right: 6px;
  display: flex;
  gap: 2px;
  padding: 4px;
  border: 1px solid var(--line-strong);
  border-radius: 10px;
  background: var(--menu-bg);
  opacity: 0;
  transition: opacity 150ms;
}
.pin-window:hover .pin-tools,
.pin-window:focus-within .pin-tools {
  opacity: 1;
}
.pin-tools button {
  width: 29px;
  height: 29px;
  border-radius: 7px;
  display: grid;
  place-items: center;
  color: var(--text-1);
}
.pin-tools button:hover {
  background: var(--surface-hover);
}
.pin-tools button.active {
  color: var(--accent-1);
}
.pin-menu {
  position: absolute;
  right: 8px;
  top: 49px;
  max-height: calc(100% - 57px);
  overflow-y: auto;
  width: 186px;
  padding: 6px;
  border: 1px solid var(--line-strong);
  border-radius: 12px;
  background: var(--menu-bg);
  box-shadow: var(--shadow-1);
}
.pin-menu > button {
  display: flex;
  align-items: center;
  justify-content: space-between;
  width: 100%;
  padding: 8px;
  border-radius: 6px;
  font-size: 12px;
  color: var(--text-1);
}
.pin-menu > button:hover {
  background: var(--surface-hover);
}
.pin-menu small {
  color: var(--text-3);
  font-size: 10px;
}
.pin-menu label {
  display: flex;
  flex-wrap: wrap;
  gap: 8px;
  padding: 8px;
  font-size: 11px;
  color: var(--text-2);
}
.pin-menu input {
  width: 100%;
}
.pin-error {
  position: absolute;
  bottom: 8px;
  left: 8px;
  right: 8px;
  color: var(--danger-text);
  background: var(--menu-bg);
  border-radius: 8px;
  padding: 8px;
  font-size: 12px;
}
@media (max-width: 240px) {
  .pin-tools {
    left: 3px;
    right: 3px;
    justify-content: center;
    flex-wrap: wrap;
  }
  .pin-menu {
    left: 3px;
    right: 3px;
    width: auto;
  }
}
</style>
