/**
 * L2-2 受控单色矢量图标定义集（零外部 CDN、零 `innerHTML`）。
 *
 * 严格遵守 `styles -> components -> workbench` 单向分层：本文件纯数据无任何上层依赖。
 */

/** 单个受控 SVG 矢量图元的强类型定义。 */
export type SvgPrimitive =
  | {
      readonly kind: "path";
      readonly d: string;
      readonly fill?: "currentColor" | "none" | undefined;
      readonly fillRule?: "nonzero" | "evenodd" | undefined;
      readonly strokeWidth?: number | undefined;
      readonly strokeLinejoin?: "round" | "miter" | "bevel" | undefined;
    }
  | {
      readonly kind: "circle";
      readonly cx: number;
      readonly cy: number;
      readonly r: number;
      readonly fill?: "currentColor" | "none" | undefined;
      readonly strokeWidth?: number | undefined;
    }
  | {
      readonly kind: "rect";
      readonly x: number;
      readonly y: number;
      readonly width: number;
      readonly height: number;
      readonly rx?: number | undefined;
      readonly ry?: number | undefined;
      readonly fill?: "currentColor" | "none" | undefined;
      readonly strokeWidth?: number | undefined;
    }
  | {
      readonly kind: "line";
      readonly x1: number;
      readonly y1: number;
      readonly x2: number;
      readonly y2: number;
      readonly strokeWidth?: number | undefined;
    }
  | {
      readonly kind: "polyline";
      readonly points: string;
      readonly strokeWidth?: number | undefined;
    }
  | {
      readonly kind: "polygon";
      readonly points: string;
      readonly fill?: "currentColor" | "none" | undefined;
      readonly strokeWidth?: number | undefined;
    };

/** 单个图标的完整几何与视图框定义。 */
export interface IconDefinition {
  readonly viewBox: string;
  readonly defaultStrokeWidth?: number | undefined;
  readonly primitives: readonly SvgPrimitive[];
}

