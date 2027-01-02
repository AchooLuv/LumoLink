<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, onMounted, ref } from "vue";
import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import Icon from "./components/Icon.vue";
import {
  clampRect,
  contains,
  moveRect,
  rectBetween,
  resizeRect,
  type CaptureRect,
  type Point,
} from "./captureGeometry";
import { saveScreenshot } from "./screenshotActions";

interface Capture {
  image: string;
  x: number;
  y: number;
  width: number;
  height: number;
  windows: CaptureRect[];
}
type Tool =
  "select" | "rectangle" | "ellipse" | "arrow" | "brush" | "text" | "mosaic";
interface Mark {
  tool: Tool;
  points: Point[];
  color: string;
  width: number;
  text?: string;
}
const canvas = ref<HTMLCanvasElement | null>(null),
  magnifier = ref<HTMLCanvasElement | null>(null),
  textInput = ref<HTMLTextAreaElement | null>(null);
const capture = ref<Capture | null>(null),
  selection = ref<CaptureRect | null>(null),
  chosen = ref(false),
  tool = ref<Tool>("select");
const color = ref("#f472b6"),
  stroke = ref(3),
  marks = ref<Mark[]>([]),
  redoMarks = ref<Mark[]>([]),
  text = ref(""),
  textPoint = ref<Point | null>(null);
const busy = ref(false),
  error = ref(""),
  cursor = ref<Point>({ x: 0, y: 0 }),
  viewport = ref({ width: window.innerWidth, height: window.innerHeight });
let bitmap: HTMLImageElement | null = null,
  unlisten: UnlistenFn | undefined,
  frame = 0;
