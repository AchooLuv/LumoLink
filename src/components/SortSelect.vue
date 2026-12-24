<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted, ref } from "vue";
import Icon from "./Icon.vue";

export interface SortOption {
  value: string;
  label: string;
}

const props = withDefaults(defineProps<{ modelValue: string; options: SortOption[]; icon?: string }>(), {
  icon: "sort",
});
const emit = defineEmits<{ (e: "update:modelValue", v: string): void }>();

const open = ref(false);
const rootEl = ref<HTMLElement | null>(null);
const menuEl = ref<HTMLElement | null>(null);
const menuStyle = ref<Record<string, string>>({});
const current = computed(
  () => props.options.find((o) => o.value === props.modelValue) ?? props.options[0],
);

function toggle() {
  if (open.value) {
    open.value = false;
    return;
  }
  const btn = rootEl.value?.querySelector<HTMLElement>(".sort-btn");
  if (btn) {
    const r = btn.getBoundingClientRect();
    menuStyle.value = {
      top: `${Math.round(r.bottom + 6)}px`,
      right: `${Math.round(window.innerWidth - r.right)}px`,
    };
  }
  open.value = true;
}

function pick(v: string) {
  emit("update:modelValue", v);
  open.value = false;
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
  <div ref="rootEl" class="sort-select">
    <button class="sort-btn" :class="{ open }" @click="toggle">
      <Icon v-if="icon" :name="icon" :size="14" class="lead" />
      <span class="sort-label">{{ current?.label }}</span>
      <Icon name="chevron-down" :size="13" class="sort-caret" />
    </button>
    <Teleport to="body">
      <Transition name="drop">
        <div v-if="open" ref="menuEl" class="sort-menu" :style="menuStyle">
          <button
            v-for="o in options"
            :key="o.value"
            class="sort-item"
            :class="{ active: o.value === modelValue }"
            @click="pick(o.value)"
          >
            <span class="sort-item-label">{{ o.label }}</span>
            <Icon v-if="o.value === modelValue" name="check" :size="13" />
          </button>
        </div>
      </Transition>
    </Teleport>
  </div>
</template>

<style scoped>
.sort-select {
  position: relative;
  flex: none;
}
.sort-btn {
  display: inline-flex;
  align-items: center;
  gap: 7px;
  height: 32px;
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
.sort-btn .lead {
  color: var(--text-3);
  transition: color var(--dur-2) var(--ease);
}
.sort-btn:hover {
  background: var(--surface-hover);
  border-color: var(--line-strong);
}
.sort-btn:hover .lead {
  color: var(--text-2);
}
.sort-btn.open {
  border-color: rgba(139, 140, 248, 0.6);
  box-shadow: 0 0 0 3px rgba(139, 92, 246, 0.14);
}
.sort-btn.open .lead {
  color: var(--accent-1);
}
.sort-caret {
  color: var(--text-3);
  transition: transform var(--dur-3) var(--ease), color var(--dur-2) var(--ease);
}
.sort-btn.open .sort-caret {
  transform: rotate(180deg);
  color: var(--text-1);
}
.sort-menu {
  position: fixed;
  z-index: 150;
  min-width: 132px;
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
  transform-origin: top right;
}
.sort-item {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 10px;
  width: 100%;
  height: 30px;
  padding: 0 8px 0 10px;
  border-radius: 8px;
  font-size: 12.5px;
  color: var(--text-2);
  text-align: left;
  white-space: nowrap;
  transition: background var(--dur-1) var(--ease), color var(--dur-1) var(--ease);
}
.sort-item:hover {
  background: var(--surface-hover);
  color: var(--text-1);
}
.sort-item.active {
  color: var(--text-1);
  font-weight: 600;
  background: rgba(139, 92, 246, 0.14);
}
.sort-item.active svg {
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
  transform: translateY(-5px) scale(0.96);
}
</style>
