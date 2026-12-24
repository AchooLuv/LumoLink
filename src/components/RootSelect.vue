<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted, ref } from "vue";
import type { Root } from "../api";
import Icon from "./Icon.vue";

const props = defineProps<{
  modelValue: "all" | number;
  roots: Root[];
  total: number;
}>();
const emit = defineEmits<{
  (e: "update:modelValue", v: "all" | number): void;
  (e: "add"): void;
}>();

const open = ref(false);
const rootEl = ref<HTMLElement | null>(null);
const menuEl = ref<HTMLElement | null>(null);
const menuStyle = ref<Record<string, string>>({});
const current = computed(() =>
  props.modelValue === "all" ? null : props.roots.find((r) => r.id === props.modelValue) ?? null,
);

function toggle() {
  if (open.value) {
    open.value = false;
    return;
  }
  const btn = rootEl.value?.querySelector<HTMLElement>(".root-btn");
  if (btn) {
    const r = btn.getBoundingClientRect();
    const width = Math.min(300, Math.max(220, r.width));
    const left = Math.min(r.left, window.innerWidth - width - 8);
    menuStyle.value = {
      top: `${Math.round(r.bottom + 6)}px`,
      left: `${Math.round(Math.max(8, left))}px`,
      width: `${Math.round(width)}px`,
    };
  }
  open.value = true;
}

function pick(v: "all" | number) {
  emit("update:modelValue", v);
  open.value = false;
}

function add() {
  open.value = false;
  emit("add");
}

function onDocPointer(e: PointerEvent) {
  if (!open.value) return;
  const t = e.target as Node;
  if (rootEl.value?.contains(t) || menuEl.value?.contains(t)) return;
  open.value = false;
}

function onKey(e: KeyboardEvent) {
  if (e.key === "Escape") open.value = false;
}

function onScroll() {
  if (open.value) open.value = false;
}

onMounted(() => {
  document.addEventListener("pointerdown", onDocPointer, true);
  document.addEventListener("keydown", onKey);
  window.addEventListener("scroll", onScroll, true);
  window.addEventListener("resize", onScroll);
});
onBeforeUnmount(() => {
  document.removeEventListener("pointerdown", onDocPointer, true);
  document.removeEventListener("keydown", onKey);
  window.removeEventListener("scroll", onScroll, true);
  window.removeEventListener("resize", onScroll);
});
</script>

<template>
  <div ref="rootEl" class="root-select">
    <button class="root-btn" :class="{ open }" @click="toggle">
      <span
        v-if="current"
        class="dot root-dot"
        :style="{ background: current.color, color: current.color }"
      />
      <Icon v-else name="folder" :size="14" class="lead" />
      <span class="root-label">{{ current ? current.name : "全部文件夹" }}</span>
      <span class="root-count">{{ current ? current.count : total }}</span>
      <Icon name="chevron-down" :size="13" class="root-caret" />
    </button>
    <Teleport to="body">
      <Transition name="drop">
        <div v-if="open" ref="menuEl" class="root-menu" :style="menuStyle">
          <div class="root-list">
            <button
              class="root-item"
              :class="{ active: modelValue === 'all' }"
              @click="pick('all')"
            >
              <Icon name="folder" :size="13" class="root-item-icon" />
              <span class="root-item-label">全部文件夹</span>
              <span class="root-item-count">{{ total }}</span>
              <Icon v-if="modelValue === 'all'" name="check" :size="13" class="tick" />
            </button>
            <button
              v-for="r in roots"
              :key="r.id"
              class="root-item"
              :class="{ active: modelValue === r.id }"
              @click="pick(r.id)"
            >
              <span class="dot root-item-dot" :style="{ background: r.color, color: r.color }" />
              <span class="root-item-label">{{ r.name }}</span>
              <span class="root-item-count">{{ r.count }}</span>
              <Icon v-if="modelValue === r.id" name="check" :size="13" class="tick" />
            </button>
          </div>
          <div class="root-sep" />
          <button class="root-add" @click="add">
            <Icon name="plus" :size="14" />
            <span>添加文件夹</span>
          </button>
        </div>
      </Transition>
    </Teleport>
  </div>
</template>

