/**
 * 生成 `01-双轨与图标/` 定稿规范卡（2 张统一 780×440）：
 * - A-双轨三主题实景.html：展示已定稿的方案 B 三角曜石盾 + 方案 B Duotone 左5右3在三套主题下的 1:1 真实双轨。
 * - B-8枚图标放大图谱.html：展示全部 8 枚 Duotone 图标常规态 / 激活态与三主题切换标的放大规范。
 */

const OFFICIAL_SHIELD_PATH =
  'M513.2 112.4L650 348.1L735.4 501.4L750.9 524.7L846 695.4L869.3 732.3L900.3 790.5L948.8 872L951.7 880.7L749.9 880.7L743.1 872L729.6 842.9L708.2 806L692.7 784.7L652.9 744.9L647.1 742.9L645.2 744.9L583.1 744.9L569.5 727.4L563.7 725.5L546.2 727.4L544.3 725.5L524.9 725.5L522.9 723.5L458.9 723.5L457 725.5L422.1 727.4L361.9 739.1L347.4 755.6L274.6 880.7L71.9 879.7L236.8 594.5L322.1 441.3L353.2 390.8L405.6 295.8L459.9 204.6L489 150.2Z';
const OFFICIAL_SHIELD_INNER_PATH =
  'M513.2 112.3L529.3 138.6L603.9 270.5L636.1 324.9L679.4 402.5L746.8 518.9L952 879.7L949.8 881L749.9 880.7L747.1 877.8L721.6 829.3L707.7 806L685.9 777.7L660.2 753.6L659.8 751.7L680.1 727.7L687.9 733.8L713.9 759.4L729.2 778.8L744.8 802.1L767.4 842.2L887.7 842.8L888.2 840.9L513.2 185.7L508.7 191L442.7 305.5L172.8 776.9L173.7 778.6L220.3 754.7L274.6 731.6L332.8 713.2L334.8 711.8L417.8 571.2L420.1 567.6L422.1 567.2L429.1 584.8L437.8 600.3L422.7 627.5L379.3 699.3L429.8 690.9L457 688.9L507.4 688.6L540.4 691.4L542.3 693.5L558.2 726.5L554 727.2L511.3 723.7L462.8 724.2L412.4 729.7L358 740.1L340 769.1L277.4 877.8L274.6 881L72.8 880.6L72 879.7L74.1 875.8L222.9 617.8L320.6 445.1L347.1 400.5L487.5 154.1L509 117.3ZM503.5 324.2L512 365.6L513.2 390.2L522.9 377.9L546.2 354.8L579.2 328.1L580.2 328.7L581.8 334.6L585.4 361.7L585.7 379.2L583.5 396.6L576.4 419.9L624.2 470.4L622.9 507.2L624.7 516.9L657.5 596.5L683.3 662.4L679.1 697.4L676.6 709L647.1 743.5L645.2 744.6L581.1 743.9L556.8 693.5L561.7 690.6L588.9 682.7L591.7 685.7L603 710.9L610.3 711.9L637.4 711.6L641.7 707.1L645.6 699.3L649.7 666.3L643.9 648.8L592.1 524.7L592.4 485.9L553.2 443.2L541.4 429.6L540.8 427.7L564.7 365.6L564.7 363.7L563.7 363L537.2 394.7L515.2 418.6L513.2 418.5L509.4 412.6L507.4 412.1L503.5 418L470.6 433.5L465.8 447.1L463.9 462.6L463.6 553.8L464.1 557.7L467.5 565.4L478.3 579.8L490 589.7L507.4 601.3L524.9 610.4L536.5 615L542.3 618.9L595.6 674.1L594.7 675.2L581.1 680.7L563.7 686.5L562.2 685.7L521 645L515.2 641.1L482.2 624.3L468.6 614.9L458.9 606.6L449.2 596.1L441.1 584.8L435 571.2L431.4 557.7L430.5 546L430.5 464.5L431.4 452.9L436 431.6L443.4 412.6L449.2 407.3L455.1 404.4L451.5 402.5L450.5 400.5L450.8 394.7L452.7 386.9L460.2 369.5L468.6 356.7L478.3 345.4L495.8 329.6ZM457 403.3L484.8 390.8L489.3 355.9L488 355.1L477.7 369.5L456 402.5ZM138.8 841.9L257.2 842.2L306.6 757.5L305.7 755.6L261 772.2L216.4 793.3L177.6 814.7L158.2 826.7L138.8 840.5Z';