let drag: {
  mode: "select" | "move" | "resize" | "draw";
  start: Point;
  rect: CaptureRect | null;
  handle?: string;
  mark?: Mark;
} | null = null;
const scale = computed(() =>
  capture.value ? viewport.value.width / capture.value.width : 1,
);
const scaleY = computed(() =>
  capture.value ? viewport.value.height / capture.value.height : 1,
);
const box = computed(() => {
  const r = selection.value;
  return r
    ? {
        left: r.x * scale.value + "px",
        top: r.y * scaleY.value + "px",
        width: r.width * scale.value + "px",
        height: r.height * scaleY.value + "px",
      }
    : {};
});
const toolbarStyle = computed(() => {
  const r = selection.value;
  if (!r) return {};
  const width = Math.min(570, viewport.value.width - 24);
  const bottom = (r.y + r.height) * scaleY.value;
  return {
    left:
      Math.max(
        12,
        Math.min(
          viewport.value.width - width - 12,
          (r.x + r.width) * scale.value - width,
        ),
      ) + "px",
    top:
      (bottom + 106 < viewport.value.height
        ? bottom + 12
        : Math.max(8, r.y * scaleY.value - 106)) + "px",
    width: width + "px",
  };
});
const textStyle = computed(() =>
  textPoint.value
    ? {
        left: textPoint.value.x * scale.value + "px",
        top: textPoint.value.y * scaleY.value + "px",
        color: color.value,
        fontSize: Math.max(18, stroke.value * 6) + "px",
      }
    : {},
);
const tools: { name: Tool; label: string }[] = [
  { name: "select", label: "移动选区" },
  { name: "rectangle", label: "矩形" },
  { name: "ellipse", label: "椭圆" },
  { name: "arrow", label: "箭头" },
  { name: "brush", label: "画笔" },
  { name: "text", label: "文字" },
  { name: "mosaic", label: "马赛克" },
];
function point(e: PointerEvent): Point {
  return {
    x: Math.max(0, Math.min(capture.value!.width, e.clientX / scale.value)),
    y: Math.max(0, Math.min(capture.value!.height, e.clientY / scaleY.value)),
  };
}
function paint(mark: Mark, ctx: CanvasRenderingContext2D) {
  const a = mark.points[0],
    b = mark.points[mark.points.length - 1],
    r = rectBetween(a, b);
  ctx.strokeStyle = mark.color;
  ctx.fillStyle = mark.color;
  ctx.lineWidth = mark.width;
  ctx.lineCap = "round";
  ctx.lineJoin = "round";
  ctx.beginPath();
  if (mark.tool === "rectangle") ctx.rect(r.x, r.y, r.width, r.height);
  else if (mark.tool === "ellipse")
    ctx.ellipse(
      r.x + r.width / 2,
      r.y + r.height / 2,
      r.width / 2,
      r.height / 2,
      0,
      0,
      Math.PI * 2,
    );
  else if (mark.tool === "brush") {
    mark.points.forEach((p, i) =>
      i ? ctx.lineTo(p.x, p.y) : ctx.moveTo(p.x, p.y),
    );
  } else if (mark.tool === "arrow") {
    const angle = Math.atan2(b.y - a.y, b.x - a.x),
      size = Math.max(12, mark.width * 4);
    ctx.moveTo(a.x, a.y);
    ctx.lineTo(b.x, b.y);
    ctx.moveTo(
      b.x - size * Math.cos(angle - 0.5),
      b.y - size * Math.sin(angle - 0.5),
    );
    ctx.lineTo(b.x, b.y);
    ctx.lineTo(
      b.x - size * Math.cos(angle + 0.5),
      b.y - size * Math.sin(angle + 0.5),
    );
  } else if (mark.tool === "text") {
    ctx.font =
      Math.max(18 / scale.value, mark.width * 6) +
      'px "Segoe UI", "Microsoft YaHei UI",sans-serif';
    ctx.textBaseline = "top";
    (mark.text || "")
      .split("\n")
      .forEach((line, i) =>
        ctx.fillText(
          line,
          a.x,
          a.y + i * Math.max(24 / scale.value, mark.width * 8),
        ),
      );
  } else if (mark.tool === "mosaic" && r.width >= 1 && r.height >= 1) {
    const small = document.createElement("canvas"),
      block = Math.max(8, mark.width * 4);
    small.width = Math.max(1, Math.ceil(r.width / block));
    small.height = Math.max(1, Math.ceil(r.height / block));
    small
      .getContext("2d")!
      .drawImage(
        ctx.canvas,
        r.x,
        r.y,
        r.width,
        r.height,
        0,
        0,
        small.width,
        small.height,
      );
    ctx.imageSmoothingEnabled = false;
    ctx.drawImage(
      small,
      0,
      0,
      small.width,
      small.height,
      r.x,
      r.y,
      r.width,
      r.height,
    );
    ctx.imageSmoothingEnabled = true;
  }
  ctx.stroke();
}
function render() {
  if (!bitmap || !canvas.value || !capture.value) return;
  const ctx = canvas.value.getContext("2d")!;
  ctx.clearRect(0, 0, ctx.canvas.width, ctx.canvas.height);
  ctx.drawImage(bitmap, 0, 0);
  ctx.save();
  if (selection.value) {
    const r = selection.value;
    ctx.beginPath();
    ctx.rect(r.x, r.y, r.width, r.height);
    ctx.clip();
  }
  for (const mark of marks.value) paint(mark, ctx);
  if (drag?.mark) paint(drag.mark, ctx);
  ctx.restore();
}
function schedule() {
  if (!frame)
    frame = requestAnimationFrame(() => {
      frame = 0;
      render();
    });
}
async function load() {
  capture.value = await invoke<Capture | null>("screenshot_load");
  if (!capture.value) return;
  chosen.value = false;
  selection.value = null;
  marks.value = [];
  redoMarks.value = [];
  tool.value = "select";
  error.value = "";
  textPoint.value = null;
  drag = null;
  bitmap = new Image();
  bitmap.src = "data:image/png;base64," + capture.value.image;
  await bitmap.decode();
  await nextTick();
  onResize();
  render();
  await invoke("screenshot_ready");
}
function onResize() {
  viewport.value = { width: window.innerWidth, height: window.innerHeight };
}
function down(e: PointerEvent) {
  if (
    !capture.value ||
    busy.value ||
    e.button !== 0 ||
    (e.target as HTMLElement).closest(
      "button,input,textarea,select,.capture-tools",
    )
  )
    return;
  commitText();
  const p = point(e),
    handle = (e.target as HTMLElement).dataset.handle;
  const r = selection.value;
  if (chosen.value && r && handle)
    drag = { mode: "resize", start: p, rect: { ...r }, handle };
  else if (chosen.value && r && contains(r, p)) {
    if (tool.value === "text") {
      e.preventDefault();
      textPoint.value = p;
      text.value = "";
      nextTick(() => textInput.value?.focus());
      return;
    }
    if (tool.value === "select")
      drag = { mode: "move", start: p, rect: { ...r } };
    else
      drag = {
        mode: "draw",
        start: p,
        rect: { ...r },
        mark: {
          tool: tool.value,
          points: [p],
          color: color.value,
          width: stroke.value / scale.value,
        },
      };
  } else {
    drag = { mode: "select", start: p, rect: r ? { ...r } : null };
    chosen.value = false;
    marks.value = [];
    redoMarks.value = [];
  }
  (e.currentTarget as HTMLElement).setPointerCapture(e.pointerId);
}
function move(e: PointerEvent) {
  if (!capture.value) return;
  cursor.value = { x: e.clientX, y: e.clientY };
  const p = point(e);
  if (!drag) {
    if (!chosen.value) {
      const c = capture.value;
      const win = c.windows
        .map((w) =>
          clampRect({ ...w, x: w.x - c.x, y: w.y - c.y }, c.width, c.height),
        )
        .find((w) => w.width > 0 && w.height > 0 && contains(w, p));
      selection.value = win || { x: 0, y: 0, width: c.width, height: c.height };
    }
    magnify(p);
    return;
  }
  const c = capture.value;
  if (drag.mode === "select") selection.value = rectBetween(drag.start, p);
  else if (drag.mode === "move")
    selection.value = moveRect(
      drag.rect!,
      p.x - drag.start.x,
      p.y - drag.start.y,
      c.width,
      c.height,
    );
  else if (drag.mode === "resize")
    selection.value = resizeRect(
      drag.rect!,
      drag.handle!,
      p,
      c.width,
      c.height,
    );
  else if (drag.mark) {
    if (drag.mark.tool === "brush") drag.mark.points.push(p);
    else drag.mark.points = [drag.start, p];
  }
  schedule();
  magnify(p);
}
function up(e: PointerEvent) {
  if (!drag) return;
  const p = point(e);
  if (
    drag.mode === "select" &&
    Math.abs(p.x - drag.start.x) < 3 / scale.value &&
    Math.abs(p.y - drag.start.y) < 3 / scale.value
  )
    selection.value = drag.rect;
  if (drag.mark && drag.mark.points.length > 1) {
    marks.value.push(drag.mark);
    redoMarks.value = [];
  }
  chosen.value =
    !!selection.value &&
    selection.value.width >= 1 &&
    selection.value.height >= 1;
  drag = null;
  render();
}
function magnify(p: Point) {
  const ctx = magnifier.value?.getContext("2d");
  if (!ctx || !canvas.value) return;
  ctx.imageSmoothingEnabled = false;
  ctx.clearRect(0, 0, 100, 76);
  ctx.drawImage(canvas.value, p.x - 7, p.y - 5, 14, 10, 0, 0, 100, 76);
}
function commitText() {
  if (textPoint.value && text.value.trim()) {
    marks.value.push({
      tool: "text",
      points: [textPoint.value],
      color: color.value,
      width: stroke.value / scale.value,
      text: text.value,
    });
    redoMarks.value = [];
    render();
  }
  textPoint.value = null;
  text.value = "";
}
function undo() {
  commitText();
  const m = marks.value.pop();
  if (m) redoMarks.value.push(m);
  render();
}
function redo() {
  const m = redoMarks.value.pop();
  if (m) marks.value.push(m);
  render();
}
function exportImage(): string {
  commitText();
  render();
  const r = selection.value!;
  const output = document.createElement("canvas");
  output.width = Math.max(1, Math.round(r.width));
  output.height = Math.max(1, Math.round(r.height));
  output
    .getContext("2d")!
    .drawImage(
      canvas.value!,
      Math.round(r.x),
      Math.round(r.y),
      output.width,
      output.height,
      0,
      0,
      output.width,
      output.height,
    );
  return output.toDataURL("image/png").split(",")[1];
}
async function finish(action: "copy" | "save" | "pin") {
  if (busy.value || !chosen.value) return;
  busy.value = true;
  error.value = "";
  try {
    const data = exportImage();
    if (action === "save") {
      if (!(await saveScreenshot(data, true))) return;
    } else if (action === "pin") {
      const c = capture.value!,
        r = selection.value!;
      await invoke("screenshot_pin", {
        data,
        x: c.x + Math.round(r.x),
        y: c.y + Math.round(r.y),
      });
    } else await invoke("screenshot_copy", { data });
    await cancel();
  } catch (e) {
    error.value = String(e);
  } finally {
    busy.value = false;
  }
}
async function cancel() {
  if (frame) {
    cancelAnimationFrame(frame);
    frame = 0;
  }
  await invoke("screenshot_cancel");
  bitmap = null;
  capture.value = null;
  marks.value = [];
  selection.value = null;
}
function key(e: KeyboardEvent) {
  if (textPoint.value) {
    if (e.key === "Escape") {
      e.preventDefault();
      textPoint.value = null;
      text.value = "";
    }
    return;
  }
  if (e.key === "Escape") {
    e.preventDefault();
    void cancel();
  } else if (e.key === "Enter") {
    e.preventDefault();
    void finish("copy");
  } else if (e.ctrlKey) {
    const k = e.key.toLowerCase();
    if (["z", "y", "s", "t", "c"].includes(k)) e.preventDefault();
    if (k === "z") e.shiftKey ? redo() : undo();
    else if (k === "y") redo();
    else if (k === "s") void finish("save");
    else if (k === "t") void finish("pin");
    else if (k === "c") void finish("copy");
  }
}
onMounted(async () => {
  unlisten = await listen("screenshot-new", load);
  window.addEventListener("keydown", key);
  window.addEventListener("resize", onResize);
  await load();
});
onBeforeUnmount(() => {
  unlisten?.();
  window.removeEventListener("keydown", key);
  window.removeEventListener("resize", onResize);
  if (frame) cancelAnimationFrame(frame);
});
</script>
<template>
  <div
    class="capture-screen"
    @pointerdown="down"
    @pointermove="move"
    @pointerup="up"
    @pointercancel="drag = null"
  >
    <canvas
      v-if="capture"
      ref="canvas"
      :width="capture.width"
      :height="capture.height"
      class="capture-image"
    />
    <div class="capture-hint">
      拖动框选 · Esc 取消 · Enter 复制 · Ctrl + T 贴图
    </div>
    <div
      v-if="selection"
      class="capture-selection"
      :class="{ chosen }"
      :style="box"
    >
      <span class="capture-size num"
        >{{ Math.round(selection.width) }} ×
        {{ Math.round(selection.height) }}</span
      >
      <template v-if="chosen"
        ><i
          v-for="h in ['nw', 'n', 'ne', 'e', 'se', 's', 'sw', 'w']"
          :key="h"
          class="capture-handle"
          :class="h"
          :data-handle="h"
      /></template>
    </div>
    <div v-if="chosen" class="capture-tools" :style="toolbarStyle">
      <div class="tools-row" role="toolbar" aria-label="截图工具">
        <button
          v-for="t in tools"
          :key="t.name"
          class="tool"
          :class="{ active: tool === t.name }"
          :title="t.label"
          :aria-label="t.label"
          :aria-pressed="tool === t.name"
          @click="
            commitText();
            tool = t.name;
          "
        >
          <Icon :name="t.name === 'select' ? 'crop' : t.name" :size="18" />
        </button>
        <span class="tool-sep" /><button
          class="tool"
          title="撤销 Ctrl + Z"
          :disabled="!marks.length"
          @click="undo"
        >
          <Icon name="undo" /></button
        ><button
          class="tool"
          title="重做 Ctrl + Y"
          :disabled="!redoMarks.length"
          @click="redo"
        >
          <Icon name="redo" />
        </button>
        <span class="tool-sep" /><button
          class="tool"
          title="保存 Ctrl + S"
          :disabled="busy"
          @click="finish('save')"
        >
          <Icon name="download" /></button
        ><button
          class="tool"
          title="复制 Enter"
          :disabled="busy"
          @click="finish('copy')"
        >
          <Icon name="copy" /></button
        ><button
          class="tool primary"
          title="钉在桌面 Ctrl + T"
          :disabled="busy"
          @click="finish('pin')"
        >
          <Icon name="pin" /></button
        ><button class="tool" title="取消 Esc" @click="cancel">
          <Icon name="x" />
        </button>
      </div>
      <div v-if="!['select', 'mosaic'].includes(tool)" class="tool-props">
        <button
          v-for="c in ['#6ee7f9', '#f472b6', '#f87171', '#fbbf24', '#ffffff']"
          :key="c"
          class="swatch"
          :class="{ active: color === c }"
          :style="{ background: c }"
          :aria-label="'颜色 ' + c"
          @click="color = c"
        /><span class="tool-sep" /><label
          >粗细
          <select v-model.number="stroke">
            <option v-for="n in [2, 3, 5, 8]" :key="n" :value="n">
              {{ n }}
            </option>
          </select></label
        >
      </div>
    </div>
    <textarea
      v-if="textPoint"
      ref="textInput"
      v-model="text"
      class="capture-text"
      :style="textStyle"
      aria-label="标注文字"
      @blur="commitText"
      @keydown.ctrl.enter.stop.prevent="commitText"
    />
    <div
      v-show="!chosen"
      class="capture-magnifier"
      :style="{
        left: Math.min(viewport.width - 112, cursor.x + 18) + 'px',
        top: Math.min(viewport.height - 104, cursor.y + 18) + 'px',
      }"
    >
      <canvas ref="magnifier" width="100" height="76" /><span
        class="crosshair"
      /><small class="num"
        >{{ Math.round(cursor.x / scale) }} ,
        {{ Math.round(cursor.y / scaleY) }}</small
      >
    </div>
    <div v-if="error" class="capture-error" role="alert">{{ error }}</div>
  </div>