<style scoped>
.root-select {
  position: relative;
  flex: none;
}
.root-btn {
  display: inline-flex;
  align-items: center;
  gap: 7px;
  height: 32px;
  max-width: 240px;
  padding: 0 9px 0 10px;
  border-radius: 10px;
  background: var(--surface-input);
  border: 1px solid var(--line);
  color: var(--text-1);
  font-size: 12.5px;
  font-weight: 500;
  white-space: nowrap;
  transition:
    background var(--dur-2) var(--ease),
    border-color var(--dur-2) var(--ease),
    box-shadow var(--dur-2) var(--ease);
}
.root-btn .lead {
  color: var(--text-3);
  transition: color var(--dur-2) var(--ease);
}
.root-dot {
  width: 7px;
  height: 7px;
}
.root-btn:hover {
  background: var(--surface-hover);
  border-color: var(--line-strong);
}
.root-btn:hover .lead {
  color: var(--text-2);
}
.root-btn.open {
  border-color: rgba(139, 140, 248, 0.6);
  box-shadow: 0 0 0 3px rgba(139, 92, 246, 0.14);
}
.root-btn.open .lead {
  color: var(--accent-1);
}
.root-label {
  min-width: 0;
  overflow: hidden;
  text-overflow: ellipsis;
}
.root-count {
  font-size: 11px;
  color: var(--text-3);
  font-variant-numeric: tabular-nums;
}
.root-caret {
  flex: none;
  color: var(--text-3);
  transition: transform var(--dur-3) var(--ease), color var(--dur-2) var(--ease);
}
.root-btn.open .root-caret {
  transform: rotate(180deg);
  color: var(--text-1);
}
.root-menu {
  position: fixed;
  z-index: 150;
  padding: 5px;
  border-radius: 13px;
  background: var(--menu-bg);
  border: 1px solid var(--line-strong);
  box-shadow: var(--shadow-1);
  backdrop-filter: blur(22px) saturate(160%);
  -webkit-backdrop-filter: blur(22px) saturate(160%);
  display: flex;
  flex-direction: column;
  gap: 2px;
  transform-origin: top left;
}
.root-list {
  display: flex;
  flex-direction: column;
  gap: 2px;
  max-height: 296px;
  overflow-y: auto;
  overscroll-behavior: contain;
}
.root-item {
  display: flex;
  align-items: center;
  gap: 8px;
  flex: none;
  width: 100%;
  height: 32px;
  padding: 0 8px 0 10px;
  border-radius: 8px;
  font-size: 12.5px;
  color: var(--text-2);
  text-align: left;
  white-space: nowrap;
  transition: background var(--dur-1) var(--ease), color var(--dur-1) var(--ease);
}
.root-item:hover {
  background: var(--surface-hover);
  color: var(--text-1);
}
.root-item.active {
  color: var(--text-1);
  font-weight: 600;
  background: rgba(139, 92, 246, 0.14);
}
.root-item-icon {
  flex: none;
  color: var(--text-3);
}
.root-item-dot {
  width: 7px;
  height: 7px;
  margin: 0 3px;
}
.root-item-label {
  flex: 1;
  min-width: 0;
  overflow: hidden;
  text-overflow: ellipsis;
}
.root-item-count {
  flex: none;
  font-size: 11px;
  color: var(--text-3);
  font-variant-numeric: tabular-nums;
}
.root-item.active .root-item-count {
  color: var(--text-2);
}
.root-item .tick {
  flex: none;
  color: var(--accent-1);
}
.root-sep {
  flex: none;
  height: 1px;
  margin: 3px 6px;
  background: var(--line);
}
.root-add {
  display: flex;
  align-items: center;
  gap: 8px;
  flex: none;
  width: 100%;
  height: 32px;
  padding: 0 10px;
  border-radius: 8px;
  font-size: 12.5px;
  color: var(--text-2);
  text-align: left;
  transition: background var(--dur-1) var(--ease), color var(--dur-1) var(--ease);
}
.root-add:hover {
  background: var(--surface-hover);
  color: var(--text-1);
}
.root-add svg {
  color: var(--text-3);
  transition: color var(--dur-1) var(--ease);
}
.root-add:hover svg {
  color: var(--accent-1);
}
.drop-enter-active,
.drop-leave-active {
  transition:
    opacity 150ms var(--ease),
    transform 180ms var(--ease);
}
.drop-enter-from,
.drop-leave-to {
  opacity: 0;
  transform: translateY(-5px) scale(0.97);
}
</style>
