<script setup lang="ts">
import { ref } from "vue";
import type { Item } from "../api";

const props = defineProps<{ item: Item; thumb: string }>();
const emit = defineEmits<{ (e: "open", rect: DOMRect): void }>();

const loaded = ref(false);
const imgEl = ref<HTMLImageElement | null>(null);

function open() {
  const rect = imgEl.value?.getBoundingClientRect();
  if (rect) emit("open", rect);
}
</script>

<template>
  <div class="card" @click="open">
    <div v-if="!loaded" class="skeleton ph" />
    <img
      ref="imgEl"
      class="thumb"
      :class="{ loaded }"
      :src="props.thumb"
      loading="lazy"
      decoding="async"
      draggable="false"
      alt=""
      @load="loaded = true"
    />
    <div class="veil" />
    <div class="fname">
      <span class="fname-text">{{ item.name }}</span>
    </div>
    <div class="badge">
      <span class="dot" :style="{ background: item.rootColor, color: item.rootColor }" />
      <span class="badge-text">{{ item.rootName }}</span>
    </div>
  </div>
</template>

<style scoped>
.card {
  position: relative;
  width: 100%;
  height: 100%;
  border-radius: 12px;
  overflow: hidden;
  background: var(--bg-2);
  cursor: pointer;
  transform: translateZ(0);
  box-shadow: 0 0 0 1px var(--card-ring);
  transition:
    transform var(--dur-3) var(--ease),
    box-shadow var(--dur-3) var(--ease);
}
.card:hover {
  transform: translateY(-2px);
  box-shadow: var(--card-shadow-hover);
}
.ph {
  position: absolute;
  inset: 0;
}
.thumb {
  position: absolute;
  inset: 0;
  width: 100%;
  height: 100%;
  object-fit: cover;
  opacity: 0;
  transform: scale(1.02);
  transition:
    opacity 320ms var(--ease),
    transform 520ms var(--ease);
  -webkit-user-drag: none;
}
.thumb.loaded {
  opacity: 1;
  transform: scale(1);
}
.card:hover .thumb.loaded {
  transform: scale(1.045);
}
.veil {
  position: absolute;
  inset: 0;
  background: linear-gradient(180deg, rgba(0, 0, 0, 0) 55%, rgba(0, 0, 0, 0.42) 100%);
  opacity: 0;
  transition: opacity var(--dur-3) var(--ease);
  pointer-events: none;
}
.card:hover .veil {
  opacity: 1;
}
.fname {
  position: absolute;
  left: 8px;
  top: 8px;
  max-width: calc(100% - 16px);
  height: 22px;
  padding: 0 9px;
  border-radius: 999px;
  display: flex;
  align-items: center;
  background: var(--media-chip-bg);
  backdrop-filter: blur(14px) saturate(140%);
  border: 1px solid var(--media-chip-border);
  font-size: 11px;
  color: var(--media-chip-text);
  opacity: 0.9;
  pointer-events: none;
  transition: opacity var(--dur-2) var(--ease), background var(--dur-2) var(--ease);
}
.card:hover .fname {
  opacity: 1;
  background: var(--media-chip-bg-hover);
}
.fname-text {
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.badge {
  position: absolute;
  left: 8px;
  bottom: 8px;
  display: flex;
  align-items: center;
  gap: 6px;
  max-width: calc(100% - 16px);
  padding: 3px 9px 3px 7px;
  border-radius: 999px;
  background: var(--media-chip-bg);
  backdrop-filter: blur(14px) saturate(140%);
  border: 1px solid var(--media-chip-border);
  font-size: 11px;
  color: var(--media-chip-text);
  opacity: 0.88;
  transition: opacity var(--dur-2) var(--ease), background var(--dur-2) var(--ease);
}
.card:hover .badge {
  opacity: 1;
  background: var(--media-chip-bg-hover);
}
.badge-text {
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
</style>