/** 工作台全量受控线性单色 SVG 图标与专属驱动标识库。 */
export const ICON_DEFINITIONS = {
  "arrow-up-right": {
    viewBox: "0 0 24 24",
    primitives: [
      { kind: "path", d: "M7 7h10v10" },
      { kind: "path", d: "M7 17 17 7" },
    ],
  },
  // 品牌与驱动专属单色标识
  "auriga-brand": {
    viewBox: "0 0 460 402",
    defaultStrokeWidth: 0,
    primitives: [
      {
        kind: "path",
        d: "M230.6 2.7L238.9 16.3L277.4 84.3L294 112.4L316.4 152.4L351.1 212.5L457 398.6L455.8 399.3L352.8 399.1L351.3 397.6L338.1 372.6L331 360.6L319.7 346L306.5 333.6L306.3 332.6L316.7 320.2L320.7 323.4L334.1 336.6L342.1 346.6L350.1 358.6L361.8 379.3L423.8 379.6L424.1 378.6L230.6 40.6L228.3 43.3L194.3 102.4L55 345.6L55.5 346.5L79.5 334.2L107.5 322.2L137.6 312.7L138.6 312L181.4 239.5L182.6 237.6L183.6 237.4L187.2 246.5L191.7 254.5L183.9 268.5L161.5 305.5L187.6 301.2L201.6 300.2L227.6 300L244.7 301.5L245.7 302.6L253.8 319.6L251.7 320L229.6 318.2L204.6 318.4L178.6 321.2L150.6 326.6L141.2 341.6L108.9 397.6L107.5 399.3L3.4 399.1L3 398.6L4.1 396.6L80.8 263.5L131.2 174.4L144.9 151.4L217.3 24.3L228.5 5.3ZM225.6 112L230 133.4L230.6 146.1L235.6 139.7L247.7 127.8L264.7 114L265.2 114.4L266 117.4L267.9 131.4L268 140.4L266.9 149.4L263.2 161.4L287.9 187.4L287.2 206.5L288.1 211.5L305 252.5L318.4 286.5L316.2 304.5L314.9 310.6L299.7 328.4L298.7 328.9L265.7 328.6L253.1 302.5L255.7 301L269.7 297L271.1 298.5L276.9 311.6L280.7 312.1L294.7 311.9L296.9 309.6L298.9 305.5L301 288.5L298 279.5L271.3 215.5L271.5 195.4L251.3 173.4L245.2 166.4L244.9 165.4L257.2 133.4L257.2 132.4L256.7 132.1L243 148.4L231.6 160.8L230.6 160.7L228.6 157.7L227.6 157.4L225.6 160.4L208.6 168.4L206.2 175.4L205.2 183.4L205 230.5L205.3 232.5L207 236.5L212.6 243.9L218.6 249L227.6 255L236.6 259.7L242.7 262.1L245.7 264.1L273.1 292.5L272.7 293.1L265.7 296L256.7 299L255.9 298.5L234.6 277.5L231.6 275.5L214.6 266.9L207.6 262L202.6 257.8L197.6 252.3L193.4 246.5L190.3 239.5L188.4 232.5L187.9 226.5L187.9 184.4L188.4 178.4L190.8 167.4L194.6 157.7L197.6 154.9L200.6 153.4L198.8 152.4L198.3 151.4L198.4 148.4L199.4 144.4L203.3 135.4L207.6 128.8L212.6 123L221.6 114.8ZM201.6 152.8L216 146.4L218.3 128.4L217.6 128L212.3 135.4L201.1 152.4ZM37.5 379.1L98.5 379.3L124 335.6L123.5 334.6L100.5 343.2L77.5 354L57.5 365.1L47.5 371.3L37.5 378.4Z",
        fill: "currentColor",
        fillRule: "evenodd",
        strokeWidth: 0,
      },
    ],
  },
  "driver-codex": {
    viewBox: "0 0 16 16",
    defaultStrokeWidth: 1.4,
    primitives: [
      { kind: "polygon", points: "8 1.5 13.8 4.8 13.8 11.2 8 14.5 2.2 11.2 2.2 4.8" },
      { kind: "path", d: "M6 6.2L4.3 8L6 9.8M10 6.2L11.7 8L10 9.8" },
    ],
  },
  "driver-agy": {
    viewBox: "0 0 16 16",
    defaultStrokeWidth: 1.45,
    primitives: [
      { kind: "path", d: "M8 2L13.6 13H10.7L8 7.5L5.3 13H2.4L8 2Z", strokeLinejoin: "round" },
      { kind: "path", d: "M5.2 10.3H10.8" },
    ],
  },
  "driver-pi": {
    viewBox: "0 0 16 16",
    defaultStrokeWidth: 1.5,
    primitives: [
      { kind: "path", d: "M3 4.5H13M6.2 4.5V12.5M10.4 4.5V11.2C10.4 12.1 11 12.6 11.9 12.6" },
    ],
  },

  // 壳层与导航
  "window-minimize": {
    viewBox: "0 0 12 12",
    defaultStrokeWidth: 1.2,
    primitives: [{ kind: "path", d: "M2 6h8" }],
  },
  "window-maximize": {
    viewBox: "0 0 12 12",
    defaultStrokeWidth: 1.2,
    primitives: [{ kind: "rect", x: 2, y: 2, width: 8, height: 8 }],
  },
  "window-restore": {
    viewBox: "0 0 12 12",
    defaultStrokeWidth: 1.2,
    primitives: [
      { kind: "path", d: "M2 4.5h6v5.5H2Z" },
      { kind: "path", d: "M4 4.5V2.5h6v5.5H8" },
    ],
  },
  "window-close": {
    viewBox: "0 0 12 12",
    defaultStrokeWidth: 1.2,
    primitives: [
      { kind: "path", d: "M2.5 2.5L9.5 9.5" },
      { kind: "path", d: "M9.5 2.5L2.5 9.5" },
    ],
  },
  "panel-left": {
    viewBox: "0 0 24 24",
    primitives: [
      { kind: "rect", x: 3, y: 3, width: 18, height: 18, rx: 2 },
      { kind: "path", d: "M9 3v18" },
    ],
  },
  "panel-right": {
    viewBox: "0 0 24 24",
    primitives: [
      { kind: "rect", x: 3, y: 3, width: 18, height: 18, rx: 2 },
      { kind: "path", d: "M15 3v18" },
    ],
  },
  search: {
    viewBox: "0 0 24 24",
    primitives: [
      { kind: "circle", cx: 11, cy: 11, r: 8 },
      { kind: "path", d: "m21 21-4.3-4.3" },
    ],
  },
  settings: {
    viewBox: "0 0 24 24",
    primitives: [
      {
        kind: "path",
        d: "M12.22 2h-.44a2 2 0 0 0-2 2v.18a2 2 0 0 1-1 1.73l-.43.25a2 2 0 0 1-2 0l-.15-.08a2 2 0 0 0-2.73.73l-.22.38a2 2 0 0 0 .73 2.73l.15.1a2 2 0 0 1 1 1.72v.51a2 2 0 0 1-1 1.74l-.15.09a2 2 0 0 0-.73 2.73l.22.38a2 2 0 0 0 2.73.73l.15-.08a2 2 0 0 1 2 0l.43.25a2 2 0 0 1 1 1.73V20a2 2 0 0 0 2 2h.44a2 2 0 0 0 2-2v-.18a2 2 0 0 1 1-1.73l.43-.25a2 2 0 0 1 2 0l.15.08a2 2 0 0 0 2.73-.73l.22-.39a2 2 0 0 0-.73-2.73l-.15-.08a2 2 0 0 1-1-1.74v-.5a2 2 0 0 1 1-1.74l.15-.09a2 2 0 0 0 .73-2.73l-.22-.38a2 2 0 0 0-2.73-.73l-.15.08a2 2 0 0 1-2 0l-.43-.25a2 2 0 0 1-1-1.73V4a2 2 0 0 0-2-2z",
      },
      { kind: "circle", cx: 12, cy: 12, r: 3 },
    ],
  },
  x: {
    viewBox: "0 0 24 24",
    primitives: [
      { kind: "path", d: "M18 6 6 18" },
      { kind: "path", d: "m6 6 12 12" },
    ],
  },
  plus: {
    viewBox: "0 0 24 24",
    primitives: [
      { kind: "path", d: "M5 12h14" },
      { kind: "path", d: "M12 5v14" },
    ],
  },
  filter: {
    viewBox: "0 0 24 24",
    primitives: [{ kind: "polygon", points: "22 3 2 3 10 12.46 10 19 14 21 14 12.46 22 3" }],
  },
  "chevron-down": {
    viewBox: "0 0 24 24",
    primitives: [{ kind: "path", d: "m6 9 6 6 6-6" }],
  },
  "chevron-up": {
    viewBox: "0 0 24 24",
    primitives: [{ kind: "path", d: "m18 15-6-6-6 6" }],
  },
  "chevron-left": {
    viewBox: "0 0 24 24",
    primitives: [{ kind: "path", d: "m15 18-6-6 6-6" }],
  },
  "chevron-right": {
    viewBox: "0 0 24 24",
    primitives: [{ kind: "path", d: "m9 18 6-6-6-6" }],
  },
  "chevrons-down-up": {
    viewBox: "0 0 24 24",
    primitives: [
      { kind: "path", d: "m7 20 5-5 5 5" },
      { kind: "path", d: "m7 4 5 5 5-5" },
    ],
  },
  "chevrons-up-down": {
    viewBox: "0 0 24 24",
    primitives: [
      { kind: "path", d: "m7 15 5 5 5-5" },
      { kind: "path", d: "m7 9 5-5 5 5" },
    ],
  },
  "arrow-up": {
    viewBox: "0 0 24 24",
    primitives: [
      { kind: "path", d: "m5 12 7-7 7 7" },
      { kind: "path", d: "M12 19V5" },
    ],
  },
  "arrow-down": {
    viewBox: "0 0 24 24",
    primitives: [
      { kind: "path", d: "M12 5v14" },
      { kind: "path", d: "m19 12-7 7-7-7" },
    ],
  },
  "arrow-left": {
    viewBox: "0 0 24 24",
    primitives: [
      { kind: "path", d: "m12 19-7-7 7-7" },
      { kind: "path", d: "M19 12H5" },
    ],
  },
  "arrow-right": {
    viewBox: "0 0 24 24",
    primitives: [
      { kind: "path", d: "M5 12h14" },
      { kind: "path", d: "m12 5 7 7-7 7" },
    ],
  },
  "more-horizontal": {
    viewBox: "0 0 24 24",
    primitives: [
      { kind: "circle", cx: 12, cy: 12, r: 1 },
      { kind: "circle", cx: 19, cy: 12, r: 1 },
      { kind: "circle", cx: 5, cy: 12, r: 1 },
    ],
  },
  pin: {
    viewBox: "0 0 24 24",
    primitives: [
      { kind: "path", d: "M12 17v5" },
      {
        kind: "path",
        d: "M9 10.76a2 2 0 0 1-1.11 1.79l-1.78.9A2 2 0 0 0 5 15.24V16a1 1 0 0 0 1 1h12a1 1 0 0 0 1-1v-.76a2 2 0 0 0-1.11-1.79l-1.78-.9A2 2 0 0 1 15 10.76V7a1 1 0 0 1 1-1 2 2 0 0 0 0-4H8a2 2 0 0 0 0 4 1 1 0 0 1 1 1z",
      },
    ],
  },
  "corner-down-right": {
    viewBox: "0 0 24 24",
    primitives: [
      { kind: "polyline", points: "15 10 20 15 15 20" },
      { kind: "path", d: "M4 4v7a4 4 0 0 0 4 4h12" },
    ],
  },

  // 环境、目录、代码与分支
  laptop: {
    viewBox: "0 0 24 24",
    primitives: [
      {
        kind: "path",
        d: "M20 16V7a2 2 0 0 0-2-2H6a2 2 0 0 0-2 2v9m16 0H4m16 0 1.28 2.55a1 1 0 0 1-.9 1.45H3.62a1 1 0 0 1-.9-1.45L4 16",
      },
    ],
  },
  server: {
    viewBox: "0 0 24 24",
    primitives: [
      { kind: "rect", x: 2, y: 2, width: 20, height: 8, rx: 2, ry: 2 },
      { kind: "rect", x: 2, y: 14, width: 20, height: 8, rx: 2, ry: 2 },
      { kind: "line", x1: 6, y1: 6, x2: 6.01, y2: 6 },
      { kind: "line", x1: 6, y1: 18, x2: 6.01, y2: 18 },
    ],
  },
  folder: {
    viewBox: "0 0 24 24",
    primitives: [
      {
        kind: "path",
        d: "M20 20a2 2 0 0 0 2-2V8a2 2 0 0 0-2-2h-7.9a2 2 0 0 1-1.69-.9L9.6 3.9A2 2 0 0 0 7.93 3H4a2 2 0 0 0-2 2v13a2 2 0 0 0 2 2Z",
      },
    ],
  },
  "folder-open": {
    viewBox: "0 0 24 24",
    primitives: [
      {
        kind: "path",
        d: "m6 14 1.5-2.9A2 2 0 0 1 9.24 10H20a2 2 0 0 1 1.94 2.5l-1.54 6a2 2 0 0 1-1.95 1.5H4a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2h3.9a2 2 0 0 1 1.69.9l.81 1.2a2 2 0 0 0 1.67.9H18a2 2 0 0 1 2 2v2",
      },
    ],
  },
  "folder-tree": {
    viewBox: "0 0 24 24",
    primitives: [
      {
        kind: "path",
        d: "M20 10a1 1 0 0 0 1-1V6a1 1 0 0 0-1-1h-2.5a1 1 0 0 1-.8-.4l-.9-1.2A1 1 0 0 0 15 3h-2a1 1 0 0 0-1 1v5a1 1 0 0 0 1 1Z",
      },
      {
        kind: "path",
        d: "M20 21a1 1 0 0 0 1-1v-3a1 1 0 0 0-1-1h-2.9a1 1 0 0 1-.88-.55l-.42-.85a1 1 0 0 0-.92-.6H13a1 1 0 0 0-1 1v5a1 1 0 0 0 1 1Z",
      },
      { kind: "path", d: "M3 5a2 2 0 0 0 2 2h3" },
      { kind: "path", d: "M3 3v13a2 2 0 0 0 2 2h3" },
    ],
  },
  "folder-git-2": {
    viewBox: "0 0 24 24",
    primitives: [
      {
        kind: "path",
        d: "M9 20H4a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2h3.9a2 2 0 0 1 1.69.9l.81 1.2a2 2 0 0 0 1.67.9H20a2 2 0 0 1 2 2v5",
      },
      { kind: "circle", cx: 13, cy: 12, r: 2 },
      { kind: "path", d: "M18 19c-2.8 0-5-2.2-5-5v8" },
      { kind: "circle", cx: 20, cy: 19, r: 2 },
    ],
  },
  "folder-plus": {
    viewBox: "0 0 24 24",
    primitives: [
      { kind: "path", d: "M12 10v6" },
      { kind: "path", d: "M9 13h6" },
      {
        kind: "path",
        d: "M20 20a2 2 0 0 0 2-2V8a2 2 0 0 0-2-2h-7.9a2 2 0 0 1-1.69-.9L9.6 3.9A2 2 0 0 0 7.93 3H4a2 2 0 0 0-2 2v13a2 2 0 0 0 2 2Z",
      },
    ],
  },
  "file-text": {
    viewBox: "0 0 24 24",
    primitives: [
      { kind: "path", d: "M15 2H6a2 2 0 0 0-2 2v16a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2V7Z" },
      { kind: "path", d: "M14 2v4a2 2 0 0 0 2 2h4" },
      { kind: "path", d: "M10 9H8" },
      { kind: "path", d: "M16 13H8" },
      { kind: "path", d: "M16 17H8" },
    ],
  },
  "file-code-2": {
    viewBox: "0 0 24 24",
    primitives: [
      { kind: "path", d: "M4 22h14a2 2 0 0 0 2-2V7l-5-5H6a2 2 0 0 0-2 2v4" },
      { kind: "path", d: "M14 2v4a2 2 0 0 0 2 2h4" },
      { kind: "path", d: "m5 12-3 3 3 3" },
      { kind: "path", d: "m9 18 3-3-3-3" },
    ],
  },
  "file-diff": {
    viewBox: "0 0 24 24",
    primitives: [
      { kind: "path", d: "M15 2H6a2 2 0 0 0-2 2v16a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2V7Z" },
      { kind: "path", d: "M9 10h6" },
      { kind: "path", d: "M12 13V7" },
      { kind: "path", d: "M9 17h6" },
    ],
  },
  "file-minus-2": {
    viewBox: "0 0 24 24",
    primitives: [
      { kind: "path", d: "M4 22h14a2 2 0 0 0 2-2V7l-5-5H6a2 2 0 0 0-2 2v4" },
      { kind: "path", d: "M14 2v4a2 2 0 0 0 2 2h4" },
      { kind: "path", d: "M3 15h6" },
    ],
  },
  "file-warning": {
    viewBox: "0 0 24 24",
    primitives: [
      { kind: "path", d: "M15 2H6a2 2 0 0 0-2 2v16a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2V7Z" },
      { kind: "path", d: "M12 9v4" },
      { kind: "path", d: "M12 17h.01" },
    ],
  },
  "git-branch": {
    viewBox: "0 0 24 24",
    primitives: [
      { kind: "line", x1: 6, y1: 3, x2: 6, y2: 15 },
      { kind: "circle", cx: 18, cy: 6, r: 3 },
      { kind: "circle", cx: 6, cy: 18, r: 3 },
      { kind: "path", d: "M18 9a9 9 0 0 1-9 9" },
    ],
  },
  "git-fork": {
    viewBox: "0 0 24 24",
    primitives: [
      { kind: "circle", cx: 12, cy: 18, r: 3 },
      { kind: "circle", cx: 6, cy: 6, r: 3 },
      { kind: "circle", cx: 18, cy: 6, r: 3 },
      { kind: "path", d: "M18 9v2c0 .6-.4 1-1 1H7c-.6 0-1-.4-1-1V9" },
      { kind: "path", d: "M12 12v3" },
    ],
  },
  "code-2": {
    viewBox: "0 0 24 24",
    primitives: [
      { kind: "path", d: "m18 16 4-4-4-4" },
      { kind: "path", d: "m6 8-4 4 4 4" },
      { kind: "path", d: "m14.5 4-5 16" },
    ],
  },
  "columns-2": {
    viewBox: "0 0 24 24",
    primitives: [
      { kind: "rect", x: 3, y: 3, width: 18, height: 18, rx: 2 },
      { kind: "path", d: "M12 3v18" },
    ],
  },
  "wrap-text": {
    viewBox: "0 0 24 24",
    primitives: [
      { kind: "line", x1: 3, y1: 6, x2: 21, y2: 6 },
      { kind: "path", d: "M3 12h15a3 3 0 1 1 0 6h-4" },
      { kind: "polyline", points: "16 16 14 18 16 20" },
      { kind: "line", x1: 3, y1: 18, x2: 10, y2: 18 },
    ],
  },
  "search-code": {
    viewBox: "0 0 24 24",
    primitives: [
      { kind: "path", d: "m13 13.5 2-2.5-2-2.5" },
      { kind: "path", d: "m21 21-4.3-4.3" },
      { kind: "path", d: "M9 8.5 7 11l2 2.5" },
      { kind: "circle", cx: 11, cy: 11, r: 8 },
    ],
  },

  // 会话、执行过程、审批与交互
  terminal: {
    viewBox: "0 0 24 24",
    primitives: [
      { kind: "polyline", points: "4 17 10 11 4 5" },
      { kind: "line", x1: 12, y1: 19, x2: 20, y2: 19 },
    ],
  },
  brain: {
    viewBox: "0 0 24 24",
    primitives: [
      {
        kind: "path",
        d: "M12 5a3 3 0 1 0-5.997.125 4 4 0 0 0-2.526 5.77 4 4 0 0 0 .556 6.588A4 4 0 1 0 12 18Z",
      },
      {
        kind: "path",
        d: "M12 5a3 3 0 1 1 5.997.125 4 4 0 0 1 2.526 5.77 4 4 0 0 1-.556 6.588A4 4 0 1 1 12 18Z",
      },
      { kind: "path", d: "M15 13a4.5 4.5 0 0 1-3-4 4.5 4.5 0 0 1-3 4" },
    ],
  },
  sparkles: {
    viewBox: "0 0 24 24",
    primitives: [
      {
        kind: "path",
        d: "M9.937 15.5A2 2 0 0 0 8.5 14.063l-6.135-1.582a.5.5 0 0 1 0-.962L8.5 9.936A2 2 0 0 0 9.937 8.5l1.582-6.135a.5.5 0 0 1 .963 0L14.063 8.5A2 2 0 0 0 15.5 9.937l6.135 1.581a.5.5 0 0 1 0 .964L15.5 14.063a2 2 0 0 0-1.437 1.437l-1.582 6.135a.5.5 0 0 1-.963 0z",
      },
      { kind: "path", d: "M20 3v4" },
      { kind: "path", d: "M22 5h-4" },
      { kind: "path", d: "M4 17v2" },
      { kind: "path", d: "M5 18H3" },
    ],
  },
  "loader-2": {
    viewBox: "0 0 24 24",
    primitives: [{ kind: "path", d: "M21 12a9 9 0 1 1-6.219-8.56" }],
  },
  check: {
    viewBox: "0 0 24 24",
    primitives: [{ kind: "path", d: "M20 6 9 17l-5-5" }],
  },
  "check-circle-2": {
    viewBox: "0 0 24 24",
    primitives: [
      { kind: "circle", cx: 12, cy: 12, r: 10 },
      { kind: "path", d: "m9 12 2 2 4-4" },
    ],
  },
  "alert-triangle": {
    viewBox: "0 0 24 24",
    primitives: [
      {
        kind: "path",
        d: "m21.73 18-8-14a2 2 0 0 0-3.48 0l-8 14A2 2 0 0 0 4 21h16a2 2 0 0 0 1.73-3",
      },
      { kind: "path", d: "M12 9v4" },
      { kind: "path", d: "M12 17h.01" },
    ],
  },
  "shield-alert": {
    viewBox: "0 0 24 24",
    primitives: [
      {
        kind: "path",
        d: "M20 13c0 5-3.5 7.5-7.66 8.95a1 1 0 0 1-.67-.01C7.5 20.5 4 18 4 13V6a1 1 0 0 1 1-1c2 0 4.5-1.2 6.24-2.72a1.17 1.17 0 0 1 1.52 0C14.51 3.81 17 5 19 5a1 1 0 0 1 1 1z",
      },
      { kind: "path", d: "M12 8v4" },
      { kind: "path", d: "M12 16h.01" },
    ],
  },
  "shield-check": {
    viewBox: "0 0 24 24",
    primitives: [
      {
        kind: "path",
        d: "M20 13c0 5-3.5 7.5-7.66 8.95a1 1 0 0 1-.67-.01C7.5 20.5 4 18 4 13V6a1 1 0 0 1 1-1c2 0 4.5-1.2 6.24-2.72a1.17 1.17 0 0 1 1.52 0C14.51 3.81 17 5 19 5a1 1 0 0 1 1 1z",
      },
      { kind: "path", d: "m9 12 2 2 4-4" },
    ],
  },
  "shield-x": {
    viewBox: "0 0 24 24",
    primitives: [
      {
        kind: "path",
        d: "M20 13c0 5-3.5 7.5-7.66 8.95a1 1 0 0 1-.67-.01C7.5 20.5 4 18 4 13V6a1 1 0 0 1 1-1c2 0 4.5-1.2 6.24-2.72a1.17 1.17 0 0 1 1.52 0C14.51 3.81 17 5 19 5a1 1 0 0 1 1 1z",
      },
      { kind: "path", d: "m14.5 9.5-5 5" },
      { kind: "path", d: "m9.5 9.5 5 5" },
    ],
  },
  flame: {
    viewBox: "0 0 24 24",
    primitives: [
      {
        kind: "path",
        d: "M8.5 14.5A2.5 2.5 0 0 0 11 12c0-1.38-.5-2-1-3-1.072-2.143-.224-4.054 2-6 .5 2.5 2 4.9 4 6.5 2 1.6 3 3.5 3 5.5a7 7 0 1 1-14 0c0-1.153.433-2.294 1-3a2.5 2.5 0 0 0 2.5 2.5z",
      },
    ],
  },
  info: {
    viewBox: "0 0 24 24",
    primitives: [
      { kind: "circle", cx: 12, cy: 12, r: 10 },
      { kind: "path", d: "M12 16v-4" },
      { kind: "path", d: "M12 8h.01" },
    ],
  },
  "octagon-x": {
    viewBox: "0 0 24 24",
    primitives: [
      {
        kind: "polygon",
        points: "7.86 2 16.14 2 22 7.86 22 16.14 16.14 22 7.86 22 2 16.14 2 7.86 7.86 2",
      },
      { kind: "path", d: "m15 9-6 6" },
      { kind: "path", d: "m9 9 6 6" },
    ],
  },
  slash: {
    viewBox: "0 0 24 24",
    primitives: [{ kind: "path", d: "M22 2 2 22" }],
  },
  square: {
    viewBox: "0 0 24 24",
    primitives: [{ kind: "rect", x: 3, y: 3, width: 18, height: 18, rx: 2 }],
  },
  "message-circle-question": {
    viewBox: "0 0 24 24",
    primitives: [
      { kind: "path", d: "M7.9 20A9 9 0 1 0 4 16.1L2 22Z" },
      { kind: "path", d: "M9.09 9a3 3 0 0 1 5.83 1c0 2-3 3-3 3" },
      { kind: "path", d: "M12 17h.01" },
    ],
  },
  "list-todo": {
    viewBox: "0 0 24 24",
    primitives: [
      { kind: "rect", x: 3, y: 5, width: 6, height: 6, rx: 1 },
      { kind: "path", d: "m3 17 2 2 4-4" },
      { kind: "path", d: "M13 6h8" },
      { kind: "path", d: "M13 12h8" },
      { kind: "path", d: "M13 18h8" },
    ],
  },
  paperclip: {
    viewBox: "0 0 24 24",
    primitives: [
      {
        kind: "path",
        d: "m21.44 11.05-9.19 9.19a6 6 0 0 1-8.49-8.49l8.57-8.57A4 4 0 1 1 18 8.84l-8.59 8.57a2 2 0 0 1-2.83-2.83l8.49-8.48",
      },
    ],
  },
  image: {
    viewBox: "0 0 24 24",
    primitives: [
      { kind: "rect", x: 3, y: 3, width: 18, height: 18, rx: 2, ry: 2 },
      { kind: "circle", cx: 9, cy: 9, r: 2 },
      { kind: "path", d: "m21 15-3.086-3.086a2 2 0 0 0-2.828 0L6 21" },
    ],
  },
  "at-sign": {
    viewBox: "0 0 24 24",
    primitives: [
      { kind: "circle", cx: 12, cy: 12, r: 4 },
      { kind: "path", d: "M16 8v5a3 3 0 0 0 6 0v-1a10 10 0 1 0-4 8" },
    ],
  },
  upload: {
    viewBox: "0 0 24 24",
    primitives: [
      { kind: "path", d: "M21 15v4a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2v-4" },
      { kind: "polyline", points: "17 8 12 3 7 8" },
      { kind: "line", x1: 12, y1: 3, x2: 12, y2: 15 },
    ],
  },
  copy: {
    viewBox: "0 0 24 24",
    primitives: [
      { kind: "rect", x: 8, y: 8, width: 14, height: 14, rx: 2, ry: 2 },
      { kind: "path", d: "M4 16c-1.1 0-2-.9-2-2V4c0-1.1.9-2 2-2h10c1.1 0 2 .9 2 2" },
    ],
  },
  pencil: {
    viewBox: "0 0 24 24",
    primitives: [
      {
        kind: "path",
        d: "M21.174 6.812a1 1 0 0 0-3.986-3.987L3.842 16.174a2 2 0 0 0-.5.83l-1.321 4.352a.5.5 0 0 0 .623.622l4.353-1.32a2 2 0 0 0 .83-.497z",
      },
      { kind: "path", d: "m15 5 4 4" },
    ],
  },
  save: {
    viewBox: "0 0 24 24",
    primitives: [
      {
        kind: "path",
        d: "M15.2 3a2 2 0 0 1 1.4.6l3.8 3.8a2 2 0 0 1 .6 1.4V19a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2z",
      },
      { kind: "path", d: "M17 21v-7a1 1 0 0 0-1-1H8a1 1 0 0 0-1 1v7" },
      { kind: "path", d: "M7 3v4a1 1 0 0 0 1 1h7" },
    ],
  },
  archive: {
    viewBox: "0 0 24 24",
    primitives: [
      { kind: "rect", x: 2, y: 3, width: 20, height: 5, rx: 1 },
      { kind: "path", d: "M4 8v11a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2V8" },
      { kind: "path", d: "M10 12h4" },
    ],
  },
  "archive-restore": {
    viewBox: "0 0 24 24",
    primitives: [
      { kind: "rect", x: 2, y: 3, width: 20, height: 5, rx: 1 },
      { kind: "path", d: "M4 8v11a2 2 0 0 0 2 2h2" },
      { kind: "path", d: "M20 8v11a2 2 0 0 1-2 2h-2" },
      { kind: "path", d: "m9 15 3-3 3 3" },
      { kind: "path", d: "M12 12v9" },
    ],
  },
  "trash-2": {
    viewBox: "0 0 24 24",
    primitives: [
      { kind: "path", d: "M3 6h18" },
      { kind: "path", d: "M19 6v14c0 1-1 2-2 2H7c-1 0-2-1-2-2V6" },
      { kind: "path", d: "M8 6V4c0-1 1-2 2-2h4c1 0 2 1 2 2v2" },
      { kind: "line", x1: 10, y1: 11, x2: 10, y2: 17 },
      { kind: "line", x1: 14, y1: 11, x2: 14, y2: 17 },
    ],
  },
  eye: {
    viewBox: "0 0 24 24",
    primitives: [
      {
        kind: "path",
        d: "M2.062 12.348a1 1 0 0 1 0-.696 10.75 10.75 0 0 1 19.876 0 1 1 0 0 1 0 .696 10.75 10.75 0 0 1-19.876 0",
      },
      { kind: "circle", cx: 12, cy: 12, r: 3 },
    ],
  },
  history: {
    viewBox: "0 0 24 24",
    primitives: [
      { kind: "path", d: "M3 12a9 9 0 1 0 9-9 9.75 9.75 0 0 0-6.74 2.74L3 8" },
      { kind: "path", d: "M3 3v5h5" },
      { kind: "path", d: "M12 7v5l4 2" },
    ],
  },

  // 运维、网络与安全
  activity: {
    viewBox: "0 0 24 24",
    primitives: [
      {
        kind: "path",
        d: "M22 12h-2.48a2 2 0 0 0-1.93 1.46l-2.35 8.36a.25.25 0 0 1-.48 0L9.24 2.18a.25.25 0 0 0-.48 0l-2.35 8.36A2 2 0 0 1 4.49 12H2",
      },
    ],
  },
  database: {
    viewBox: "0 0 24 24",
    primitives: [
      { kind: "path", d: "M3 5a9 3 0 1 0 18 0 9 3 0 1 0-18 0" },
      { kind: "path", d: "M3 5V19A9 3 0 0 0 21 19V5" },
      { kind: "path", d: "M3 12A9 3 0 0 0 21 12" },
    ],
  },
  gauge: {
    viewBox: "0 0 24 24",
    primitives: [
      { kind: "path", d: "m12 14 4-4" },
      { kind: "path", d: "M3.34 19a10 10 0 1 1 17.32 0" },
    ],
  },
  "hard-drive-download": {
    viewBox: "0 0 24 24",
    primitives: [
      { kind: "path", d: "M12 2v8" },
      { kind: "path", d: "m16 6-4 4-4-4" },
      { kind: "rect", x: 2, y: 14, width: 20, height: 8, rx: 2 },
      { kind: "path", d: "M6 18h.01" },
      { kind: "path", d: "M10 18h.01" },
    ],
  },
  "key-round": {
    viewBox: "0 0 24 24",
    primitives: [
      {
        kind: "path",
        d: "M2.586 17.414A2 2 0 0 0 2 18.828V21a1 1 0 0 0 1 1h3a1 1 0 0 0 1-1v-1a1 1 0 0 1 1-1h1a1 1 0 0 0 1-1v-1a1 1 0 0 1 1-1h.172a2 2 0 0 0 1.414-.586l.814-.814a6.5 6.5 0 1 0-4-4z",
      },
      { kind: "circle", cx: 16.5, cy: 7.5, r: 0.5, fill: "currentColor" },
    ],
  },
  layers: {
    viewBox: "0 0 24 24",
    primitives: [
      {
        kind: "path",
        d: "m12.83 2.18a2 2 0 0 0-1.66 0L2.6 6.08a1 1 0 0 0 0 1.83l8.58 3.91a2 2 0 0 0 1.66 0l8.58-3.9a1 1 0 0 0 0-1.83Z",
      },
      { kind: "path", d: "m22 17.65-9.17 4.16a2 2 0 0 1-1.66 0L2 17.65" },
      { kind: "path", d: "m22 12.65-9.17 4.16a2 2 0 0 1-1.66 0L2 12.65" },
    ],
  },
  link: {
    viewBox: "0 0 24 24",
    primitives: [
      { kind: "path", d: "M10 13a5 5 0 0 0 7.54.54l3-3a5 5 0 0 0-7.07-7.07l-1.72 1.71" },
      { kind: "path", d: "M14 11a5 5 0 0 0-7.54-.54l-3 3a5 5 0 0 0 7.07 7.07l1.71-1.71" },
    ],
  },
  lock: {
    viewBox: "0 0 24 24",
    primitives: [
      { kind: "rect", x: 3, y: 11, width: 18, height: 11, rx: 2, ry: 2 },
      { kind: "path", d: "M7 11V7a5 5 0 0 1 10 0v4" },
    ],
  },
  network: {
    viewBox: "0 0 24 24",
    primitives: [
      { kind: "rect", x: 16, y: 16, width: 6, height: 6, rx: 1 },
      { kind: "rect", x: 2, y: 16, width: 6, height: 6, rx: 1 },
      { kind: "rect", x: 9, y: 2, width: 6, height: 6, rx: 1 },
      { kind: "path", d: "M5 16v-3a1 1 0 0 1 1-1h12a1 1 0 0 1 1 1v3" },
      { kind: "path", d: "M12 12V8" },
    ],
  },
  "plug-zap": {
    viewBox: "0 0 24 24",
    primitives: [
      { kind: "path", d: "M6.3 20.3a2.4 2.4 0 0 0 3.4 0L12 18l-6-6-2.3 2.3a2.4 2.4 0 0 0 0 3.4Z" },
      { kind: "path", d: "m2 22 3-3" },
      { kind: "path", d: "M7.5 13.5 10 11" },
      { kind: "path", d: "M10.5 16.5 13 14" },
      { kind: "path", d: "m18 3-4 4h6l-4 4" },
    ],
  },
  power: {
    viewBox: "0 0 24 24",
    primitives: [
      { kind: "path", d: "M12 2v10" },
      { kind: "path", d: "M18.4 6.6a9 9 0 1 1-12.77.04" },
    ],
  },
  radio: {
    viewBox: "0 0 24 24",
    primitives: [
      { kind: "path", d: "M4.9 19.1C1 15.2 1 8.8 4.9 4.9" },
      { kind: "path", d: "M7.8 16.2c-2.3-2.3-2.3-6.1 0-8.5" },
      { kind: "circle", cx: 12, cy: 12, r: 2 },
      { kind: "path", d: "M16.2 7.8c2.3 2.3 2.3 6.1 0 8.5" },
      { kind: "path", d: "M19.1 4.9C23 8.8 23 15.1 19.1 19" },
    ],
  },
  "refresh-cw": {
    viewBox: "0 0 24 24",
    primitives: [
      { kind: "path", d: "M3 12a9 9 0 0 1 9-9 9.75 9.75 0 0 1 6.74 2.74L21 8" },
      { kind: "path", d: "M21 3v5h-5" },
      { kind: "path", d: "M21 12a9 9 0 0 1-9 9 9.75 9.75 0 0 1-6.74-2.74L3 16" },
      { kind: "path", d: "M8 16H3v5" },
    ],
  },
  stethoscope: {
    viewBox: "0 0 24 24",
    primitives: [
      { kind: "path", d: "M11 2v2" },
      { kind: "path", d: "M5 2v2" },
      { kind: "path", d: "M5 3H4a2 2 0 0 0-2 2v4a6 6 0 0 0 12 0V5a2 2 0 0 0-2-2h-1" },
      { kind: "path", d: "M8 15a6 6 0 0 0 12 0v-3" },
      { kind: "circle", cx: 20, cy: 10, r: 2 },
    ],
  },
  "wifi-off": {
    viewBox: "0 0 24 24",
    primitives: [
      { kind: "path", d: "M12 20h.01" },
      { kind: "path", d: "M8.5 16.429a5 5 0 0 1 7 0" },
      { kind: "path", d: "M5 12.859a10 10 0 0 1 5.17-2.69" },
      { kind: "path", d: "M19 12.859a10 10 0 0 0-2.007-1.523" },
      { kind: "path", d: "M2 8.82a15 15 0 0 1 4.177-2.643" },
      { kind: "path", d: "M22 8.82a15 15 0 0 0-11.288-3.764" },
      { kind: "path", d: "m2 2 20 20" },
    ],
  },
} as const satisfies Record<string, IconDefinition>;

/** 受控 SVG 图标名称联合类型。 */
export type IconName = keyof typeof ICON_DEFINITIONS;

/** 专属单色驱动图标名称联合类型。 */
export type DriverIconName = "driver-codex" | "driver-agy" | "driver-pi";

/** 全部已注册图标名称列表。 */
export const ICON_NAMES: readonly IconName[] = Object.keys(
  ICON_DEFINITIONS,
) as IconName[];

/**
 * 将驱动或配置标识（支持 `codex` / `codex:custom` / `agy` / `pi` 等）解析为对应单色驱动图标名。
 */
export function resolveDriverIconName(providerId: string | null | undefined): DriverIconName {
  const baseId = String(providerId ?? "").split(":")[0]?.trim().toLowerCase();
  if (baseId === "codex") return "driver-codex";
  if (baseId === "agy" || baseId === "antigravity") return "driver-agy";
  return "driver-pi";
}
