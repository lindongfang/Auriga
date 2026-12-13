import { createApp } from "vue";
import App from "./App.vue";
import "./ui/theme.css";
import "./shell/layout/workbench.css";

const app = createApp(App);
app.mount("#workbench");
window.addEventListener("pagehide", function release(event) {
  if (event.persisted) return;
  window.removeEventListener("pagehide", release);
  app.unmount();
});