</template>
<style scoped>
.capture-screen {
  position: fixed;
  inset: 0;
  overflow: hidden;
  cursor: crosshair;
  user-select: none;
  touch-action: none;
  background: #07080c;
}
.capture-image {
  width: 100%;
  height: 100%;
  display: block;
}
.capture-hint {
  position: absolute;
  top: 14px;
  left: 50%;
  transform: translateX(-50%);
  padding: 7px 15px;
  background: #11141cef;
  border: 1px solid #ffffff20;
  border-radius: 24px;
  color: #f2f4f9;
  font-size: 12px;
  pointer-events: none;
}
.capture-selection {
  position: absolute;
  border: 1px solid #6ee7f9;
  box-shadow: 0 0 0 30000px #03071188;
  pointer-events: none;
}
.capture-selection.chosen {
  box-shadow: 0 0 0 30000px #03071199;
}
.capture-size {
  position: absolute;
  top: -29px;
  left: 0;
  background: #11141cef;
  color: #fff;
  padding: 3px 8px;
  border-radius: 6px;
  font-size: 11px;
  white-space: nowrap;
}
.capture-handle {
  position: absolute;
  width: 8px;
  height: 8px;
  border: 1px solid #5ec9dd;
  background: #fff;
  pointer-events: auto;
}
.nw {
  left: -4px;
  top: -4px;
  cursor: nwse-resize;
}
.n {
  left: calc(50% - 4px);
  top: -4px;
  cursor: ns-resize;
}
.ne {
  right: -4px;
  top: -4px;
  cursor: nesw-resize;
}
.e {
  right: -4px;
  top: calc(50% - 4px);
  cursor: ew-resize;
}
.se {
  right: -4px;
  bottom: -4px;
  cursor: nwse-resize;
}
.s {
  left: calc(50% - 4px);
  bottom: -4px;
  cursor: ns-resize;
}
.sw {
  left: -4px;
  bottom: -4px;
  cursor: nesw-resize;
}
.w {
  left: -4px;
  top: calc(50% - 4px);
  cursor: ew-resize;
}
.capture-tools {
  position: absolute;
  display: flex;
  flex-direction: column;
  align-items: flex-end;
  gap: 7px;
  cursor: default;
}
.tools-row {
  display: flex;
  align-items: center;
  justify-content: flex-end;
  flex-wrap: wrap;
  gap: 3px;
  padding: 5px;
  border-radius: 12px;
  border: 1px solid var(--line-strong);
  background: var(--menu-bg);
  box-shadow: var(--shadow-1);
}
.tool {
  width: 34px;
  height: 34px;
  display: grid;
  place-items: center;
  border-radius: 7px;
  color: var(--text-1);
}
.tool:hover {
  background: var(--surface-hover);
}
.tool.active {
  color: var(--accent-1);
  background: var(--tag-read-bg);
}
.tool:disabled {
  opacity: 0.3;
}
.tool.primary {
  background: var(--grad);
  color: var(--on-grad);
}
.tool-sep {
  width: 1px;
  height: 20px;
  background: var(--line-strong);
  margin: 0 3px;
}
.tool-props {
  display: flex;
  align-items: center;
  gap: 10px;
  background: var(--menu-bg);
  border: 1px solid var(--line-strong);
  border-radius: 9px;
  padding: 9px 12px;
  box-shadow: var(--shadow-1);
  font-size: 11px;
}
.swatch {
  width: 14px;
  height: 14px;
  border-radius: 50%;
  border: 1px solid #0002;
}
.swatch.active {
  outline: 1px solid var(--text-1);
  outline-offset: 2px;
}
select {
  background: var(--bg-2);
  color: var(--text-1);
  border: 0;
  padding: 2px;
}
.capture-text {
  position: absolute;
  min-width: 130px;
  min-height: 38px;
  max-width: 80vw;
  background: #11141c99;
  border: 1px dashed #ffffff88;
  padding: 3px;
  resize: both;
  font-family: var(--font);
  outline: none;
}
.capture-magnifier {
  position: absolute;
  width: 102px;
  pointer-events: none;
  overflow: hidden;
  border: 1px solid #ffffff60;
  border-radius: 8px;
  background: #11141c;
  color: #fff;
  box-shadow: 0 4px 25px #0005;
}
.capture-magnifier canvas {
  display: block;
  width: 100px;
  height: 76px;
}
.capture-magnifier small {
  display: block;
  text-align: center;
  padding: 4px;
  font-size: 10px;
}
.crosshair {
  position: absolute;
  inset: 0 0 25px;
}
.crosshair:before,
.crosshair:after {
  content: "";
  position: absolute;
  background: #6ee7f9;
}
.crosshair:before {
  height: 1px;
  top: 50%;
  left: 0;
  right: 0;
}
.crosshair:after {
  width: 1px;
  left: 50%;
  top: 0;
  bottom: 0;
}
.capture-error {
  position: absolute;
  left: 50%;
  bottom: 18px;
  transform: translateX(-50%);
  background: var(--menu-bg);
  color: var(--danger-text);
  border: 1px solid var(--danger-border);
  border-radius: 10px;
  padding: 10px 16px;
  font-size: 13px;
}
</style>
