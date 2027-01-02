<script setup lang="ts">
import { nextTick, onBeforeUnmount, onMounted, ref } from "vue";
import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import Icon from "./components/Icon.vue";
interface Payload {
  kind: "speed" | "subtitle";
  rate: number;
  selected: number;
  delay: number;
  tracks: { id: number; title: string; lang: string; external: boolean }[];
}
const data = ref<Payload | null>(null);
let unlisten: UnlistenFn | undefined;
async function load() {
  data.value = await invoke("player_menu_data");
  document.documentElement.dataset.theme =
    localStorage.getItem("lumo.theme") === "light" ? "light" : "dark";
  await nextTick();
  await invoke("screenshot_ready");
}
function select(action: string, value: number) {
  void invoke("player_menu_select", { selection: { action, value } });
}
function key(e: KeyboardEvent) {
  if (e.key === "Escape") void invoke("player_menu_hide");
}
onMounted(async () => {
  unlisten = await listen("player-menu-new", load);
  window.addEventListener("keydown", key);
  await load();
});
onBeforeUnmount(() => {
  unlisten?.();
  window.removeEventListener("keydown", key);
});
</script>
<template>
  <div v-if="data" class="native-menu">
    <div class="menu-title">
      {{ data.kind === "speed" ? "播放倍速" : "字幕" }}
    </div>
    <template v-if="data.kind === 'speed'"
      ><button
        v-for="rate in [0.5, 0.75, 1, 1.25, 1.5, 2, 3]"
        :key="rate"
        class="menu-item"
        :class="{ active: data.rate === rate }"
        @click="select('speed', rate)"
      >
        <span class="num">{{ rate }}×</span
        ><Icon v-if="data.rate === rate" name="check" :size="14" /></button
    ></template>
    <template v-else
      ><button
        class="menu-item"
        :class="{ active: !data.selected }"
        @click="select('subtitle', 0)"
      >
        关闭<Icon v-if="!data.selected" name="check" :size="14" /></button
      ><button
        v-for="(track, i) in data.tracks"
        :key="track.id"
        class="menu-item"
        :class="{ active: data.selected === track.id }"
        @click="select('subtitle', track.id)"
      >
        <span>{{
          track.title ||
          track.lang ||
          (track.external ? "外挂字幕 " : "内嵌字幕 ") + (i + 1)
        }}</span
        ><Icon v-if="data.selected === track.id" name="check" :size="14" />
      </button>
      <div v-if="!data.tracks.length" class="empty">未找到字幕</div>
      <template v-if="data.selected"
        ><div class="menu-title">字幕延迟</div>
        <div class="delay">
          <button @click="select('delay', -0.5)">−0.5s</button
          ><span class="num"
            >{{ data.delay > 0 ? "+" : "" }}{{ data.delay.toFixed(1) }}s</span
          ><button @click="select('delay', 0.5)">+0.5s</button>
        </div></template
      ></template
    >
  </div>
</template>
<style scoped>
.native-menu {
  position: fixed;
  inset: 0;
  overflow-y: auto;
  padding: 7px;
  background: var(--bg-2);
  border: 1px solid var(--line-strong);
  border-radius: 12px;
}
.menu-title {
  padding: 5px 9px 6px;
  font-size: 11px;
  color: var(--text-3);
}
.menu-item {
  width: 100%;
  min-height: 32px;
  padding: 7px 10px;
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 12px;
  border-radius: 7px;
  font-size: 12.5px;
  color: var(--text-2);
  text-align: left;
}
.menu-item:hover {
  background: var(--surface-hover);
  color: var(--text-1);
}
.menu-item.active {
  background: var(--tag-read-bg);
  color: var(--accent-1);
}
.menu-item span {
  overflow-wrap: anywhere;
}
.empty {
  padding: 8px;
  color: var(--text-3);
  font-size: 12px;
}
.delay {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 6px;
  font-size: 12px;
}
.delay button {
  padding: 8px 6px;
  border-radius: 7px;
  background: var(--surface-tile);
  font-size: 11px;
}
</style>
