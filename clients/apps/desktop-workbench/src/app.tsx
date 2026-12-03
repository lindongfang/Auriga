/**
 * SolidJS + Vite 桌面壳浏览器运行时挂载入口（输出至 `dist/web/`，与 `tsc` `dist/main.js` 物理隔离）。
 */

import "./styles/tokens.css";
import { render } from "solid-js/web";
import { DesktopSmokeApp } from "./workbench/DesktopSmokeApp.js";

const rootEl = document.getElementById("root");
if (rootEl) {
  render(() => <DesktopSmokeApp />, rootEl);
}
