<script setup lang="ts">
import { onMounted, ref, watch } from "vue";
import QRCode from "qrcode";
import { api, type Account, type DavStatus } from "../api";
import { copyText, toast } from "../toast";
import Icon from "../components/Icon.vue";
import Modal from "../components/Modal.vue";

const status = ref<DavStatus>({ running: false, port: null, urls: [] });
const accounts = ref<Account[]>([]);
const portInput = ref(Number(localStorage.getItem("lumo.davPort") || 5180));
const busy = ref(false);
const loading = ref(true);
const qr = ref("");

const modalOpen = ref(false);
const editing = ref<Account | null>(null);
const form = ref({ username: "", password: "", canWrite: false, enabled: true });
const saving = ref(false);
const deleteTarget = ref<Account | null>(null);
const deleting = ref(false);

async function refresh() {
  try {
    const [s, a] = await Promise.all([api.davStatus(), api.listAccounts()]);
    status.value = s;
    accounts.value = a;
    if (s.running && s.port) portInput.value = s.port;
    await renderQr();
  } catch (e) {
    toast(String(e), "error");
  } finally {
    loading.value = false;
  }
}

async function renderQr() {
  const url = status.value.urls[0];
  if (!url) {
    qr.value = "";
    return;
  }
  try {
    qr.value = await QRCode.toDataURL(url, {
      margin: 1,
      width: 232,
      color: { dark: "#0b0c12", light: "#ffffff" },
    });
  } catch {
    qr.value = "";
  }
}

watch(() => status.value.urls.join("|"), () => void renderQr());

async function toggle() {
  if (busy.value) return;
  busy.value = true;
  try {
    if (status.value.running) {
      status.value = await api.davStop();
      toast("已停止 WebDAV 共享");
    } else {
      const port = Math.floor(Number(portInput.value) || 0);
      if (port < 1024 || port > 65535) {
        toast("端口需在 1024–65535 之间", "error");
        return;
      }
      localStorage.setItem("lumo.davPort", String(port));
      status.value = await api.davStart(port);
      toast("WebDAV 共享已开启", "success");
    }
    await renderQr();
  } catch (e) {
    toast(String(e), "error");
  } finally {
    busy.value = false;
  }
}

async function applyPort() {
  if (busy.value) return;
  const port = Math.floor(Number(portInput.value) || 0);
  if (port < 1024 || port > 65535) {
    toast("端口需在 1024–65535 之间", "error");
    return;
  }
  busy.value = true;
  try {
    localStorage.setItem("lumo.davPort", String(port));
    status.value = await api.davStart(port);
    toast(`已重启，监听端口 ${port}`, "success");
    await renderQr();
  } catch (e) {
    toast(String(e), "error");
  } finally {
    busy.value = false;
  }
}

function openAdd() {
  editing.value = null;
  form.value = { username: "", password: "", canWrite: false, enabled: true };
  modalOpen.value = true;
}

function openEdit(a: Account) {
  editing.value = a;
  form.value = { username: a.username, password: "", canWrite: a.canWrite, enabled: a.enabled };
  modalOpen.value = true;
}

async function submitAccount() {
  if (saving.value) return;
  if (!form.value.username.trim()) {
    toast("请输入用户名", "error");
    return;
  }
  if (!editing.value && !form.value.password) {
    toast("请设置密码", "error");
    return;
  }
  saving.value = true;
  try {
    accounts.value = await api.saveAccount({
      id: editing.value?.id ?? null,
      username: form.value.username.trim(),
      password: form.value.password || null,
      canWrite: form.value.canWrite,
      enabled: form.value.enabled,
    });
    modalOpen.value = false;
    toast(editing.value ? "账号已更新" : "账号已创建", "success");
  } catch (e) {
    toast(String(e), "error");
  } finally {
    saving.value = false;
  }
}

async function confirmDelete() {
  if (!deleteTarget.value || deleting.value) return;
  deleting.value = true;
  try {
    accounts.value = await api.deleteAccount(deleteTarget.value.id);
    deleteTarget.value = null;
    toast("账号已删除", "success");
  } catch (e) {
    toast(String(e), "error");
  } finally {
    deleting.value = false;
  }
}

onMounted(() => void refresh());
</script>

