<script setup lang="ts">
import { toasts } from "../toast";
import Icon from "./Icon.vue";
</script>

<template>
  <div class="toasts">
    <TransitionGroup name="toast">
      <div v-for="t in toasts" :key="t.id" class="toast" :class="t.kind">
        <Icon :name="t.kind === 'success' ? 'check' : 'info'" :size="15" />
        <span>{{ t.text }}</span>
      </div>
    </TransitionGroup>
  </div>
</template>

<style scoped>
.toasts {
  position: fixed;
  left: 50%;
  bottom: 28px;
  transform: translateX(-50%);
  display: flex;
  flex-direction: column;
  align-items: center;
  gap: 8px;
  z-index: 300;
  pointer-events: none;
}
.toast {
  display: flex;
  align-items: center;
  gap: 8px;
  max-width: 560px;
  padding: 9px 16px;
  border-radius: 999px;
  background: var(--toast-bg);
  backdrop-filter: blur(20px);
  border: 1px solid var(--line-strong);
  box-shadow: var(--shadow-1);
  font-size: 13px;
  color: var(--text-1);
}
.toast.success {
  border-color: rgba(52, 211, 153, 0.35);
  color: var(--ok-text);
}
.toast.error {
  border-color: rgba(248, 113, 113, 0.4);
  color: var(--danger-text);
}
.toast-enter-active,
.toast-leave-active {
  transition: all var(--dur-3) var(--ease);
}
.toast-enter-from,
.toast-leave-to {
  opacity: 0;
  transform: translateY(10px) scale(0.96);
}
</style>