function shieldSvg(theme, size = 32) {
  const stops = theme === 'daylight'
    ? ['#2b2e3d', '#181a24', '#0e1017']
    : theme === 'slate'
      ? ['#22334d', '#162338', '#0d1626']
      : ['#2c2842', '#191729', '#0f0e19'];
  const rim = theme === 'daylight' ? 'rgba(20,22,34,0.16)' : 'rgba(255,255,255,0.22)';
  const gid = `sh-${theme}-${size}`;
  return `<svg viewBox="30 70 964 854" width="${size}" height="${size}" fill="none" aria-hidden="true">
    <defs><linearGradient id="${gid}" x1="200" y1="80" x2="824" y2="940" gradientUnits="userSpaceOnUse">
      <stop offset="0%" stop-color="${stops[0]}"/><stop offset="55%" stop-color="${stops[1]}"/><stop offset="100%" stop-color="${stops[2]}"/>
    </linearGradient></defs>
    <path d="${OFFICIAL_SHIELD_PATH}" stroke="${rim}" stroke-width="52" stroke-linejoin="round"/>
    <path d="${OFFICIAL_SHIELD_PATH}" fill="url(#${gid})" stroke="url(#${gid})" stroke-width="44" stroke-linejoin="round"/>
    <path fill="#f6f6fb" fill-rule="evenodd" d="${OFFICIAL_SHIELD_INNER_PATH}"/>
  </svg>`;
}

function duo(inner, size = 18) {
  return `<svg viewBox="0 0 24 24" width="${size}" height="${size}" fill="none" stroke="currentColor" stroke-width="1.75" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">${inner}</svg>`;
}

const ICONS = {
  tree: '<path d="M3.5 6.5A2 2 0 0 1 5.5 4.5h4l2 2h7a2 2 0 0 1 2 2v9a2 2 0 0 1-2 2h-13a2 2 0 0 1-2-2z" fill="currentColor" fill-opacity="0.16"/><path d="M8 11.5h8"/><path d="M8 15h5"/>',
  chats: '<path d="M20.5 13.5a2.5 2.5 0 0 1-2.5 2.5H8.5L4 19.5V6.5A2.5 2.5 0 0 1 6.5 4H18a2.5 2.5 0 0 1 2.5 2.5z" fill="currentColor" fill-opacity="0.16"/><circle cx="9" cy="10" r="1" fill="currentColor" stroke="none"/><circle cx="12.25" cy="10" r="1" fill="currentColor" stroke="none"/><circle cx="15.5" cy="10" r="1" fill="currentColor" stroke="none"/>',
  archived: '<rect x="3" y="4" width="18" height="4.5" rx="1.2" fill="currentColor" fill-opacity="0.24"/><path d="M5 8.5V18a2 2 0 0 0 2 2h10a2 2 0 0 0 2-2V8.5" fill="currentColor" fill-opacity="0.10"/><path d="M10 13.5h4"/>',
  themeDaylight: '<circle cx="12" cy="12" r="4.2" fill="currentColor" fill-opacity="0.22"/><path d="M12 2.8v2"/><path d="M12 19.2v2"/><path d="m5.3 5.3 1.4 1.4"/><path d="m17.3 17.3 1.4 1.4"/><path d="M2.8 12h2"/><path d="M19.2 12h2"/><path d="m6.7 17.3-1.4 1.4"/><path d="m18.7 5.3-1.4 1.4"/>',
  themeSlate: '<circle cx="12" cy="12" r="8" fill="currentColor" fill-opacity="0.14"/><path d="M12 4a8 8 0 0 1 0 16z" fill="currentColor" fill-opacity="0.45" stroke="none"/>',
  themeObsidian: '<path d="M20 14.5A8 8 0 1 1 9.5 4a6.4 6.4 0 0 0 10.5 10.5z" fill="currentColor" fill-opacity="0.22"/>',
  settings: '<path d="M12 3.2 19.6 7.6v8.8L12 20.8 4.4 16.4V7.6z" fill="currentColor" fill-opacity="0.14"/><circle cx="12" cy="12" r="3.1" fill="currentColor" fill-opacity="0.20"/>',
  files: '<path d="M14 3H7a2 2 0 0 0-2 2v14a2 2 0 0 0 2 2h10a2 2 0 0 0 2-2V8z" fill="currentColor" fill-opacity="0.14"/><path d="M14 3v5h5" fill="currentColor" fill-opacity="0.24"/><path d="M9 13h6"/><path d="M9 16.5h4"/>',
  plan: '<rect x="4" y="3.5" width="16" height="17" rx="2.5" fill="currentColor" fill-opacity="0.14"/><path d="m8 10 1.5 1.5 3-3"/><path d="M14.5 10H17"/><path d="M8 15h9"/>',
  subagents: '<circle cx="12" cy="5.5" r="2.7" fill="currentColor" fill-opacity="0.26"/><circle cx="5.8" cy="18" r="2.4" fill="currentColor" fill-opacity="0.16"/><circle cx="18.2" cy="18" r="2.4" fill="currentColor" fill-opacity="0.16"/><path d="M12 8.2V12"/><path d="M12 12 7.4 16"/><path d="M12 12l4.6 4"/>',
};

