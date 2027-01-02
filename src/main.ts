import { createApp } from "vue";
import { createPinia } from "pinia";
import { getCurrentWindow } from "@tauri-apps/api/window";
import App from "./App.vue";
import TrayMenu from "./TrayMenu.vue";
import Screenshot from "./Screenshot.vue";
import PinnedImage from "./PinnedImage.vue";
import PlayerMenu from "./PlayerMenu.vue";
import { initTheme } from "./theme";
import "./style.css";

let windowLabel = "main";
try {
  windowLabel = getCurrentWindow().label;
} catch {
  windowLabel = "main";
}

if (windowLabel === "tray-menu") {
  createApp(TrayMenu).mount("#app");
} else if (windowLabel === "screenshot") {
  initTheme(); createApp(Screenshot).mount("#app");
} else if (windowLabel.startsWith("pin-")) {
  initTheme(); createApp(PinnedImage).mount("#app");
} else if (windowLabel === "player-menu") {
  initTheme(); createApp(PlayerMenu).mount("#app");
} else {
  initTheme();
  createApp(App).use(createPinia()).mount("#app");
}
