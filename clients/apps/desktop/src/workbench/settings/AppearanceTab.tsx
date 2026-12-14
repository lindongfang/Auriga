/**
 * 设置 → 外观与排版标签页（三套语义主题色板、居中阅读列宽与 4 档对话过程展示密度）。
 */

import { For } from "solid-js";
import { Icon } from "../../components/ui/Icon.js";
import {
  THEME_METADATA,
  THEME_SCHEMES,
  type CanonicalThemeScheme,
} from "../../styles/theme.js";
import {
  CHAT_DISPLAY_DENSITIES,
  DEFAULT_READING_WIDTH_PX,
  READING_WIDTH_OPTIONS,
  type ChatDisplayDensity,
  type ReadingWidthPx,
} from "./settings-helpers.js";

export interface AppearanceTabProps {
  readonly theme: CanonicalThemeScheme;
  readonly density: ChatDisplayDensity;
  readonly readingWidth?: ReadingWidthPx | undefined;
  readonly onChangeTheme: (next: CanonicalThemeScheme) => void;
  readonly onChangeDensity: (next: ChatDisplayDensity) => void;
  readonly onChangeReadingWidth?: ((next: ReadingWidthPx) => void) | undefined;
}

export function AppearanceTab(props: AppearanceTabProps) {
  const activeWidth = () => props.readingWidth ?? DEFAULT_READING_WIDTH_PX;

  return (
    <div style={{ display: "flex", "flex-direction": "column", gap: "14px" }} data-testid="settings-tab-appearance">
      <div>
        <h3 class="aw-settings-h3">外观与排版</h3>
        <p class="aw-settings-desc">切换三套语义配色主题、居中阅读列宽与对话过程展示密度，同步作用于全工作台画布。</p>
      </div>

      <div class="aw-settings-card">
        <strong class="aw-settings-card-title">工作台主题</strong>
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
                  <div
                    class="aw-theme-swatches"
                    data-testid={`appearance-theme-swatches-${schemeId}`}
                    aria-hidden="true"
                  >
                    <span
                      class="aw-theme-swatch-dot"
                      data-swatch-theme={schemeId}
                      data-swatch-slot="chrome"
                    />
                    <span
                      class="aw-theme-swatch-dot"
                      data-swatch-theme={schemeId}
                      data-swatch-slot="canvas"
                    />
                    <span
                      class="aw-theme-swatch-dot"
                      data-swatch-theme={schemeId}
                      data-swatch-slot="accent"
                    />
                  </div>
                  <strong>{meta().label}</strong>
                  <span class="aw-settings-desc">{meta().description}</span>
                </button>
              );
            }}
          </For>
        </div>
      </div>

      <div class="aw-settings-card" data-testid="appearance-reading-width-card">
        <div class="aw-settings-row">
          <div>
            <strong class="aw-settings-card-title">居中阅读列宽</strong>
            <p class="aw-settings-desc">控制对话时间线与底部输入坞的最大居中宽度</p>
          </div>
          <div class="aw-settings-width-group" role="group" aria-label="居中阅读列宽">
            <For each={READING_WIDTH_OPTIONS}>
              {(widthPx) => (
                <button
                  type="button"
                  class="aw-settings-width-btn"
                  data-active={activeWidth() === widthPx ? "true" : "false"}
                  data-testid={`appearance-width-${widthPx}`}
                  onClick={() => props.onChangeReadingWidth?.(widthPx)}
                >
                  {widthPx}px
                </button>
              )}
            </For>
          </div>
        </div>
      </div>

      <div class="aw-settings-card">
        <div>
          <strong class="aw-settings-card-title">对话展示模式</strong>
          <p class="aw-settings-desc">与会话顶栏 4 档展示模式 1:1 双向同步（含极简专注 Zen 模式）</p>
        </div>
        <div class="aw-settings-grid-2">
          <For each={CHAT_DISPLAY_DENSITIES}>
            {(opt) => (
              <button
                type="button"
                class="aw-settings-choice-card"
                data-active={props.density === opt.id ? "true" : "false"}
                data-testid={`appearance-density-${opt.id}`}
                onClick={() => props.onChangeDensity(opt.id)}
              >
                <div class="aw-density-choice-head">
                  <span class="aw-density-choice-title">
                    <Icon name={opt.icon} size={14} />
                    <strong>{opt.label}</strong>
                  </span>
                  <span class="aw-settings-badge">{opt.shortLabel}</span>
                </div>
                <span class="aw-settings-desc">{opt.description}</span>
              </button>
            )}
          </For>
        </div>
      </div>
    </div>
  );
}
