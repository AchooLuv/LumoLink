import { createApp } from "vue";
import { createPinia } from "pinia";
import { getCurrentWindow } from "@tauri-apps/api/window";
import App from "./App.vue";
import TrayMenu from "./TrayMenu.vue";
import { initTheme } from "./theme";
import "./style.css";

let trayWindow = false;
try {
  trayWindow = getCurrentWindow().label === "tray-menu";
} catch {
  trayWindow = false;
}

if (trayWindow) {
  createApp(TrayMenu).mount("#app");
} else {
  initTheme();
  createApp(App).use(createPinia()).mount("#app");
}