const THEME_COLS = [
  {
    id: 'daylight', label: 'Daylight 清透浅色', themeIcon: ICONS.themeDaylight,
    canvas: '#ffffff', rail: '#f2f4f8', border: 'rgba(15,23,42,0.09)',
    text: '#0f172a', muted: '#555f73', accent: '#5346df', activeBg: 'rgba(83,70,223,0.11)',
    warnBg: '#9a5200', runBg: '#047857', runText: '#ffffff',
  },
  {
    id: 'slate', label: 'Slate 深海蓝灰', themeIcon: ICONS.themeSlate,
    canvas: '#161f30', rail: '#0d1421', border: 'rgba(148,163,184,0.16)',
    text: '#f1f5f9', muted: '#a2b6cf', accent: '#38bdf8', activeBg: 'rgba(56,189,248,0.14)',
    warnBg: '#d97706', runBg: '#34d399', runText: '#052218',
  },
  {
    id: 'obsidian', label: 'Obsidian 深空黑', themeIcon: ICONS.themeObsidian,
    canvas: '#13151c', rail: '#0b0c10', border: 'rgba(255,255,255,0.09)',
    text: '#eef0f6', muted: '#9099b1', accent: '#a99cff', activeBg: 'rgba(124,110,246,0.16)',
    warnBg: '#d97706', runBg: '#10b981', runText: '#042217',
  },
];

