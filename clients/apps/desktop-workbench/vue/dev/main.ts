import { createApp } from "vue";
import { createPinia } from "pinia";
import WorkbenchPreview from "./WorkbenchPreview.vue";
import PreviewApp from "./PreviewApp.vue";
import "../ui/theme.css";
import "../shell/layout/workbench.css";

const params = new URLSearchParams(location.search);
const picker = params.has("picker");
const platform = params.get("platform");
const root = document.documentElement;
root.dataset.platform = "tauri-" + (platform === "macos" || platform === "linux" ? platform : "windows");
root.dataset.view = picker ? "picker" : "workbench";
const app = createApp(picker ? PreviewApp : WorkbenchPreview);
if (!picker) app.use(createPinia());
app.mount("#preview");
window.addEventListener("pagehide", function release(event) {
  if (event.persisted) return;
  window.removeEventListener("pagehide", release);
  app.unmount();
});
