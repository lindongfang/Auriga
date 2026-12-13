/**
 * L2-3 最小可交互 SolidJS 桌面冒烟壳（M3-1）。
 *
 * 验证五道样式防线、Kobalte 弹出原语、受限 `.scroll-region` 零外溢、
 * 高频响应式更新下焦点稳定与 Tauri `desktop_bootstrap_state` 宿主就绪闭环。
 */

import { For, createEffect, createSignal, onCleanup, onMount } from "solid-js";
import { PlatformSelect } from "../components/PlatformSelect.js";
import {
  applyDesktopThemeAttributes,
  type DesktopPlatformTag,
  type ThemeScheme,
} from "../styles/theme.js";
import {
  createDesktopBridgePort,
  detectBrowserDefaultPlatform,
  type DesktopBootstrapState,
} from "./platform-port.js";

const INITIAL_ITEMS = Array.from({ length: 24 }, (_, idx) => `timeline-entry-${idx + 1}: ready`);

export function DesktopSmokeApp() {
  const [platform, setPlatform] = createSignal<DesktopPlatformTag>(detectBrowserDefaultPlatform());
  const [theme, setTheme] = createSignal<ThemeScheme>("light");
  const [bootstrapState, setBootstrapState] = createSignal<DesktopBootstrapState | null>(null);
  const [disconnectError, setDisconnectError] = createSignal<string | null>(null);
  const [tickCount, setTickCount] = createSignal(0);
  const [draftText, setDraftText] = createSignal("");
  const [items, setItems] = createSignal<string[]>(INITIAL_ITEMS);
  const [burstActive, setBurstActive] = createSignal(false);

  const bridge = createDesktopBridgePort(platform);

  createEffect(() => {
    if (typeof document !== "undefined") {
      applyDesktopThemeAttributes(document.documentElement, platform(), theme());
    }
  });

  createEffect(() => {
    if (!burstActive() || typeof window === "undefined") {
      return;
    }
    const timer = window.setInterval(() => {
      setTickCount((c) => c + 1);
    }, 16);
    onCleanup(() => {
      window.clearInterval(timer);
    });
  });

  onMount(() => {
    let unlisten: (() => void) | undefined;
    void bridge
      .bootstrap()
      .then((state) => {
        setBootstrapState(state);
        setPlatform(state.platform);
      })
      .catch((err: unknown) => {
        setDisconnectError(err instanceof Error ? err.message : String(err));
      });
    void bridge
      .onHostDisconnected((reason) => {
        setDisconnectError(reason);
      })
      .then((fn) => {
        unlisten = fn;
      });

    onCleanup(() => {
      if (unlisten) {
        unlisten();
      }
    });
  });

  const appendWideLine = () => {
    setItems((prev) => [
      ...prev,
      `wide-unbreakable-token-${"X".repeat(220)}-end`,
    ]);
  };

  const submitDraft = () => {
    const val = draftText().trim();
    if (!val) return;
    setItems((prev) => [...prev, `prompt: ${val}`]);
    setDraftText("");
  };

  return (
    <div class="desktop-shell" data-testid="desktop-shell">
      <header class="desktop-topbar" data-testid="topbar">
        <span class="desktop-brand">Auriga Workbench</span>
        <div class="desktop-toolbar">
          <PlatformSelect value={platform()} onChange={setPlatform} />
          <button
            type="button"
            class="desktop-button"
            data-testid="toggle-theme-btn"
            onClick={() => setTheme((prev) => (prev === "light" ? "dark" : "light"))}
          >
            Theme: {theme()}
          </button>
          <button
            type="button"
            class="desktop-button"
            data-testid="toggle-burst-btn"
            onClick={() => setBurstActive((v) => !v)}
          >
            {burstActive() ? `Updating (${tickCount()})` : `Start Burst (${tickCount()})`}
          </button>
          <button
            type="button"
            class="desktop-button"
            data-testid="inject-wide-btn"
            onClick={appendWideLine}
          >
            Inject Wide Row
          </button>
        </div>
      </header>

      <main class="desktop-main">
        <section class="desktop-status-bar" data-testid="status-bar">
          <span
            class="desktop-status-badge"
            data-testid="host-status-badge"
            data-state={disconnectError() ? "disconnected" : "connected"}
          >
            {disconnectError()
              ? `Host Disconnected: ${disconnectError()}`
              : `Connected (${bootstrapState()?.grantedScope ?? "pending"})`}
          </span>
          <span data-testid="tick-counter">ticks={tickCount()}</span>
        </section>

        <section class="desktop-composer">
          <input
            type="text"
            class="desktop-input"
            data-testid="prompt-input"
            placeholder="输入提示词（高频状态更新下焦点必须保持稳定）..."
            value={draftText()}
            onInput={(ev) => setDraftText(ev.currentTarget.value)}
          />
          <button
            type="button"
            class="desktop-button"
            data-testid="send-draft-btn"
            onClick={submitDraft}
          >
            Send
          </button>
        </section>

        <section
          class="desktop-timeline scroll-region selectable-content"
          data-testid="timeline-scroll-region"
        >
          <For each={items()}>
            {(row) => <div class="desktop-timeline-item">{row}</div>}
          </For>
        </section>
      </main>
    </div>
  );
}
