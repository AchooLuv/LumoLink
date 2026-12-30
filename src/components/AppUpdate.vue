<script setup lang="ts">
import { computed, onUnmounted, ref } from "vue";
import { api, formatBytes, type UpdateInfo, type UpdateStatus } from "../api";
import { toast } from "../toast";
import Icon from "./Icon.vue";
import Modal from "./Modal.vue";

defineProps<{ version?: string }>();

const release = ref<UpdateInfo>();
const status = ref<UpdateStatus>({ phase: "idle" });
const checking = ref(false);
const pending = ref(false);
const visible = ref(false);
let timer: ReturnType<typeof setTimeout> | undefined;

const busy = computed(() => status.value.phase === "downloading" || status.value.phase === "cancelling");
const entryLabel = computed(() => {
  switch (status.value.phase) {
    case "ready": return "安装更新";
    case "downloading": return "查看下载进度";
    case "cancelling": return "正在取消";
    case "installing": return "正在打开安装器";
    case "failed": return "查看更新";
    default: return release.value?.hasUpdate ? "查看新版本" : "检查更新";
  }
});

async function showUpdate(recheck = false) {
  if (!recheck && release.value?.hasUpdate) {
    visible.value = true;
    return;
  }
  checking.value = true;
  try {
    release.value = await api.checkUpdate();
    visible.value = release.value.hasUpdate;
    if (!visible.value) toast("当前已是最新版本", "success");
  } catch (e) {
    toast(String(e), "error");
  } finally {
    checking.value = false;
  }
}

async function poll() {
  try {
    status.value = await api.updateStatus();
    if (busy.value) timer = setTimeout(poll, 400);
    else if (!visible.value) {
      if (status.value.phase === "ready") toast("更新已下载，可在设置中安装", "success");
      if (status.value.phase === "failed") toast(status.value.message, "error");
    }
  } catch (e) {
    toast(String(e), "error");
  }
}

async function run(action: () => Promise<void>) {
  pending.value = true;
  try {
    await action();
  } catch (e) {
    toast(String(e), "error");
  } finally {
    clearTimeout(timer);
    await poll();
    pending.value = false;
  }
}

onUnmounted(() => clearTimeout(timer));
</script>

<template>
  <div class="update-entry">
    <span class="num">{{ version ? 'v' + version : '—' }}</span>
    <button class="btn btn-sm" :disabled="checking" @click="showUpdate()">
      <span v-if="checking" class="spinner" />
      <Icon v-else name="refresh" :size="13" />
      {{ checking ? '正在检查' : entryLabel }}
    </button>
  </div>

  <Teleport v-if="visible && release" to="body">
    <Modal :title="'更新到 v' + release.latest" :width="500" @close="visible = false">
      <div class="update-meta">
        <span>当前版本 v{{ release.current }}</span>
        <span v-if="release.asset">{{ formatBytes(release.asset.size) }}</span>
      </div>
      <section class="release-notes" aria-label="更新内容">{{ release.notes || '此版本暂无更新说明。' }}</section>
      <div v-if="status.phase === 'downloading'" class="download-progress">
        <progress :value="status.received" :max="status.total" aria-label="下载进度" />
        <span>{{ formatBytes(status.received) }} / {{ formatBytes(status.total) }}</span>
      </div>
      <p v-else-if="status.phase === 'cancelling'" class="update-meta">正在取消下载。</p>
      <p v-else-if="status.phase === 'ready'" class="update-meta">下载完成。安装时流光会退出。</p>
      <p v-else-if="status.phase === 'installing'" class="update-meta">正在校验并打开安装器。</p>
      <p v-else-if="status.phase === 'failed'" class="update-error">{{ status.message }}</p>
      <p v-else-if="!release.asset" class="update-error">此版本没有可校验的 Windows x64 安装包。</p>
      <p v-if="busy" class="update-meta">关闭弹窗或最小化到托盘后可继续下载。退出流光会中止下载。</p>
      <template #footer>
        <template v-if="busy">
          <button class="btn" :disabled="pending || status.phase === 'cancelling'" @click="run(api.cancelUpdate)">取消下载</button>
          <button class="btn btn-primary" @click="visible = false">后台下载</button>
        </template>
        <template v-else>
          <button class="btn" @click="visible = false">稍后</button>
          <button v-if="status.phase === 'ready'" class="btn btn-primary" :disabled="pending" @click="run(api.installUpdate)">立即安装</button>
          <button v-else-if="release.asset && status.phase !== 'installing'" class="btn btn-primary"
            :disabled="pending" @click="run(api.startUpdate)">{{ status.phase === 'failed' ? '重新下载' : '下载更新' }}</button>
          <button v-else-if="!release.asset" class="btn btn-primary" :disabled="checking" @click="showUpdate(true)">
            {{ checking ? '正在检查' : '重新检查' }}
          </button>
        </template>
      </template>
    </Modal>
  </Teleport>
</template>

<style scoped>
.update-entry, .update-meta { display: flex; align-items: center; gap: 12px; }
.update-meta, .download-progress { color: var(--text-2); font-size: 12px; margin: 0; }
.update-error { overflow-wrap: anywhere; color: var(--danger); margin: 0; font-size: 13px; }
.release-notes {
  max-height: 240px;
  overflow: auto;
  padding: 12px;
  border: 1px solid var(--line);
  border-radius: 10px;
  white-space: pre-wrap;
  overflow-wrap: anywhere;
  font-size: 13px;
  line-height: 1.6;
}
.download-progress { display: grid; gap: 4px; }
progress { width: 100%; height: 8px; accent-color: var(--accent); }
</style>
