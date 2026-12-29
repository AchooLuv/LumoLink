<script setup lang="ts">
import { computed, onActivated, onDeactivated, ref, watch } from "vue";
import { invoke } from "@tauri-apps/api/core";
import { open } from "@tauri-apps/plugin-dialog";
import { type UnlistenFn } from "@tauri-apps/api/event";
import QRCode from "qrcode";
import { api, onAppEvent } from "../api";
import { copyText, toast } from "../toast";
import Icon from "../components/Icon.vue";
import Modal from "../components/Modal.vue";

type Device = { id: string; name: string; online: boolean };
type Transfer = { id: string; device: string; direction: "in" | "out"; kind: "file" | "text";
  name: string; size: number; state: "waiting" | "done" | "cancelled"; path?: string; created: number };
const devices = ref<Device[]>([]);
const records = ref<Transfer[]>([]);
const selected = ref("");
const folder = ref("");
const running = ref(false);
const code = ref("");
const qr = ref("");
const codeExpires = ref(0);
const busy = ref(false);
const clipboardOpen = ref(false);
const draft = ref("");
const revokeTarget = ref<Device | null>(null);
const confirmClear = ref(false);
const hasFinished = computed(() => records.value.some((item) => item.state !== "waiting"));
const target = computed(() => devices.value.find((device) => device.id === selected.value));
const deviceNames = computed(() => new Map(devices.value.map((device) => [device.id, device.name])));
let active = false;
let timer: ReturnType<typeof setInterval> | undefined;
let stopListening: UnlistenFn | undefined;
let generation = 0;
let refreshing: Promise<void> | undefined;
let refreshPending = false;
let reportRefreshError = false;

watch(devices, (list) => {
  if (!list.some((device) => device.id === selected.value)) selected.value = list[0]?.id ?? "";
});

function refresh(showError = false) {
  if (!active) return;
  refreshPending = true;
  reportRefreshError ||= showError;
  return refreshing ??= drainRefreshes();
}

async function drainRefreshes() {
  try {
    do {
      refreshPending = false;
      const showError = reportRefreshError;
      reportRefreshError = false;
      await refreshSnapshot(generation, showError);
    } while (active && refreshPending);
  } finally {
    refreshing = undefined;
  }
}

async function refreshSnapshot(activation: number, showError: boolean) {
  try {
    const [list, items, directory, status] = await Promise.all([
      invoke<Device[]>("transfer_devices"), invoke<Transfer[]>("transfer_records"),
      invoke<string>("transfer_receive_dir"), api.davStatus(),
    ]);
    if (!active || activation !== generation) return;
    devices.value = list;
    records.value = items;
    folder.value = directory;
    running.value = status.running;
  } catch (e) {
    if (showError && active && activation === generation) toast(String(e), "error");
  }
}

function closePair() {
  code.value = "";
  qr.value = "";
}

onActivated(async () => {
  active = true;
  const activation = ++generation;
  void refresh(true);
  timer = setInterval(() => {
    if (code.value && Date.now() >= codeExpires.value) closePair();
    void refresh();
  }, 5000);
  try {
    const unlisten = await onAppEvent((event) => {
      if (!active || activation !== generation) return;
      if (event.type === "transferDevicePaired") closePair();
      if (event.type === "transferChanged" || event.type === "transferDevicePaired") void refresh();
    });
    if (activation === generation) stopListening = unlisten;
    else unlisten();
  } catch (e) { if (active && activation === generation) toast(String(e), "error"); }
});
onDeactivated(() => {
  active = false;
  ++generation;
  refreshPending = false;
  reportRefreshError = false;
  clearInterval(timer);
  stopListening?.();
  stopListening = undefined;
  closePair();
});

async function action(work: () => Promise<void>) {
  if (busy.value) return;
  busy.value = true;
  try { await work(); }
  catch (e) { toast(String(e), "error"); }
  finally { busy.value = false; }
}

function pair() {
  return action(async () => {
    const value = await invoke<string>("transfer_pair_code");
    const image = await QRCode.toDataURL("lumolink:transfer:" + value, { width: 224, margin: 4 });
    if (!active) return;
    code.value = value;
    qr.value = image;
    codeExpires.value = Date.now() + 5 * 60_000;
  });
}

async function queue(device: Device, paths: string[], text: string | null) {
  const count = await invoke<number>("transfer_queue", { device: device.id, paths, text });
  toast(device.online ? "已开始发送" : text ? "文字已排队，设备上线后自动发送" : count + " 个文件已排队，设备上线后自动发送");
  await refresh();
}

function selectFiles() {
  const device = target.value;
  if (!device) return;
  return action(async () => {
    const paths = await open({ multiple: true, title: "选择要发送的文件" });
    if (!paths) return;
    await queue(device, Array.isArray(paths) ? paths : [paths], null);
  });
}

