/**
 * L2-2 受控单色矢量图标组件（零外部 CDN、零 `innerHTML`、默认 `aria-hidden="true"`）。
 *
 * 严格遵守 `styles -> components -> workbench` 单向分层与 SolidJS 无 props 解构规范。
 */

import { For, Match, Show, Switch, createMemo } from "solid-js";
import {
  ICON_DEFINITIONS,
  resolveDriverIconName,
  type IconDefinition,
  type IconName,
  type SvgPrimitive,
} from "./icon-paths.js";

export interface IconProps {
  readonly name: IconName;
  readonly size?: number | undefined;
  readonly strokeWidth?: number | undefined;
  readonly class?: string | undefined;
  readonly label?: string | undefined;
  readonly title?: string | undefined;
  readonly spin?: boolean | undefined;
  readonly testId?: string | undefined;
}

export interface DriverIconProps {
  readonly providerId: string | null | undefined;
  readonly size?: number | undefined;
  readonly class?: string | undefined;
  readonly label?: string | undefined;
  readonly title?: string | undefined;
  readonly testId?: string | undefined;
}

function renderPrimitive(primitive: SvgPrimitive, baseStrokeWidth: number) {
  return (
    <Switch>
      <Match when={primitive.kind === "path" && primitive}>
        {(p) => (
          <path
            d={p().d}
            fill={p().fill ?? "none"}
            stroke-width={p().strokeWidth ?? baseStrokeWidth}
            stroke-linejoin={p().strokeLinejoin ?? "round"}
          />
        )}
      </Match>
      <Match when={primitive.kind === "circle" && primitive}>
        {(c) => (
          <circle
            cx={c().cx}
            cy={c().cy}
            r={c().r}
            fill={c().fill ?? "none"}
            stroke-width={c().strokeWidth ?? baseStrokeWidth}
          />
        )}
      </Match>
      <Match when={primitive.kind === "rect" && primitive}>
        {(r) => (
          <rect
            x={r().x}
            y={r().y}
            width={r().width}
            height={r().height}
            rx={r().rx}
            ry={r().ry}
            fill={r().fill ?? "none"}
            stroke-width={r().strokeWidth ?? baseStrokeWidth}
          />
        )}
      </Match>
      <Match when={primitive.kind === "line" && primitive}>
        {(l) => (
          <line
            x1={l().x1}
            y1={l().y1}
            x2={l().x2}
            y2={l().y2}
            stroke-width={l().strokeWidth ?? baseStrokeWidth}
          />
        )}
      </Match>
      <Match when={primitive.kind === "polyline" && primitive}>
        {(pl) => (
          <polyline
            points={pl().points}
            stroke-width={pl().strokeWidth ?? baseStrokeWidth}
          />
        )}
      </Match>
      <Match when={primitive.kind === "polygon" && primitive}>
        {(pg) => (
          <polygon
            points={pg().points}
            fill={pg().fill ?? "none"}
            stroke-width={pg().strokeWidth ?? baseStrokeWidth}
          />
        )}
      </Match>
    </Switch>
  );
}

/** 统一线性单色 SVG 图标组件（默认对辅助技术隐藏，提供 `label` 时自动转为无障碍图像）。 */
export function Icon(props: IconProps) {
  const def = createMemo<IconDefinition>(() => ICON_DEFINITIONS[props.name]);
  const sizePx = createMemo(() => props.size ?? 16);
  const strokeWidth = createMemo(
    () => props.strokeWidth ?? def().defaultStrokeWidth ?? 1.85,
  );
  const computedClass = createMemo(() => {
    const parts = ["aw-icon"];
    if (props.spin) parts.push("aw-icon-spin");
    if (props.class) parts.push(props.class);
    return parts.join(" ");
  });

  return (
    <svg
      viewBox={def().viewBox}
      width={sizePx()}
      height={sizePx()}
      fill="none"
      stroke="currentColor"
      stroke-width={strokeWidth()}
      stroke-linecap="round"
      stroke-linejoin="round"
      aria-hidden={props.label ? undefined : "true"}
      role={props.label ? "img" : undefined}
      aria-label={props.label}
      class={computedClass()}
      data-icon={props.name}
      data-testid={props.testId}
    >
      <Show when={props.title}>{(t) => <title>{t()}</title>}</Show>
      <For each={def().primitives}>
        {(primitive) => renderPrimitive(primitive, strokeWidth())}
      </For>
    </svg>
  );
}

/** 根据 Harness 驱动标识渲染对应单色矢量图标（`codex` / `agy` / `pi`）。 */
export function DriverIcon(props: DriverIconProps) {
  const iconName = createMemo(() => resolveDriverIconName(props.providerId));
  return (
    <Icon
      name={iconName()}
      size={props.size ?? 14}
      class={props.class}
      label={props.label}
      title={props.title}
      testId={props.testId}
    />
  );
}
