<script setup lang="ts">
import { theme, toggleTheme } from "../theme";
import Icon from "./Icon.vue";

type PageKey = "images" | "videos" | "share" | "transfer" | "settings";

defineProps<{ modelValue: PageKey; scanningCount?: number }>();
const emit = defineEmits<{ (e: "update:modelValue", v: PageKey): void }>();

const items: { key: PageKey; label: string; icon: string }[] = [
  { key: "images", label: "图片", icon: "image" },
  { key: "videos", label: "视频", icon: "film" },
  { key: "share", label: "共享", icon: "wifi" },
  { key: "transfer", label: "互传", icon: "transfer" },
  { key: "settings", label: "设置", icon: "sliders" },
];
</script>

<template>
  <nav class="rail">
    <div class="items">
      <button
        v-for="it in items"
        :key="it.key"
        class="item"
        :class="{ active: modelValue === it.key }"
        @click="emit('update:modelValue', it.key)"
      >
        <span class="icon-wrap">
          <Icon :name="it.icon" :size="21" />
          <span v-if="it.key === 'images' && scanningCount" class="pulse-dot" />
        </span>
        <span class="label">{{ it.label }}</span>
      </button>
    </div>
    <div class="rail-foot">
      <button class="orb" :class="{ light: theme === 'light' }" @click="toggleTheme">
        <span class="orb-core">
          <Icon :name="theme === 'dark' ? 'sun' : 'moon'" :size="13" />
        </span>
      </button>
    </div>
  </nav>
</template>

<style scoped>
.rail {
  width: 70px;
  flex: none;
  display: flex;
  flex-direction: column;
  align-items: center;
  padding: 14px 0 12px;
  background: var(--rail-bg);
  border-right: 1px solid var(--line);
  position: relative;
  z-index: 10;
}
.items {
  display: flex;
  flex-direction: column;
  gap: 8px;
  width: 100%;
  align-items: center;
}
.item {
  position: relative;
  width: 54px;
  height: 56px;
  border-radius: 14px;
  display: flex;
  flex-direction: column;
  align-items: center;
  justify-content: center;
  gap: 3px;
  color: var(--text-3);
  transition:
    color var(--dur-2) var(--ease),
    background var(--dur-2) var(--ease),
    transform var(--dur-2) var(--ease);
}
.item:hover {
  color: var(--text-1);
  background: var(--nav-hover);
}
.item:active {
  transform: scale(0.94);
}
.item.active {
  color: var(--nav-active-ink);
  background: var(--nav-active);
}
.item.active::before {
  content: "";
  position: absolute;
  left: -8px;
  top: 15px;
  bottom: 15px;
  width: 3px;
  border-radius: 0 3px 3px 0;
  background: var(--grad);
  box-shadow: 0 0 12px rgba(139, 92, 246, 0.8);
}
.icon-wrap {
  position: relative;
  display: grid;
  place-items: center;
  transition: transform var(--dur-2) var(--ease), filter var(--dur-2) var(--ease);
}
.item.active .icon-wrap {
  color: var(--nav-active-ink);
  filter: var(--nav-active-filter);
}
.item:hover .icon-wrap {
  transform: translateY(-1px);
}
.label {
  font-size: 11px;
  letter-spacing: 0.06em;
  font-weight: 500;
}
.pulse-dot {
  position: absolute;
  top: -2px;
  right: -5px;
  width: 7px;
  height: 7px;
  border-radius: 50%;
  background: var(--accent-1);
  box-shadow: 0 0 10px var(--accent-1);
  animation: pulseGlow 1.4s ease-in-out infinite;
}
.rail-foot {
  margin-top: auto;
  padding-bottom: 4px;
}
.orb {
  position: relative;
  width: 30px;
  height: 30px;
  border-radius: 50%;
  display: grid;
  place-items: center;
  background: var(--grad);
  background-size: 200% 200%;
  animation: hueflow 7s ease infinite;
  box-shadow: 0 0 22px rgba(139, 92, 246, 0.45);
  opacity: 0.92;
  transition: transform var(--dur-2) var(--ease), box-shadow var(--dur-2) var(--ease), opacity var(--dur-2) var(--ease);
}
.orb:hover {
  opacity: 1;
  transform: scale(1.08);
  box-shadow: 0 0 28px rgba(139, 92, 246, 0.7);
}
.orb:active {
  transform: scale(0.94);
}
.orb-core {
  width: 22px;
  height: 22px;
  border-radius: 50%;
  display: grid;
  place-items: center;
  color: var(--on-grad);
  background: rgba(8, 10, 16, 0.18);
  backdrop-filter: blur(4px);
}
.orb.light .orb-core {
  background: rgba(255, 255, 255, 0.28);
}
</style>