export const RAIL_SHOWCASE_CARDS = [
  {
    id: '01-双轨与图标/A-双轨三主题实景.html',
    html() {
      const cols = THEME_COLS.map(t => `
        <div class="tcol" style="background:${t.canvas};border-color:${t.border};color:${t.text};">
          <div class="thead" style="border-color:${t.border};color:${t.muted};">${t.label}</div>
          <div class="tbody">
            <div class="rail" style="background:${t.rail};border-right:1px solid ${t.border};">
              <div class="brand">${shieldSvg(t.id, 32)}<span class="bdot" style="background:${t.runBg};border-color:${t.rail};"></span></div>
              <div class="grp">
                <div class="rbtn" style="background:${t.activeBg};color:${t.accent};">${duo(ICONS.tree)}</div>
                <div class="rbtn" style="color:${t.muted};">${duo(ICONS.chats)}<span class="badge" style="background:${t.warnBg};border-color:${t.rail};">2</span></div>
                <div class="rbtn" style="color:${t.muted};">${duo(ICONS.archived)}</div>
              </div>
              <div class="sp"></div>
              <div class="grp">
                <div class="rbtn" style="color:${t.muted};">${duo(t.themeIcon)}</div>
                <div class="rbtn" style="color:${t.muted};">${duo(ICONS.settings)}</div>
              </div>
            </div>
            <div class="mid">
              <div class="tag" style="color:${t.muted};">左轨 48px</div>
              <div class="tag" style="color:${t.muted};">右轨 48px</div>
              <div class="note" style="color:${t.muted};">首排图标 top 65px 零误差对齐 · 无分割线</div>
            </div>
            <div class="rail" style="background:${t.rail};border-left:1px solid ${t.border};padding-top:65px;">
              <div class="grp">
                <div class="rbtn" style="background:${t.activeBg};color:${t.accent};">${duo(ICONS.files)}<span class="tdot" style="background:#f59e0b;border-color:${t.rail};"></span></div>
                <div class="rbtn" style="color:${t.muted};">${duo(ICONS.plan)}<span class="tdot" style="background:${t.runBg};border-color:${t.rail};"></span></div>
                <div class="rbtn" style="color:${t.muted};">${duo(ICONS.subagents)}<span class="badge" style="background:${t.runBg};color:${t.runText};border-color:${t.rail};">1</span></div>
              </div>
            </div>
          </div>
        </div>`).join('');

      return `<!DOCTYPE html>
<html lang="zh-CN">
<head>
  <meta charset="UTF-8" />
  <title>A · 双轨三主题实景（方案 B 三角盾 + Duotone）</title>
  <meta name="canvas-width" content="780" />
  <meta name="canvas-height" content="440" />
  <meta name="canvas-description" content="已定稿双轨规范：48px 对称双轨、方案 B 官方三角曜石盾、方案 B 轻双色 Duotone 8 图标，三套主题 1:1 实景对照。" />
  <style>
    * { box-sizing: border-box; }
    html, body { margin: 0; width: 100%; height: 100%; font-family: "Inter", -apple-system, "PingFang SC", "Microsoft YaHei", sans-serif; overflow: hidden; }
    .grid { display: grid; grid-template-columns: repeat(3, 1fr); width: 100%; height: 100%; }
    .tcol { display: flex; flex-direction: column; border-right: 1px solid transparent; }
    .tcol:last-child { border-right: none; }
    .thead { height: 32px; font-size: 11.5px; font-weight: 600; display: flex; align-items: center; justify-content: center; border-bottom: 1px solid transparent; flex-shrink: 0; }
    .tbody { flex: 1; display: flex; min-height: 0; }
    .rail { width: 48px; flex-shrink: 0; display: flex; flex-direction: column; align-items: center; padding: 10px 0 12px; gap: 21px; }
    .brand { width: 34px; height: 34px; display: flex; align-items: center; justify-content: center; position: relative; }
    .bdot { position: absolute; right: 0; bottom: 0; width: 9px; height: 9px; border-radius: 50%; border: 2px solid transparent; }
    .grp { display: flex; flex-direction: column; align-items: center; gap: 5px; }
    .sp { flex: 1; }
    .rbtn { width: 34px; height: 34px; border-radius: 9px; display: flex; align-items: center; justify-content: center; position: relative; }
    .badge { position: absolute; top: 1px; right: 1px; min-width: 14px; height: 14px; padding: 0 3.5px; border-radius: 999px; color: #fff; font-size: 9.5px; font-weight: 700; display: flex; align-items: center; justify-content: center; border: 2px solid transparent; }
    .tdot { position: absolute; top: 5px; right: 5px; width: 7px; height: 7px; border-radius: 50%; border: 1.5px solid transparent; }
    .mid { flex: 1; display: flex; flex-direction: column; align-items: center; justify-content: center; gap: 8px; padding: 14px; text-align: center; }
    .tag { font-size: 11px; font-weight: 600; font-family: ui-monospace, Menlo, monospace; }
    .note { font-size: 10.5px; line-height: 1.5; opacity: 0.75; margin-top: 6px; }
  </style>
</head>
<body><div class="grid">${cols}</div></body>
</html>`;
    },
  },
  {
    id: '01-双轨与图标/B-8枚图标放大图谱.html',
    html() {
      const specs = [
        { side: '左 1', name: '目录', desc: '项目与会话树导航', svg: ICONS.tree },
        { side: '左 2', name: '会话', desc: '按待处理/运行/空闲分组', svg: ICONS.chats },
        { side: '左 3', name: '归档', desc: '只读历史会话归档箱', svg: ICONS.archived },
        {
          side: '左 4',
          name: '主题',
          desc: '仅 3 套主题一键轮换',
          themes: [
            { label: 'Daylight', svg: ICONS.themeDaylight, cls: 'active' },
            { label: 'Slate', svg: ICONS.themeSlate, cls: 'idle' },
            { label: 'Obsidian', svg: ICONS.themeObsidian, cls: 'idle' },
          ],
        },
        { side: '左 5', name: '设置', desc: '打开工作台设置中心', svg: ICONS.settings },
        { side: '右 1', name: '文件', desc: '工作区文件树与双栏 Diff', svg: ICONS.files },
        { side: '右 2', name: '任务', desc: '单向只读任务计划清单', svg: ICONS.plan },
        { side: '右 3', name: '子代理', desc: '主子智能体协作与详情', svg: ICONS.subagents },
      ];
      const cards = specs.map(s => `
        <div class="card">
          <div class="row-top">
            <span class="pos">${s.side}</span>
            <span class="title">${s.name}</span>
          </div>
          <div class="preview">
            ${s.themes
              ? s.themes.map(t => `<span class="tchip"><span class="box ${t.cls}" title="${t.label}">${duo(t.svg, 20)}</span><span class="tlabel">${t.label}</span></span>`).join('')
              : `<span class="box idle" title="常规态">${duo(s.svg, 22)}</span><span class="box active" title="激活态">${duo(s.svg, 22)}</span>`}
          </div>
          <div class="desc">${s.desc}</div>
        </div>`).join('');

      return `<!DOCTYPE html>
<html lang="zh-CN">
<head>
  <meta charset="UTF-8" />
  <title>B · 8 枚双色图标放大规范（Duotone）</title>
  <meta name="canvas-width" content="780" />
  <meta name="canvas-height" content="440" />
  <meta name="canvas-description" content="集中展示方案 B 轻双色线面（1.75px 描边 + 柔色内底）全部 8 枚双轨图标的常规态与激活态放大细节。" />
  <style>
    * { box-sizing: border-box; }
    html, body { margin: 0; width: 100%; height: 100%; font-family: "Inter", -apple-system, "PingFang SC", "Microsoft YaHei", sans-serif; background: #f8fafc; color: #0f172a; overflow: hidden; }
    .wrap { padding: 16px 18px; height: 100%; display: flex; flex-direction: column; gap: 12px; }
    .head { display: flex; align-items: center; justify-content: space-between; }
    .head-left { display: flex; align-items: center; gap: 10px; }
    h1 { margin: 0; font-size: 14px; font-weight: 700; }
    .sub { font-size: 11.5px; color: #64748b; }
    .grid { flex: 1; display: grid; grid-template-columns: repeat(4, 1fr); gap: 10px; }
    .card { background: #ffffff; border: 1px solid rgba(15,23,42,0.09); border-radius: 12px; padding: 12px; display: flex; flex-direction: column; gap: 10px; }
    .row-top { display: flex; align-items: center; gap: 6px; }
    .pos { font-size: 10px; font-weight: 600; font-family: ui-monospace, Menlo, monospace; color: #64748b; background: #f1f5f9; padding: 2px 6px; border-radius: 999px; }
    .title { font-size: 13px; font-weight: 700; color: #0f172a; }
    .preview { display: flex; align-items: center; gap: 8px; flex: 1; }
    .box { width: 38px; height: 38px; border-radius: 10px; display: inline-flex; align-items: center; justify-content: center; }
    .tchip { display: inline-flex; flex-direction: column; align-items: center; gap: 4px; }
    .tchip .box { width: 34px; height: 34px; border-radius: 9px; }
    .tlabel { font-size: 9.5px; color: #64748b; font-weight: 600; letter-spacing: 0.01em; }
    .box.idle { background: #f2f4f8; color: #555f73; }
    .box.active { background: rgba(83,70,223,0.12); color: #5346df; }
    .desc { font-size: 11px; color: #64748b; line-height: 1.35; }
  </style>
</head>
<body>
  <div class="wrap">
    <div class="head">
      <div class="head-left">
        ${shieldSvg('daylight', 26)}
        <div>
          <h1>Auriga 双轨图标规范 · 方案 B（Duotone 轻双色线面）</h1>
          <div class="sub">1.75px 均匀描边 + 14%–26% 半透明柔色内底 · 常规态 / 激活态对照</div>
        </div>
      </div>
    </div>
    <div class="grid">${cards}</div>
  </div>
</body>
</html>`;
    },
  },
];