async function openText() {
  draft.value = "";
  clipboardOpen.value = true;
  try {
    const text = await navigator.clipboard.readText();
    if (clipboardOpen.value && !draft.value) draft.value = text;
  } catch { /* The user can paste into the focused text field. */ }
}

function sendText() {
  const device = target.value;
  if (!device || !draft.value) return;
  return action(async () => {
    await queue(device, [], draft.value);
    clipboardOpen.value = false;
    draft.value = "";
  });
}

function chooseFolder() {
  return action(async () => {
    const path = await open({ directory: true, defaultPath: folder.value || undefined, title: "选择互传接收目录" });
    if (typeof path !== "string") return;
    await invoke("transfer_save_dir", { path });
    folder.value = path;
    toast("接收目录已更新", "success");
  });
}

function revoke() {
  const device = revokeTarget.value;
  if (!device) return;
  return action(async () => {
    try { await invoke("transfer_revoke", { device: device.id }); }
    finally { revokeTarget.value = null; await refresh(); }
  });
}

function copyReceived(id: string) {
  return action(async () => copyText(await invoke<string>("transfer_read_text", { id }), "已复制收到的文本"));
}

function cancel(id: string) {
  return action(async () => { await invoke("transfer_cancel", { id }); await refresh(); });
}

function clearHistory() {
  return action(async () => {
    await invoke("transfer_clear_history");
    confirmClear.value = false;
    await refresh(true);
    toast("传输记录已清空", "success");
  });
}

function rebuildShortcut(device: Device) {
  return action(async () => {
    await invoke("transfer_shortcut", { device: device.id });
    toast("已添加到 Windows「发送到」", "success");
  });
}

function sizeLabel(bytes: number) {
  if (bytes < 1024) return bytes + " B";
  if (bytes < 1024 ** 2) return (bytes / 1024).toFixed(1) + " KB";
  if (bytes < 1024 ** 3) return (bytes / 1024 ** 2).toFixed(1) + " MB";
  return (bytes / 1024 ** 3).toFixed(2) + " GB";
}
</script>

