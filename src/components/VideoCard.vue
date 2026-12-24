<script setup lang="ts">
import { computed, ref, watch } from "vue";
import { formatDuration, mediaUrl, previewUrl, thumbUrl, type Item } from "../api";
import Icon from "./Icon.vue";

const props = defineProps<{ item: Item; activePreview: number | null }>();
const emit = defineEmits<{
  (e: "open", rect: DOMRect, item: Item): void;
  (e: "hover", id: number | null): void;
}>();

const loaded = ref(false);
const previewReady = ref(false);
const previewFailed = ref(false);
const cardEl = ref<HTMLElement | null>(null);

const previewing = computed(() => props.activePreview === props.item.id);
const previewSrc = computed(() =>
  props.item.directPlay ? mediaUrl(props.item) : previewUrl(props.item),
);

watch(previewing, (v) => {
  if (!v) {
    previewReady.value = false;
    previewFailed.value = false;
  }
});

function open() {
  const rect = cardEl.value?.getBoundingClientRect();
  if (rect) emit("open", rect, props.item);
}
</script>

<template>
  <div
    ref="cardEl"
    class="vcard"
    @mouseenter="emit('hover', item.id)"
    @mouseleave="emit('hover', null)"
    @click="open"
  >
    <div v-if="!loaded" class="skeleton ph" />
    <img
      class="thumb"
      :class="{ loaded }"
      :src="thumbUrl(item, 480)"
      loading="lazy"
      decoding="async"
      draggable="false"
      alt=""
      @load="loaded = true"
    />
    <video
      v-if="previewing && !previewFailed"
      class="preview"
      :class="{ show: previewReady }"
      :src="previewSrc"
      muted
      loop
      playsinline
      autoplay
      preload="auto"
      @canplay="previewReady = true"
      @error="previewFailed = true"
    />
    <div class="shade" />
    <div class="play">
      <Icon name="play" :size="20" />
    </div>
    <div class="fname">
      <span class="fname-text">{{ item.name }}</span>
    </div>
    <div class="badge root">
      <span class="dot" :style="{ background: item.rootColor, color: item.rootColor }" />
      <span class="badge-text">{{ item.rootName }}</span>
    </div>
    <div class="badge dur num">{{ formatDuration(item.durationMs) }}</div>
    <div v-if="previewing && !previewReady && !previewFailed" class="preview-hint">
      <span class="spinner" />
    </div>
  </div>
</template>

<style scoped>
.vcard {
  position: relative;
  width: 100%;
  height: 100%;
  border-radius: 14px;
  overflow: hidden;
  background: var(--bg-2);
  cursor: pointer;
  transform: translateZ(0);
  box-shadow: 0 0 0 1px var(--card-ring);
  transition:
    transform var(--dur-3) var(--ease),
    box-shadow var(--dur-3) var(--ease);
}
.vcard:hover {
  transform: translateY(-3px);
  box-shadow: var(--card-shadow-hover);
}
.ph {
  position: absolute;
  inset: 0;
}
.thumb,
.preview {
  position: absolute;
  inset: 0;
  width: 100%;
  height: 100%;
  object-fit: cover;
  -webkit-user-drag: none;
}
.thumb {
  opacity: 0;
  transform: scale(1.02);
  transition:
    opacity 320ms var(--ease),
    transform 520ms var(--ease);
}
.thumb.loaded {
  opacity: 1;
  transform: scale(1);
}
.vcard:hover .thumb.loaded {
  transform: scale(1.04);
}
.preview {
  opacity: 0;
  z-index: 2;
  transition: opacity 280ms var(--ease);
  background: #000;
}
.preview.show {
  opacity: 1;
}
.shade {
  position: absolute;
  inset: 0;
  z-index: 3;
  background: linear-gradient(180deg, rgba(0, 0, 0, 0.08) 0%, transparent 35%, transparent 55%, rgba(0, 0, 0, 0.55) 100%);
  pointer-events: none;
}
.play {
  position: absolute;
  left: 50%;
  top: 50%;
  z-index: 4;
  width: 46px;
  height: 46px;
  margin: -23px 0 0 -23px;
  border-radius: 50%;
  display: grid;
  place-items: center;
  color: #fff;
  background: rgba(12, 14, 22, 0.5);
  backdrop-filter: blur(14px);
  border: 1px solid rgba(255, 255, 255, 0.24);
  box-shadow: 0 6px 24px rgba(0, 0, 0, 0.4);
  opacity: 0;
  transform: scale(0.82);
  transition:
    opacity var(--dur-3) var(--ease),
    transform var(--dur-3) var(--ease),
    background var(--dur-2) var(--ease);
  pointer-events: none;
}
.vcard:hover .play {
  opacity: 1;
  transform: scale(1);
}
.vcard:hover .play:hover {
  background: rgba(139, 92, 246, 0.55);
}
.fname {
  position: absolute;
  left: 8px;
  top: 8px;
  z-index: 5;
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
  pointer-events: none;
}
.fname-text {
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.badge {
  position: absolute;
  z-index: 5;
  display: flex;
  align-items: center;
  gap: 6px;
  height: 22px;
  padding: 0 8px;
  border-radius: 999px;
  background: var(--media-chip-bg);
  backdrop-filter: blur(14px) saturate(140%);
  border: 1px solid var(--media-chip-border);
  font-size: 11px;
  color: var(--media-chip-text);
  pointer-events: none;
}
.badge.root {
  left: 8px;
  bottom: 8px;
  max-width: calc(100% - 80px);
  padding-left: 7px;
}
.badge-text {
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.badge.dur {
  right: 8px;
  bottom: 8px;
  padding: 0 8px 0 7px;
  font-weight: 600;
  letter-spacing: 0.02em;
}
.preview-hint {
  position: absolute;
  top: 8px;
  right: 8px;
  z-index: 6;
  width: 24px;
  height: 24px;
  border-radius: 50%;
  display: grid;
  place-items: center;
  background: rgba(8, 10, 16, 0.55);
  backdrop-filter: blur(10px);
}
.preview-hint .spinner {
  width: 12px;
  height: 12px;
  border-width: 1.5px;
}
</style>
