/**
 * 设置 → 外观与排版标签页（三套语义主题与对话展示密度）。
 */

import { For } from "solid-js";
import {
  THEME_METADATA,
  THEME_SCHEMES,
  type CanonicalThemeScheme,
} from "../../styles/theme.js";
import {
  CHAT_DISPLAY_DENSITIES,
  type ChatDisplayDensity,
} from "./settings-helpers.js";

export interface AppearanceTabProps {
  readonly theme: CanonicalThemeScheme;
  readonly density: ChatDisplayDensity;
  readonly onChangeTheme: (next: CanonicalThemeScheme) => void;
  readonly onChangeDensity: (next: ChatDisplayDensity) => void;
}

export function AppearanceTab(props: AppearanceTabProps) {
  return (
    <div style={{ display: "flex", "flex-direction": "column", gap: "14px" }} data-testid="settings-tab-appearance">
      <div>
        <h3 class="aw-settings-h3">外观与排版</h3>
        <p class="aw-settings-desc">切换三套语义配色主题与对话时间线信息密度，同步作用于全工作台画布。</p>
      </div>

      <div class="aw-settings-card">
        <strong>工作台主题</strong>
        <div class="aw-settings-grid-3">
          <For each={THEME_SCHEMES}>
            {(schemeId) => {
              const meta = () => THEME_METADATA[schemeId];
              return (
                <button
                  type="button"
                  class="aw-settings-choice-card"
                  data-active={props.theme === schemeId ? "true" : "false"}
                  data-testid={`appearance-theme-${schemeId}`}
                  onClick={() => props.onChangeTheme(schemeId)}
                >
                  <strong>{meta().label}</strong>
                  <span class="aw-settings-desc">{meta().description}</span>
                </button>
              );
            }}
          </For>
        </div>
      </div>

      <div class="aw-settings-card">
        <strong>对话展示密度</strong>
        <div class="aw-settings-grid-3">
          <For each={CHAT_DISPLAY_DENSITIES}>
            {(opt) => (
              <button
                type="button"
                class="aw-settings-choice-card"
                data-active={props.density === opt.id ? "true" : "false"}
                data-testid={`appearance-density-${opt.id}`}
                onClick={() => props.onChangeDensity(opt.id)}
              >
                <strong>{opt.label}</strong>
                <span class="aw-settings-desc">{opt.description}</span>
              </button>
            )}
          </For>
        </div>
      </div>
    </div>
  );
}
