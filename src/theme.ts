import { ref } from "vue";
import { invoke } from "@tauri-apps/api/core";

export type Theme = "dark" | "light";

const KEY = "lumo.theme";
const stored = localStorage.getItem(KEY);
export const theme = ref<Theme>(stored === "light" ? "light" : "dark");

let timer = 0;

export function applyTheme(t: Theme, animate = false) {
  const root = document.documentElement;
  if (animate) {
    root.classList.add("theme-switching");
    window.clearTimeout(timer);
    timer = window.setTimeout(() => root.classList.remove("theme-switching"), 480);
  }
  root.dataset.theme = t;
  localStorage.setItem(KEY, t);
  void invoke("set_theme_icon", { theme: t }).catch(() => {});
}

export function initTheme() {
  applyTheme(theme.value, false);
}

export function toggleTheme() {
  theme.value = theme.value === "dark" ? "light" : "dark";
  applyTheme(theme.value, true);
}