<template>
  <div class="transfer-page">
    <header class="transfer-heading">
      <div><h1>文件互传</h1><p>在电脑与 Android 设备之间发送文件、文字和链接</p></div>
      <button class="btn" :disabled="busy || !running" @click="pair"><Icon name="qr" /> 手动配对</button>
    </header>
    <p v-if="!running" class="notice">请在「共享」页开启 WebDAV。待发送文件会保留在队列里。</p>
    <div class="transfer-grid">
      <section class="transfer-card" aria-label="设备">
        <h2>设备</h2>
        <p v-if="!devices.length">Android 登录新版 WebDAV 后会自动连接。旧版 Android 可使用手动配对。</p>
        <div v-for="device in devices" :key="device.id" class="device-row">
          <button class="btn device-option" :aria-pressed="selected === device.id" @click="selected = device.id">
            <Icon name="phone" /><span class="truncate">{{ device.name }}</span>
            <span class="presence" :class="{ online: device.online }">{{ device.online ? "在线" : "离线" }}</span>
          </button>
          <button class="btn" :disabled="busy" @click="rebuildShortcut(device)">添加到发送到</button>
          <button class="btn" :disabled="busy" :aria-label="'取消配对 ' + device.name" title="取消配对" @click="revokeTarget = device"><Icon name="x" :size="16" /></button>
        </div>
        <div v-if="target" class="actions">
          <button class="btn btn-primary" :disabled="busy" @click="selectFiles"><Icon name="folder" /> 选择文件</button>
          <button class="btn" :disabled="busy" @click="openText"><Icon name="copy" /> 发送剪贴板</button>
        </div>
      </section>
      <section class="transfer-card" aria-label="接收目录">
        <h2>接收目录</h2>
        <p class="saved-path">{{ folder }}</p>
        <div class="actions">
          <button class="btn" :disabled="busy" @click="chooseFolder"><Icon name="folder" /> 更改目录</button>
          <button class="btn" :disabled="busy" @click="action(() => invoke<void>('transfer_open_dir'))">打开目录</button>
        </div>
        <p>收到同名文件时，将自动重命名并保留两份。</p>
      </section>
    </div>
    <section class="transfer-card" aria-label="传输记录">
      <div class="record-heading">
        <h2>传输记录</h2>
        <button class="btn" :disabled="busy || !hasFinished" @click="confirmClear = true">清空记录</button>
      </div>
      <p v-if="!records.length">还没有传输记录。可以在资源管理器中右键文件，选择「发送到」和目标设备。</p>
      <div v-for="item in records" :key="item.device + '/' + item.direction + '/' + item.id" class="record">
        <Icon :name="item.direction === 'in' ? 'download' : 'transfer'" />
        <div class="record-main">
          <div class="truncate" :title="item.name">{{ item.name }}</div>
          <p>{{ item.direction === "in" ? "接收" : "发送" }} · {{ deviceNames.get(item.device) || "已移除设备" }} · {{ sizeLabel(item.size) }} · {{ new Date(item.created).toLocaleString() }}</p>
        </div>
        <span class="presence" :class="{ online: item.state === 'done' }">{{ item.state === "done" ? "已送达" : item.state === "cancelled" ? "已取消" : "等待送达" }}</span>
        <button v-if="item.direction === 'out' && item.state === 'waiting'" class="btn" :disabled="busy" @click="cancel(item.id)">取消</button>
        <button v-if="item.direction === 'in' && item.state === 'done' && item.kind === 'text'" class="btn" :disabled="busy" @click="copyReceived(item.id)">复制文本</button>
        <button v-else-if="item.direction === 'in' && item.path" class="btn" :disabled="busy" @click="action(() => api.openInExplorer(item.path!))">查看文件</button>
      </div>
    </section>
    <Modal v-if="code" title="配对 Android 设备" :width="400" @close="closePair">
      <div class="pair-box">
        <img :src="qr" alt="文件互传配对二维码" width="224" height="224" />
        <p>在 Android 的「设置 → 文件互传」扫码，或粘贴配对码。配对码 5 分钟内有效，仅可使用一次。</p>
      </div>
      <template #footer><button class="btn" @click="copyText(code, '已复制配对码')"><Icon name="copy" /> 复制配对码</button></template>
    </Modal>
    <Modal v-if="clipboardOpen" title="发送文字或链接" :width="450" @close="clipboardOpen = false; draft = ''">
      <textarea v-model="draft" class="draft" rows="5" aria-label="要发送的文字" placeholder="粘贴要发送的内容" />
      <template #footer>
        <button class="btn" @click="clipboardOpen = false; draft = ''">取消</button>
        <button class="btn btn-primary" :disabled="busy || !draft || !target" @click="sendText">发送</button>
      </template>
    </Modal>
    <Modal v-if="revokeTarget" title="取消配对" :width="400" @close="revokeTarget = null">
      <p>移除「{{ revokeTarget.name }}」后，该设备的待发送任务会取消，已保存的文件会保留。</p>
      <template #footer>
        <button class="btn" @click="revokeTarget = null">返回</button>
        <button class="btn btn-danger" :disabled="busy" @click="revoke">取消配对</button>
      </template>
    </Modal>
    <Modal v-if="confirmClear" title="清空传输记录？" :width="400" @close="!busy && (confirmClear = false)">
      <p>将清空本机已完成和已取消的记录。进行中或待发送的任务、已保存的文件都会保留。</p>
      <template #footer>
        <button class="btn" :disabled="busy" @click="confirmClear = false">返回</button>
        <button class="btn btn-danger" :disabled="busy" @click="clearHistory">清空记录</button>
      </template>
    </Modal>
  </div>
</template>

<style scoped>
.transfer-page { height: 100%; overflow: auto; display: flex; flex-direction: column; gap: 16px; padding: 28px; }
.transfer-heading, .device-row, .record, .record-heading { display: flex; align-items: center; gap: 10px; }
.transfer-heading, .record-heading { justify-content: space-between; }
h1, h2, p { margin: 0; }
h1 { font-size: 24px; }
h2 { font-size: 15px; }
p, .presence { color: var(--text-2); font-size: 12px; line-height: 1.65; }
.transfer-heading p { margin-top: 4px; }
.transfer-grid { display: grid; grid-template-columns: minmax(0, 3fr) minmax(0, 2fr); gap: 16px; }
.transfer-card { display: flex; flex-direction: column; gap: 12px; padding: 18px; border: 1px solid var(--line); border-radius: 16px; background: var(--rail-bg); }
.notice { border: 1px solid var(--line); border-radius: 12px; padding: 10px 14px; }
.actions { display: flex; flex-wrap: wrap; gap: 8px; }
.device-option { flex: 1; min-width: 0; justify-content: flex-start; }
.device-option[aria-pressed="true"] { background: var(--nav-active); color: var(--nav-active-ink); }
.device-option .presence { margin-left: auto; }
.presence { white-space: nowrap; }
.presence.online { color: var(--nav-active-ink); }
.saved-path { overflow-wrap: anywhere; }
.record { padding-top: 10px; border-top: 1px solid var(--line); }
.record-main { flex: 1; min-width: 0; }
.truncate { white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
.pair-box { display: grid; justify-items: center; gap: 12px; text-align: center; }
.pair-box img { border-radius: 10px; }
.draft { width: 100%; resize: vertical; padding: 10px; border: 1px solid var(--line); border-radius: 10px; background: var(--rail-bg); color: var(--text-1); font: inherit; }
@media (max-width: 1050px) { .transfer-grid { grid-template-columns: minmax(0, 1fr); } }
</style>