<template>
  <div class="page-scroll">
    <div class="wrap">
      <header class="pg-head">
        <div>
          <h1>共享</h1>
          <p>WebDAV · 同一 Wi-Fi 下的手机、平板、电视与电脑可直接访问你的图片和视频</p>
        </div>
      </header>

      <section class="hero" :class="{ on: status.running }">
        <div class="hero-main">
          <div class="hero-icon">
            <Icon name="wifi" :size="26" />
          </div>
          <div class="hero-text">
            <div class="hero-title">
              <h2>WebDAV 服务</h2>
              <span class="state" :class="{ on: status.running }">
                <span class="state-dot" />{{ status.running ? "运行中" : "未开启" }}
              </span>
            </div>
            <p v-if="status.running">
              正在监听端口 <b class="num">{{ status.port }}</b>，同一局域网内的设备可通过下方地址访问全部已配置的根目录。
            </p>
            <p v-else>开启后，其它设备可通过 WebDAV 客户端浏览、播放与下载图库和视频库中的文件。</p>
          </div>
          <button class="switch" :class="{ on: status.running }" :disabled="busy" @click="toggle" />
        </div>

        <Transition name="expand">
          <div v-if="status.running" class="hero-detail">
            <div class="url-list">
              <div v-for="u in status.urls" :key="u" class="url-row">
                <span class="url-text num">{{ u }}</span>
                <button class="btn btn-sm" @click="copyText(u, '地址已复制')">
                  <Icon name="copy" :size="13" /> 复制
                </button>
              </div>
              <div v-if="!status.urls.length" class="url-empty">
                未检测到局域网 IPv4 地址，请确认设备已连接 Wi-Fi 或网线。
              </div>
              <div class="port-row">
                <span class="lbl">端口</span>
                <input v-model.number="portInput" class="input num" type="number" min="1024" max="65535" />
                <button
                  v-if="status.port !== portInput"
                  class="btn btn-sm"
                  :disabled="busy"
                  @click="applyPort"
                >
                  重启并应用
                </button>
                <span v-else class="hint">修改端口后需重启服务</span>
              </div>
            </div>
            <div class="qr-box">
              <img v-if="qr" :src="qr" alt="WebDAV 二维码" draggable="false" />
              <div v-else class="qr-ph"><Icon name="qr" :size="34" /></div>
              <span>扫码添加服务器</span>
            </div>
          </div>
        </Transition>
        <div v-if="!status.running" class="hero-idle">
          <div class="port-row">
            <span class="lbl">端口</span>
            <input v-model.number="portInput" class="input num" type="number" min="1024" max="65535" />
            <span class="hint">默认 5180，开启后显示访问地址与二维码</span>
          </div>
        </div>
      </section>

      <div class="cols">
        <section class="card accounts">
          <header class="card-head">
            <div>
              <h3>访问账号</h3>
              <p>连接 WebDAV 时使用 Basic 认证；密码以 Argon2 哈希保存在本机。</p>
            </div>
            <button class="btn btn-primary btn-sm" @click="openAdd">
              <Icon name="plus" :size="14" /> 添加账号
            </button>
          </header>

          <div v-if="loading" class="card-empty"><span class="spinner" /></div>
          <div v-else-if="!accounts.length" class="card-empty">
            <div class="empty-ic"><Icon name="user" :size="22" /></div>
            <p>还没有账号。添加一个只读账号，手机上的播放器就能直接连接了。</p>
          </div>
          <div v-else class="acc-list">
            <div v-for="a in accounts" :key="a.id" class="acc-row" :class="{ disabled: !a.enabled }">
              <div class="avatar">{{ a.username.slice(0, 1).toUpperCase() }}</div>
              <div class="acc-main">
                <div class="acc-name">{{ a.username }}</div>
                <div class="acc-tags">
                  <span class="tag" :class="a.canWrite ? 'write' : 'read'">{{ a.canWrite ? "读写" : "只读" }}</span>
                  <span v-if="!a.enabled" class="tag off">已停用</span>
                </div>
              </div>
              <button class="icon-btn" @click="openEdit(a)"><Icon name="edit" :size="16" /></button>
              <button class="icon-btn danger" @click="deleteTarget = a"><Icon name="trash" :size="16" /></button>
            </div>
          </div>
        </section>

        <section class="card guide">
          <header class="card-head">
            <div>
              <h3>使用说明</h3>
              <p>几条值得先知道的事。</p>
            </div>
          </header>
          <ul class="tips">
            <li>
              <span class="tip-ic"><Icon name="folder" :size="15" /></span>
              <div><b>目录结构</b>每个根目录以文件夹名挂载在根路径下，保持真实磁盘层级，不生成缩略图。</div>
            </li>
            <li>
              <span class="tip-ic"><Icon name="monitor" :size="15" /></span>
              <div><b>手机 / 电视</b>Infuse、VLC、nPlayer、ES 文件浏览器等添加「WebDAV」服务器并填写地址即可。</div>
            </li>
            <li>
              <span class="tip-ic"><Icon name="lock" :size="15" /></span>
              <div><b>只读 / 读写</b>只读账号仅可浏览、播放、下载；读写账号可上传、新建文件夹、重命名与删除。</div>
            </li>
            <li>
              <span class="tip-ic"><Icon name="info" :size="15" /></span>
              <div><b>Windows 资源管理器</b>默认禁止明文 HTTP 的 Basic 认证，需先开启 <code>BasicAuthLevel</code>；其它客户端不受影响。</div>
            </li>
            <li>
              <span class="tip-ic"><Icon name="wifi" :size="15" /></span>
              <div><b>仅限可信局域网</b>当前版本使用明文 HTTP，请只在家庭 / 可信 Wi-Fi 下开启，首次开启会触发防火墙授权提示。</div>
            </li>
          </ul>
        </section>
      </div>
    </div>

    <Modal v-if="modalOpen" :title="editing ? '编辑账号' : '添加账号'" @close="modalOpen = false">
      <div class="field">
        <label>用户名</label>
        <input v-model="form.username" class="input" placeholder="例如：living-room" spellcheck="false" autocomplete="off" />
      </div>
      <div class="field">
        <label>{{ editing ? "新密码（留空则不修改）" : "密码" }}</label>
        <input v-model="form.password" class="input" type="password" :placeholder="editing ? '不修改请留空' : '设置一个连接密码'" autocomplete="new-password" />
      </div>
      <div class="field">
        <label>权限</label>
        <div class="seg">
          <button :class="{ active: !form.canWrite }" @click="form.canWrite = false">
            <Icon name="eye" :size="15" /> 只读
          </button>
          <button :class="{ active: form.canWrite }" @click="form.canWrite = true">
            <Icon name="edit" :size="15" /> 读写
          </button>
        </div>
      </div>
      <div class="row-between">
        <div>
          <div class="lbl-main">启用账号</div>
          <div class="lbl-sub">停用后该账号无法通过认证</div>
        </div>
        <button class="switch" :class="{ on: form.enabled }" @click="form.enabled = !form.enabled" />
      </div>
      <template #footer>
        <button class="btn" @click="modalOpen = false">取消</button>
        <button class="btn btn-primary" :disabled="saving" @click="submitAccount">
          <span v-if="saving" class="spinner" style="width: 13px; height: 13px" />
          {{ editing ? "保存" : "创建账号" }}
        </button>
      </template>
    </Modal>

    <Modal v-if="deleteTarget" title="删除账号" :width="400" @close="deleteTarget = null">
      <p class="confirm-text">
        确定删除账号 <b>{{ deleteTarget.username }}</b> 吗？正在使用该账号的设备将立即失去访问权限。
      </p>
      <template #footer>
        <button class="btn" @click="deleteTarget = null">取消</button>
        <button class="btn btn-danger" :disabled="deleting" @click="confirmDelete">删除</button>
      </template>
    </Modal>
  </div>
