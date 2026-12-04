/**
 * SolidJS + Vite 桌面壳浏览器运行时挂载入口（输出至 `dist/web/`，与 `tsc` `dist/main.js` 物理隔离）。
 *
 * 约定：`?smoke=1` 隔离挂载 M3-1 纯冒烟验证壳 `DesktopSmokeApp`，默认 `/` 干净挂载正式工作台 `DesktopWorkbenchApp`。
 */

import "./styles/tokens.css";
import { render } from "solid-js/web";
import { DesktopSmokeApp } from "./workbench/DesktopSmokeApp.js";
import { DesktopWorkbenchApp } from "./workbench/DesktopWorkbenchApp.js";

const rootEl = document.getElementById("root");
if (rootEl) {
  const isSmokeMode =
    typeof window !== "undefined" &&
    new URLSearchParams(window.location.search).get("smoke") === "1";

  render(
    () => (isSmokeMode ? <DesktopSmokeApp /> : <DesktopWorkbenchApp />),
    rootEl,
  );
}
