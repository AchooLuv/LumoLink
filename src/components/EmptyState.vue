<script setup lang="ts">
import Icon from "./Icon.vue";

defineProps<{ icon: string; title: string; desc: string; actionLabel?: string }>();
const emit = defineEmits<{ (e: "action"): void }>();
</script>

<template>
  <div class="empty">
    <div class="orb-wrap">
      <div class="orb-glow" />
      <div class="orb-ring">
        <Icon :name="icon" :size="34" />
      </div>
    </div>
    <h3>{{ title }}</h3>
    <p>{{ desc }}</p>
    <button v-if="actionLabel" class="btn btn-primary" @click="emit('action')">
      <Icon name="plus" :size="16" />
      {{ actionLabel }}
    </button>
  </div>
</template>

<style scoped>
.empty {
  display: flex;
  flex-direction: column;
  align-items: center;
  justify-content: center;
  text-align: center;
  padding: 60px 24px;
  gap: 10px;
  animation: riseIn var(--dur-4) var(--ease) both;
}
.orb-wrap {
  position: relative;
  width: 120px;
  height: 120px;
  display: grid;
  place-items: center;
  margin-bottom: 10px;
}
.orb-glow {
  position: absolute;
  inset: 6px;
  border-radius: 50%;
  background: var(--grad);
  filter: blur(34px);
  opacity: 0.5;
  animation: hueflow 7s ease infinite, pulseGlow 4s ease-in-out infinite;
  background-size: 200% 200%;
}
.orb-ring {
  position: relative;
  width: 84px;
  height: 84px;
  border-radius: 50%;
  display: grid;
  place-items: center;
  color: var(--text-1);
  background: var(--glass-strong);
  border: 1px solid var(--line-strong);
  box-shadow: inset 0 0 24px rgba(139, 92, 246, 0.25);
}
h3 {
  margin: 0;
  font-size: 17px;
  font-weight: 600;
  letter-spacing: 0.01em;
}
p {
  margin: 0 0 12px;
  max-width: 380px;
  color: var(--text-2);
  font-size: 13px;
  line-height: 1.7;
}
</style>
