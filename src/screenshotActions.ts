import { invoke } from "@tauri-apps/api/core";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { save } from "@tauri-apps/plugin-dialog";

export interface ScreenshotConfig {
  enabled: boolean;
  shortcut: string;
  registered: boolean;
  directory: string;
  error: string | null;
}
export async function saveScreenshot(
  data: string,
  hideCapture = false,
): Promise<boolean> {
  const win = getCurrentWindow();
  const directory = await invoke<string>("screenshot_save_directory");
  const name =
    "LumoLink-" +
    new Date().toISOString().replaceAll(":", "-").slice(0, 19) +
    ".png";
  if (hideCapture) await win.hide();
  let saved = false;
  try {
    const path = await save({
      title: "保存截图",
      defaultPath: directory + "/" + name,
      filters: [{ name: "PNG 图片", extensions: ["png"] }],
    });
    if (!path) return false;
    await invoke("screenshot_save", { data, path });
    saved = true;
    return true;
  } finally {
    if (hideCapture && !saved) {
      await win.show();
      await win.setFocus();
    }
  }
}
