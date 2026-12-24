<script setup lang="ts">
import Icon from "./Icon.vue";

withDefaults(defineProps<{ title: string; width?: number }>(), { width: 440 });
const emit = defineEmits<{ (e: "close"): void }>();
</script>

<template>
  <div class="modal-mask" @mousedown.self="emit('close')">
    <div class="modal-card" :style="{ width: width + 'px' }">
      <header class="modal-head">
        <h3>{{ title }}</h3>
        <button class="icon-btn" @click="emit('close')"><Icon name="x" :size="16" /></button>
      </header>
      <div class="modal-body">
        <slot />
      </div>
      <footer v-if="$slots.footer" class="modal-foot">
        <slot name="footer" />
      </footer>
    </div>
  </div>
</template>

<style scoped>
.modal-mask {
  position: fixed;
  inset: 0;
  z-index: 200;
  background: var(--modal-mask);
  backdrop-filter: blur(8px);
  display: grid;
  place-items: center;
  animation: fadeIn 180ms ease both;
}
.modal-card {
  max-width: calc(100vw - 40px);
  max-height: calc(100vh - 60px);
  display: flex;
  flex-direction: column;
  border-radius: 20px;
  background: var(--modal-bg);
  border: 1px solid var(--line-strong);
  box-shadow: var(--shadow-2);
  animation: popIn 240ms var(--ease) both;
  overflow: hidden;
}
@keyframes popIn {
  from {
    opacity: 0;
    transform: translateY(10px) scale(0.97);
  }
  to {
    opacity: 1;
    transform: none;
  }
}
.modal-head {
  flex: none;
  display: flex;
  align-items: center;
  justify-content: space-between;
  padding: 16px 14px 12px 20px;
  border-bottom: 1px solid var(--line);
}
.modal-head h3 {
  margin: 0;
  font-size: 15px;
  font-weight: 600;
}
.modal-body {
  padding: 18px 20px;
  overflow-y: auto;
  display: flex;
  flex-direction: column;
  gap: 14px;
}
.modal-foot {
  flex: none;
  display: flex;
  justify-content: flex-end;
  gap: 8px;
  padding: 12px 20px 16px;
  border-top: 1px solid var(--line);
}
</style>
