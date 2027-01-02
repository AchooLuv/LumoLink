<script setup lang="ts">
import { onBeforeUnmount, onDeactivated, onMounted, ref } from "vue";
import { invoke } from "@tauri-apps/api/core";
import { open } from "@tauri-apps/plugin-dialog";
import Icon from "./Icon.vue";
import { toast } from "../toast";
import type { ScreenshotConfig } from "../screenshotActions";
const config = ref<ScreenshotConfig | null>(null),
  recording = ref(false),
  busy = ref(false),
  error = ref("");
async function bind(shortcut: string) {
  busy.value = true;
  error.value = "";
  try {
    config.value = await invoke("screenshot_set_shortcut", { shortcut });
  } catch (e) {
    error.value = String(e);
    await stopRecording();
  } finally {
    recording.value = false;
    busy.value = false;
  }
}
async function stopRecording() {
  if (!recording.value) return;
  recording.value = false;
  try {
    config.value = await invoke("screenshot_record_shortcut", { recording: false });
  } catch (e) { error.value = String(e); }
}
async function startRecording() {
  if (recording.value) { await stopRecording(); return; }
  busy.value = true;
  error.value = "";
  try {
    config.value = await invoke("screenshot_record_shortcut", { recording: true });
    recording.value = true;
  } catch (e) { error.value = String(e); }
  finally { busy.value = false; }
}
async function toggle() {
  busy.value = true;
  error.value = "";
  try {
    await stopRecording();
    config.value = await invoke("screenshot_set_enabled", { enabled: !config.value!.enabled });
  } catch (e) { error.value = String(e); }
  finally { busy.value = false; }
}
function key(e: KeyboardEvent) {
  if (!recording.value || busy.value) return;
  e.preventDefault();
  e.stopImmediatePropagation();
  if (e.key === "Escape") {
    void stopRecording();
    return;
  }
  if (["Control", "Alt", "Shift", "Meta"].includes(e.key)) return;
  if (e.repeat) return;
  const key = /^(Key|Digit)[A-Z0-9]$/.test(e.code) ? e.code.replace(/^(Key|Digit)/, "") : e.key;
  const parts = [
    e.ctrlKey ? "Ctrl" : "",
    e.altKey ? "Alt" : "",
    e.shiftKey ? "Shift" : "",
    e.metaKey ? "Win" : "",
    key,
  ].filter(Boolean);
  void bind(parts.join(" + "));
}
async function capture() {
  try {
    await invoke("screenshot_start");
  } catch (e) {
    toast(String(e), "error");
  }
}
async function directory() {
  const value = await open({
    directory: true,
    multiple: false,
    title: "选择截图保存文件夹",
  });
  if (typeof value !== "string") return;
  try {
    config.value = await invoke("screenshot_set_directory", {
      directory: value,
    });
  } catch (e) {
    error.value = String(e);
  }
}
onMounted(async () => {
  window.addEventListener("keydown", key, true);
  window.addEventListener("blur", stopRecording);
  try {
    config.value = await invoke("screenshot_config");
  } catch (e) {
    error.value = String(e);
  }
});
onDeactivated(stopRecording);
onBeforeUnmount(() => {
  window.removeEventListener("keydown", key, true);
  window.removeEventListener("blur", stopRecording);
  void stopRecording();
});
</script>
<template>
  <section class="card screenshot-settings">
    <header>
      <span class="head-ic"><Icon name="crop" :size="18" /></span>
      <div>
        <h3>截图与贴图</h3>
        <p>框选、标注、复制，或钉在桌面</p>
      </div>
      <button class="switch" :class="{ on: config?.enabled }" :disabled="busy || !config"
        role="switch" :aria-checked="config?.enabled ?? false" aria-label="启用截图与贴图" @click="toggle" />
    </header>
    <div class="settings-grid">
    <div class="setting-row">
      <div>
        <div class="row-title">截图快捷键</div>
        <div class="row-sub">{{ recording ? 'Esc 取消录入' : config?.enabled ? '流光在托盘运行时也可使用' : '关闭时不占用快捷键，可先设置再开启' }}</div>
      </div>
      <div class="shortcut-controls">
        <button class="btn btn-sm" aria-label="绑定截图快捷键" :disabled="busy || !config" @click="startRecording">
          {{
            recording ? "请按快捷键…" : config?.shortcut || "F1"
          }}</button><button
          class="reset-link"
          :disabled="busy || !config"
          @click="bind('F1')"
        >
          重置
        </button>
      </div>
    </div>
    <div class="setting-row">
      <div>
        <div class="row-title">默认保存位置</div>
        <div class="row-sub">仅在选择保存时写入文件</div>
      </div>
      <div class="directory">
        <span :title="config?.directory">{{ config?.directory }}</span><button
          class="reset-link"
          :disabled="busy || !config"
          @click="directory"
        >
          更改
        </button>
      </div>
    </div>
    </div>
    <p v-if="error || config?.error" class="shortcut-error" role="alert">{{ error || config?.error }}</p>
    <div class="capture-row">
      <div class="row-sub">{{ config?.enabled ? 'Enter 复制 · Ctrl + S 保存 · Ctrl + T 贴图 · Esc 取消' : '默认关闭，开启后可通过快捷键或托盘截图' }}</div>
      <button class="btn btn-sm btn-primary" :disabled="!config?.enabled || recording" @click="capture"><Icon name="crop" :size="16" />截图</button>
    </div>
  </section>
</template>
<style scoped>
.screenshot-settings {
  border: 1px solid var(--line);
  border-radius: 20px;
  background: var(--surface-card);
  padding: 18px 18px 16px;
}
header {
  display: flex;
  align-items: flex-start;
  gap: 11px;
  margin-bottom: 14px;
}
header > div { flex: 1; }
.settings-grid { display: grid; grid-template-columns: repeat(2, minmax(0, 1fr)); gap: 24px; }
.capture-row { display: flex; align-items: center; justify-content: space-between; gap: 16px; padding-top: 12px; border-top: 1px solid var(--line); }
h3 {
  margin: 1px 0 3px;
  font-size: 15px;
  font-weight: 650;
}
header p {
  font-size: 12px;
  color: var(--text-3);
  margin: 0;
  line-height: 1.55;
}
.head-ic {
  display: grid;
  place-items: center;
  width: 36px;
  height: 36px;
  flex: none;
  background: var(--tag-read-bg);
  border: 1px solid var(--tag-read-border);
  border-radius: 11px;
  color: var(--accent-1);
}
.setting-row {
  min-width: 0;
  flex-direction: column;
  display: flex;
  justify-content: space-between;
  align-items: flex-start;
  gap: 8px;
  padding: 2px 0 12px;
}
.row-title {
  font-size: 13px;
  font-weight: 550;
  margin-bottom: 3px;
}
.row-sub {
  color: var(--text-3);
  font-size: 12px;
  line-height: 1.65;
}
.shortcut-controls,
.directory {
  display: flex;
  align-items: center;
  gap: 12px;
}
.directory {
  min-width: 0;
  width: 100%;
}
.shortcut-controls .btn {
  min-width: 95px;
  font-family: var(--mono);
  font-size: 12px;
}
.reset-link {
  color: var(--accent-1);
  font-size: 12px;
  padding: 6px;
}
.directory span {
  min-width: 0;
  flex: 1;
  overflow: hidden;
  white-space: nowrap;
  text-overflow: ellipsis;
  font-size: 12px;
  color: var(--text-2);
}
.shortcut-error {
  color: var(--danger-text);
  font-size: 12px;
  padding-bottom: 12px;
}
</style>