</template>

<style scoped>
.page-scroll {
  height: 100%;
  overflow-y: auto;
  padding: 28px 30px 48px;
}
.wrap {
  max-width: 1080px;
  margin: 0 auto;
}
.pg-head {
  margin-bottom: 22px;
}
.pg-head h1 {
  margin: 0 0 6px;
  font-size: 24px;
  font-weight: 700;
  letter-spacing: 0.01em;
}
.pg-head p {
  margin: 0;
  color: var(--text-2);
  font-size: 13px;
}
.hero {
  position: relative;
  border-radius: 22px;
  padding: 22px 24px;
  background: var(--hero-bg);
  border: 1px solid var(--line);
  box-shadow: var(--shadow-1);
  transition: box-shadow var(--dur-4) var(--ease), border-color var(--dur-4) var(--ease);
  overflow: hidden;
}
.hero::before {
  content: "";
  position: absolute;
  inset: -40% -10% auto auto;
  width: 460px;
  height: 460px;
  border-radius: 50%;
  background: var(--grad);
  filter: blur(110px);
  opacity: 0;
  transition: opacity 600ms var(--ease);
  pointer-events: none;
}
.hero.on {
  border-color: rgba(139, 140, 248, 0.42);
  box-shadow: 0 0 0 1px rgba(139, 140, 248, 0.16), 0 24px 70px rgba(89, 60, 180, 0.28);
}
.hero.on::before {
  opacity: 0.22;
}
.hero-main {
  position: relative;
  display: flex;
  align-items: center;
  gap: 16px;
}
.hero-icon {
  width: 56px;
  height: 56px;
  flex: none;
  border-radius: 18px;
  display: grid;
  place-items: center;
  color: var(--text-1);
  background: var(--surface-tile);
  border: 1px solid var(--line);
  transition: all var(--dur-4) var(--ease);
}
.hero.on .hero-icon {
  color: var(--on-grad);
  background: var(--grad);
  border-color: transparent;
  box-shadow: 0 8px 28px rgba(139, 92, 246, 0.5);
}
.hero-text {
  flex: 1;
  min-width: 0;
}
.hero-title {
  display: flex;
  align-items: center;
  gap: 10px;
  margin-bottom: 4px;
}
.hero-title h2 {
  margin: 0;
  font-size: 17px;
  font-weight: 650;
}
.state {
  display: inline-flex;
  align-items: center;
  gap: 6px;
  height: 22px;
  padding: 0 9px;
  border-radius: 999px;
  font-size: 11px;
  font-weight: 600;
  color: var(--text-2);
  background: var(--surface-tile);
  border: 1px solid var(--line);
}
.state-dot {
  width: 6px;
  height: 6px;
  border-radius: 50%;
  background: var(--text-3);
}
.state.on {
  color: var(--state-on-text);
  border-color: rgba(52, 211, 153, 0.4);
  background: rgba(52, 211, 153, 0.12);
}
.state.on .state-dot {
  background: #34d399;
  box-shadow: 0 0 8px #34d399;
  animation: pulseGlow 1.6s ease-in-out infinite;
}
.hero-text p {
  margin: 0;
  font-size: 12.5px;
  color: var(--text-2);
  line-height: 1.6;
}
.hero-text p b {
  color: var(--accent-1);
}
.hero-detail {
  position: relative;
  display: flex;
  gap: 22px;
  align-items: flex-start;
  margin-top: 20px;
  padding-top: 18px;
  border-top: 1px solid var(--line);
}
.url-list {
  flex: 1;
  min-width: 0;
  display: flex;
  flex-direction: column;
  gap: 8px;
}
.url-row {
  display: flex;
  align-items: center;
  gap: 10px;
  padding: 8px 10px 8px 14px;
  border-radius: 12px;
  background: var(--surface-tile);
  border: 1px solid var(--line);
}
.url-text {
  flex: 1;
  min-width: 0;
  font-size: 13.5px;
  font-weight: 600;
  letter-spacing: 0.01em;
  color: var(--text-1);
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
  user-select: text;
}
.url-empty {
  font-size: 12.5px;
  color: var(--warn-text);
  padding: 8px 0;
}
.port-row {
  display: flex;
  align-items: center;
  gap: 9px;
  margin-top: 6px;
  flex-wrap: wrap;
}
.port-row .lbl {
  font-size: 12px;
  color: var(--text-2);
}
.port-row .input {
  width: 96px;
  height: 30px;
  font-size: 12.5px;
}
.port-row .hint {
  font-size: 11.5px;
  color: var(--text-3);
}
.qr-box {
  flex: none;
  display: flex;
  flex-direction: column;
  align-items: center;
  gap: 7px;
  padding: 10px;
  border-radius: 16px;
  background: var(--surface-tile);
  border: 1px solid var(--line);
}
.qr-box img,
.qr-ph {
  width: 132px;
  height: 132px;
  border-radius: 10px;
  background: #fff;
  display: block;
  object-fit: contain;
}
.qr-ph {
  display: grid;
  place-items: center;
  color: #0b0c12;
}
.qr-box span {
  font-size: 11px;
  color: var(--text-2);
  letter-spacing: 0.04em;
}
.hero-idle {
  position: relative;
  margin-top: 16px;
  padding-top: 14px;
  border-top: 1px solid var(--line);
}
.expand-enter-active,
.expand-leave-active {
  transition: opacity 300ms var(--ease), transform 300ms var(--ease);
}
.expand-enter-from,
.expand-leave-to {
  opacity: 0;
  transform: translateY(-8px);
}
.cols {
  display: grid;
  grid-template-columns: 1.25fr 1fr;
  gap: 16px;
  margin-top: 16px;
  align-items: start;
}
@media (max-width: 980px) {
  .cols {
    grid-template-columns: 1fr;
  }
}
.card {
  border-radius: 20px;
  background: var(--surface-card);
  border: 1px solid var(--line);
  padding: 20px 20px 18px;
  backdrop-filter: blur(20px);
}
.card-head {
  display: flex;
  align-items: flex-start;
  justify-content: space-between;
  gap: 12px;
  margin-bottom: 14px;
}
.card-head h3 {
  margin: 0 0 3px;
  font-size: 15px;
  font-weight: 650;
}
.card-head p {
  margin: 0;
  font-size: 12px;
  color: var(--text-3);
  line-height: 1.55;
}
.card-empty {
  display: flex;
  flex-direction: column;
  align-items: center;
  justify-content: center;
  gap: 10px;
  padding: 34px 20px;
  color: var(--text-3);
  font-size: 12.5px;
  text-align: center;
}
.card-empty p {
  margin: 0;
  max-width: 320px;
  line-height: 1.7;
}
.empty-ic {
  width: 46px;
  height: 46px;
  border-radius: 50%;
  display: grid;
  place-items: center;
  background: var(--surface-tile);
  border: 1px solid var(--line);
  color: var(--text-2);
}
.acc-list {
  display: flex;
  flex-direction: column;
  gap: 6px;
}
.acc-row {
  display: flex;
  align-items: center;
  gap: 10px;
  padding: 9px 8px 9px 10px;
  border-radius: 14px;
  background: var(--surface-tile);
  border: 1px solid transparent;
  transition: background var(--dur-2) var(--ease), border-color var(--dur-2) var(--ease);
}
.acc-row:hover {
  background: var(--surface-tile-hover);
  border-color: var(--line);
}
.acc-row.disabled {
  opacity: 0.55;
}
.avatar {
  width: 36px;
  height: 36px;
  flex: none;
  border-radius: 12px;
  display: grid;
  place-items: center;
  font-weight: 700;
  font-size: 14px;
  color: var(--on-grad);
  background: var(--grad);
}
.acc-main {
  flex: 1;
  min-width: 0;
}
.acc-name {
  font-size: 13.5px;
  font-weight: 600;
  white-space: nowrap;
  overflow: hidden;
  text-overflow: ellipsis;
}
.acc-tags {
  display: flex;
  gap: 5px;
  margin-top: 3px;
}
.tag {
  display: inline-flex;
  align-items: center;
  height: 19px;
  padding: 0 7px;
  border-radius: 999px;
  font-size: 10.5px;
  font-weight: 600;
  letter-spacing: 0.02em;
}
.tag.read {
  color: var(--tag-read-text);
  background: var(--tag-read-bg);
  border: 1px solid var(--tag-read-border);
}
.tag.write {
  color: var(--tag-write-text);
  background: var(--tag-write-bg);
  border: 1px solid var(--tag-write-border);
}
.tag.off {
  color: var(--text-3);
  background: var(--surface-strong);
  border: 1px solid var(--line);
}
.icon-btn.danger:hover {
  color: var(--danger-text);
  background: var(--danger-bg-hover);
}
.tips {
  list-style: none;
  margin: 0;
  padding: 0;
  display: flex;
  flex-direction: column;
  gap: 13px;
}
.tips li {
  display: flex;
  gap: 10px;
  font-size: 12.5px;
  color: var(--text-2);
  line-height: 1.65;
}
.tips b {
  color: var(--text-1);
  font-weight: 600;
  margin-right: 6px;
}
.tip-ic {
  flex: none;
  width: 26px;
  height: 26px;
  border-radius: 8px;
  display: grid;
  place-items: center;
  color: var(--accent-1);
  background: var(--tag-read-bg);
  border: 1px solid var(--tag-read-border);
  margin-top: 1px;
}
.tips code {
  font-family: var(--mono);
  font-size: 11.5px;
  padding: 1px 5px;
  border-radius: 5px;
  background: var(--surface-strong);
  color: var(--text-1);
}
.seg {
  display: flex;
  gap: 4px;
  padding: 3px;
  border-radius: 11px;
  background: var(--surface-tile);
  border: 1px solid var(--line);
}
.seg button {
  flex: 1;
  height: 32px;
  border-radius: 8px;
  display: inline-flex;
  align-items: center;
  justify-content: center;
  gap: 6px;
  font-size: 12.5px;
  color: var(--text-2);
  transition: all var(--dur-2) var(--ease);
}
.seg button.active {
  color: var(--text-1);
  background: rgba(139, 92, 246, 0.22);
  box-shadow: inset 0 0 0 1px rgba(139, 140, 248, 0.45);
}
.row-between {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 14px;
  padding: 2px 0;
}
.lbl-main {
  font-size: 13px;
  font-weight: 500;
}
.lbl-sub {
  font-size: 11.5px;
  color: var(--text-3);
  margin-top: 2px;
}
.confirm-text {
  margin: 0;
  font-size: 13px;
  line-height: 1.7;
  color: var(--text-2);
}
.confirm-text b {
  color: var(--text-1);
}
</style>
