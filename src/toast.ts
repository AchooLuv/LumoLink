import { reactive } from "vue";

export interface ToastItem {
  id: number;
  text: string;
  kind: "info" | "success" | "error";
}

export const toasts = reactive<ToastItem[]>([]);
let seq = 1;

export function toast(text: string, kind: ToastItem["kind"] = "info") {
  const id = seq++;
  toasts.push({ id, text, kind });
  window.setTimeout(
    () => {
      const idx = toasts.findIndex((t) => t.id === id);
      if (idx >= 0) toasts.splice(idx, 1);
    },
    kind === "error" ? 4200 : 2400,
  );
}

export async function copyText(text: string, label = "已复制") {
  try {
    await navigator.clipboard.writeText(text);
    toast(label, "success");
  } catch {
    toast("复制失败", "error");
  }
}
