import { createApp } from "vue";
import SessionPicker from "../../apps/desktop-workbench/vue/dev/SessionPicker.vue";

const chosen: string[] = [];
let dismissed = 0;
const app = createApp(SessionPicker, {
  sessions: [{ title: "样例", project: "项目", time: "今天" }],
  events: new EventTarget(),
  onChoose: (title: string) => chosen.push(title),
  onDismiss: () => dismissed++,
});
app.mount(document.body.appendChild(document.createElement("main")));
Object.assign(window, {
  counts: () => ({ chosen, dismissed }),
  dispose: () => app.unmount(),
});
