#!/usr/bin/env node
import { spawnSync } from 'node:child_process';
import crypto from 'node:crypto';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const ALLOWED_SEVERITIES = new Set(['P0', 'P1', 'P2']);
const SEVERITY_RANK = { P0: 0, P1: 1, P2: 2 };
const ALLOWED_IMAGE_EXTS = new Set(['.png', '.jpg', '.jpeg', '.webp']);
const MIME_BY_EXT = {
  '.png': 'image/png',
  '.jpg': 'image/jpeg',
  '.jpeg': 'image/jpeg',
  '.webp': 'image/webp',
};

/**
 * 打印脚本命令行用法说明。
 */
export function printUsage() {
  console.log(`用法:
  node testing/ai-qa/publish-issues.mjs <run-dir> (--ids BUG-01,BUG-02 | --all) [选项]

必填参数:
  <run-dir>                    本次 QA 运行产物目录（包含 issues.json 与截图）
  --ids <id1,id2,...>          仅发布人工确认的缺陷 ID 列表（逗号分隔）
  --all                        发布当前清单内全部符合严重度阈值的缺陷

可选参数:
  --min-severity <P0|P1|P2>    仅发布不低于指定严重度的缺陷（默认 P2，即全部）
  --dry-run                    仅查重与预览渲染结果，不上传图片也不创建 Issue
  --no-upload                  不上传截图到 Cloudinary（正文保留本地相对路径占位）
  --skip-dedupe                跳过 GitHub 存量 ai-ui-qa Issue 查重
  --cleanup                    全部成功后自动删除本次本地产物目录（仅限 artifacts/<run>）
  --repo <owner/name>          指定目标 GitHub 仓库（默认使用当前目录 gh 上下文）
  -h, --help                   显示帮助信息`);
}

/**
 * 解析命令行参数。
 *
 * @param {string[]} argv 命令行参数数组（不含 node 与脚本路径）
 * @returns {object} 解析后的结构化参数对象
 */
export function parseCliArgs(argv) {
  const opts = {
    runDir: '',
    ids: [],
    all: false,
    minSeverity: 'P2',
    dryRun: false,
    noUpload: false,
    skipDedupe: false,
    cleanup: false,
    repo: '',
    help: false,
  };

  const positionals = [];
  for (let i = 0; i < argv.length; i += 1) {
    const arg = argv[i];
    if (arg === '-h' || arg === '--help') {
      opts.help = true;
    } else if (arg === '--all') {
      opts.all = true;
    } else if (arg === '--dry-run') {
      opts.dryRun = true;
    } else if (arg === '--no-upload') {
      opts.noUpload = true;
    } else if (arg === '--skip-dedupe') {
      opts.skipDedupe = true;
    } else if (arg === '--cleanup') {
      opts.cleanup = true;
    } else if (arg === '--ids') {
      const val = argv[i + 1];
      if (!val || val.startsWith('--')) {
        throw new Error('--ids 缺少逗号分隔的缺陷 ID 参数');
      }
      i += 1;
      opts.ids.push(
        ...val
          .split(',')
          .map(s => s.trim())
          .filter(Boolean),
      );
    } else if (arg === '--min-severity') {
      const val = argv[i + 1];
      if (!val || val.startsWith('--')) {
        throw new Error('--min-severity 缺少严重度参数（P0 | P1 | P2）');
      }
      i += 1;
      opts.minSeverity = normalizeSeverity(val);
    } else if (arg === '--repo') {
      const val = argv[i + 1];
      if (!val || val.startsWith('--')) {
        throw new Error('--repo 缺少仓库参数（格式：owner/name）');
      }
      i += 1;
      opts.repo = val.trim();
    } else if (arg.startsWith('-')) {
      throw new Error(`未知参数：${arg}`);
    } else {
      positionals.push(arg);
    }
  }

  if (positionals.length > 1) {
    throw new Error(`仅支持指定一个产物目录，多余参数：${positionals.slice(1).join(' ')}`);
  }
  opts.runDir = positionals[0] || '';
  return opts;
}

/**
 * 规范化严重度枚举（P0 / P1 / P2），非法值抛出错误。
 *
 * @param {string} raw 原始严重度字符串
 * @returns {'P0' | 'P1' | 'P2'} 规范化后的严重度
 */
export function normalizeSeverity(raw) {
  const normalized = String(raw || '')
    .trim()
    .toUpperCase();
  if (!ALLOWED_SEVERITIES.has(normalized)) {
    throw new Error(`无效严重度 "${raw}"，仅允许 P0 / P1 / P2`);
  }
  return /** @type {'P0' | 'P1' | 'P2'} */ (normalized);
}

/**
 * 过滤路径或 public_id 片段中的非安全字符。
 *
 * @param {string} raw 原始片段
 * @param {string} fallback 过滤后为空时的回退名称
 * @returns {string} 仅包含字母、数字、点、下划线和连字符的安全字符串
 */
export function sanitizePathSegment(raw, fallback = 'item') {
  const cleaned = String(raw || '')
    .trim()
    .replace(/[^a-zA-Z0-9._-]+/g, '-')
    .replace(/^-+|-+$/g, '');
  return cleaned || fallback;
}

/**
 * 从环境变量解析 Cloudinary 配置（不返回也不记录任何明文密钥到日志）。
 *
 * @param {Record<string, string | undefined>} [env] 环境变量字典
 * @returns {{ cloudName: string, apiKey: string, apiSecret: string }} Cloudinary 配置
 */
export function resolveCloudinaryConfig(env = process.env) {
  let cloudName = (env.CLOUDINARY_CLOUD_NAME || '').trim();
  let apiKey = (env.CLOUDINARY_API_KEY || '').trim();
  let apiSecret = (env.CLOUDINARY_API_SECRET || '').trim();

  if (!cloudName || !apiKey || !apiSecret) {
    const rawUrl = (env.CLOUDINARY_URL || '').trim();
    if (rawUrl) {
      let parsed;
      try {
        parsed = new URL(rawUrl);
      } catch {
        throw new Error('环境变量 CLOUDINARY_URL 格式无效（无法解析，请检查后重试）');
      }
      if (parsed.protocol !== 'cloudinary:') {
        throw new Error('环境变量 CLOUDINARY_URL 协议必须为 cloudinary://');
      }
      cloudName = cloudName || decodeURIComponent(parsed.hostname || '').trim();
      apiKey = apiKey || decodeURIComponent(parsed.username || '').trim();
      apiSecret = apiSecret || decodeURIComponent(parsed.password || '').trim();
    }
  }

  const missing = [];
  if (!cloudName) missing.push('CLOUDINARY_CLOUD_NAME');
  if (!apiKey) missing.push('CLOUDINARY_API_KEY');
  if (!apiSecret) missing.push('CLOUDINARY_API_SECRET');

  if (missing.length > 0) {
    throw new Error(
      `缺少 Cloudinary 环境变量：${missing.join(', ')}（或配置有效的 CLOUDINARY_URL）`,
    );
  }

  return { cloudName, apiKey, apiSecret };
}

/**
 * 按 Cloudinary Signed Upload 规范计算参数 SHA-1 签名。
 *
 * @param {Record<string, string | number | undefined | null>} params 参与签名的参数字典
 * @param {string} apiSecret Cloudinary API Secret
 * @returns {string} 小写十六进制 SHA-1 签名
 */
export function signCloudinaryParams(params, apiSecret) {
  if (!apiSecret) {
    throw new Error('缺少 Cloudinary API Secret，无法生成上传签名');
  }
  const serialized = Object.keys(params)
    .filter(key => {
      const value = params[key];
      return value !== undefined && value !== null && String(value) !== '';
    })
    .sort()
    .map(key => `${key}=${params[key]}`)
    .join('&');

  return crypto.createHash('sha1').update(`${serialized}${apiSecret}`, 'utf8').digest('hex');
}

/**
 * 校验截图相对路径位于 runDir 内部且属于受支持的图片文件。
 *
 * @param {string} runDir 本次产物根目录
 * @param {string} relPath issues.json 中记录的相对路径
 * @param {boolean} [mustExist=true] 是否校验磁盘文件存在
 * @returns {string} 解析后的绝对路径
 */
export function resolveSafeScreenshotPath(runDir, relPath, mustExist = true) {
  if (typeof relPath !== 'string' || !relPath.trim()) {
    throw new Error('截图路径不能为空');
  }
  const baseDir = path.resolve(runDir);
  const resolved = path.resolve(baseDir, relPath.trim());
  const relative = path.relative(baseDir, resolved);

  if (!relative || relative.startsWith('..') || path.isAbsolute(relative)) {
    throw new Error(`截图路径越界，仅允许引用当前产物目录内文件：${relPath}`);
  }

  const ext = path.extname(resolved).toLowerCase();
  if (!ALLOWED_IMAGE_EXTS.has(ext)) {
    throw new Error(`不支持的截图扩展名（仅允许 png/jpg/jpeg/webp）：${relPath}`);
  }

  if (mustExist) {
    if (!fs.existsSync(resolved) || !fs.statSync(resolved).isFile()) {
      throw new Error(`截图文件不存在或不是普通文件：${relPath}`);
    }
  }

  return resolved;
}

/**
 * 规范化原子 Issue 标题，避免重复添加 [UI-QA] 前缀。
 *
 * @param {{ scenario?: string, severity: string, title: string }} issue 缺陷条目
 * @returns {string} 规范化后的 GitHub Issue 标题
 */
export function formatIssueTitle(issue) {
  const rawTitle = String(issue.title || '').trim();
  if (!rawTitle) {
    throw new Error(`缺陷 ${issue.id || '(未知)'} 缺少 title 字段`);
  }
  if (/^\[UI-QA\]/i.test(rawTitle)) {
    return rawTitle;
  }
  const scenario = String(issue.scenario || 'UI').trim();
  const severity = normalizeSeverity(issue.severity);
  return `[UI-QA][${scenario}][${severity}] ${rawTitle}`;
}

/**
 * 过滤并选择待发布的缺陷条目。
 *
 * @param {object[]} issues 清单中的全部缺陷条目
 * @param {{ ids?: string[], all?: boolean, minSeverity?: 'P0' | 'P1' | 'P2' }} options 筛选选项
 * @returns {object[]} 筛选并规范化后的待发布列表
 */
export function selectIssues(issues, options) {
  const { ids = [], all = false, minSeverity = 'P2' } = options;
  if (ids.length === 0 && !all) {
    throw new Error('必须显式传入 --ids <id1,id2,...> 或 --all，避免误发未经人工复核的条目');
  }

  const thresholdRank = SEVERITY_RANK[normalizeSeverity(minSeverity)];
  const wantedIds = new Set(ids.map(id => id.trim()));
  const byId = new Map();

  const normalizedList = issues.map((item, idx) => {
    if (!item || typeof item !== 'object') {
      throw new Error(`issues[${idx}] 必须是对象`);
    }
    const id = String(item.id || '').trim();
    if (!id) {
      throw new Error(`issues[${idx}] 缺少 id 字段`);
    }
    const severity = normalizeSeverity(item.severity);
    const normalized = { ...item, id, severity };
    byId.set(id, normalized);
    return normalized;
  });

  if (ids.length > 0) {
    const missingIds = [...wantedIds].filter(id => !byId.has(id));
    if (missingIds.length > 0) {
      throw new Error(`在 issues.json 中未找到指定 ID：${missingIds.join(', ')}`);
    }
  }

  return normalizedList.filter(item => {
    const matchesSelection = all || wantedIds.has(item.id);
    const matchesSeverity = SEVERITY_RANK[item.severity] <= thresholdRank;
    return matchesSelection && matchesSeverity;
  });
}

/**
 * 按标题忽略大小写与首尾空白查找重复的存量 Open Issue。
 *
 * @param {string} title 待建单标题
 * @param {Array<{ number: number, title: string, url: string }>} existingIssues 存量 Issue 列表
 * @returns {{ number: number, title: string, url: string } | null} 命中的重复 Issue
 */
export function findDuplicateIssue(title, existingIssues) {
  const needle = title.trim().toLowerCase();
  return existingIssues.find(item => String(item.title || '').trim().toLowerCase() === needle) || null;
}

/**
 * 渲染单条原子化 Issue 的 Markdown 正文。
 *
 * @param {object} issue 规范化后的缺陷条目
 * @param {object} meta 运行元信息（runId / targetUrl / baseCommit）
 * @param {Array<{ relPath: string, secureUrl?: string }>} screenshots 处理后的截图信息
 * @returns {string} 结构化 Markdown 正文
 */
export function renderIssueBody(issue, meta, screenshots) {
  const scenario = String(issue.scenario || '未知剧本').trim();
  const viewport = String(issue.viewport || '未指定').trim();
  const targetUrl = String(issue.targetUrl || meta.targetUrl || 'http://localhost:4174/?multinode=1').trim();
  const baseCommit = String(meta.baseCommit || 'unknown').trim();
  const runId = String(meta.runId || 'unknown').trim();

  const stepsLines = Array.isArray(issue.steps)
    ? issue.steps.map((step, index) => `${index + 1}. ${String(step).trim()}`)
    : [String(issue.steps || '（未提供复现步骤）').trim()];

  const actualText = String(issue.actual || '（未提供实际结果）').trim();
  const expectedText = String(issue.expected || '（未提供预期不变量）').trim();
  const consoleText = String(issue.consoleEvidence || '').trim();
  const suspectedModule = String(issue.suspectedModule || '待定位').trim();
  const e2eTarget = String(issue.e2eTarget || 'clients/tests/e2e/workbench-*.spec.ts').trim();
  const e2eAssertion = String(issue.e2eAssertion || '待补充最小回归断言').trim();

  const screenshotBlocks =
    screenshots.length > 0
      ? screenshots.map(shot => {
          const name = path.basename(shot.relPath);
          if (shot.secureUrl) {
            return `![${name}](${shot.secureUrl})`;
          }
          return `- 截图待附：\`${shot.relPath}\`（本地相对路径，当前未上传外部图床）`;
        })
      : ['- 无截图附件'];

  const consoleSection = consoleText
    ? `\n\`\`\`text\n${consoleText}\n\`\`\`\n`
    : '\n- 无额外 Console / DOM 报错摘录\n';

  return [
    `> **原子化说明**：本 Issue 由 Auriga AI UI QA 流程生成，对应单一独立根因（缺陷编号：\`${issue.id}\`，运行批次：\`${runId}\`）。`,
    '',
    '### 基本信息',
    `- **严重度**：\`${issue.severity}\``,
    `- **所属剧本与视口**：\`${scenario} / ${viewport}\``,
    `- **入口 URL**：\`${targetUrl}\``,
    `- **基线 Commit**：\`${baseCommit}\``,
    '',
    '### 复现步骤',
    ...stepsLines,
    '',
    '### 实际结果 vs 预期不变量',
    `- **实际结果**：${actualText}`,
    `- **预期不变量**：${expectedText}`,
    '',
    '### 客观证据',
    ...screenshotBlocks,
    consoleSection.trimEnd(),
    '',
    '### 疑似模块',
    `- \`${suspectedModule}\``,
    '',
    '### 验收与 E2E 回归要求',
    `- **目标 E2E 文件**：\`${e2eTarget}\``,
    `- **最小回归断言**：${e2eAssertion}`,
    '- 修复 PR 描述中请附带 `Fixes #<本Issue编号>` 以便合并后自动收口。',
    '',
  ].join('\n');
}

/**
 * 校验目标目录是否允许被 --cleanup 删除（必须严格位于 testing/ai-qa/artifacts/ 下的子目录）。
 *
 * @param {string} runDir 待清理的运行目录
 * @param {string} repoRoot 仓库根目录
 * @returns {boolean} 是否允许安全删除
 */
export function isSafeCleanupDir(runDir, repoRoot) {
  const artifactsRoot = path.resolve(repoRoot, 'testing', 'ai-qa', 'artifacts');
  const resolvedRunDir = path.resolve(runDir);
  const rel = path.relative(artifactsRoot, resolvedRunDir);
  if (!rel || rel === '.' || rel.startsWith('..') || path.isAbsolute(rel)) {
    return false;
  }
  return true;
}

/**
 * 通过 spawnSync 安全执行 gh CLI（禁止 Shell 拼接）。
 *
 * @param {string[]} args gh 参数数组
 * @returns {string} 标准输出文本
 */
function runGh(args) {
  const res = spawnSync('gh', args, { encoding: 'utf8', shell: false });
  if (res.error) {
    throw new Error(`执行 gh 失败：${res.error.message}`);
  }
  if (res.status !== 0) {
    const stderr = (res.stderr || '').trim();
    throw new Error(`gh 命令退出码 ${res.status}${stderr ? `：${stderr}` : ''}`);
  }
  return res.stdout || '';
}

/**
 * 查询 GitHub 仓库中现有的 Open ai-ui-qa Issue 列表。
 *
 * @param {string} repo 可选仓库 owner/name
 * @returns {Array<{ number: number, title: string, url: string }>} 存量 Issue 列表
 */
function fetchExistingQaIssues(repo) {
  const args = [
    'issue',
    'list',
    '--state',
    'open',
    '--label',
    'ai-ui-qa',
    '--limit',
    '200',
    '--json',
    'number,title,url',
  ];
  if (repo) {
    args.push('--repo', repo);
  }
  const stdout = runGh(args);
  const parsed = JSON.parse(stdout || '[]');
  return Array.isArray(parsed) ? parsed : [];
}

/**
 * 将单张本地截图签名上传至 Cloudinary，返回 HTTPS 图片直链（错误日志严禁包含密钥）。
 *
 * @param {{ absPath: string, relPath: string }} shot 截图路径信息
 * @param {string} runId 本次运行标识
 * @param {string} bugId 缺陷 ID
 * @param {number} index 截图序号
 * @param {{ cloudName: string, apiKey: string, apiSecret: string }} config Cloudinary 配置
 * @returns {Promise<string>} 上传后的 HTTPS secure_url
 */
async function uploadScreenshotToCloudinary(shot, runId, bugId, index, config) {
  const ext = path.extname(shot.absPath).toLowerCase();
  const mimeType = MIME_BY_EXT[ext] || 'application/octet-stream';
  const fileBuffer = fs.readFileSync(shot.absPath);

  const safeRun = sanitizePathSegment(runId, 'run');
  const safeBug = sanitizePathSegment(bugId, 'bug');
  const safeBase = sanitizePathSegment(path.basename(shot.absPath, ext), `shot-${index + 1}`);

  const folder = `auriga-ui-qa/${safeRun}`;
  const publicId = `${safeBug}-${safeBase}`;
  const timestamp = Math.floor(Date.now() / 1000);
  const signature = signCloudinaryParams({ folder, public_id: publicId, timestamp }, config.apiSecret);

  const form = new FormData();
  form.append('file', new Blob([fileBuffer], { type: mimeType }), path.basename(shot.absPath));
  form.append('api_key', config.apiKey);
  form.append('timestamp', String(timestamp));
  form.append('folder', folder);
  form.append('public_id', publicId);
  form.append('signature', signature);

  const endpoint = `https://api.cloudinary.com/v1_1/${encodeURIComponent(config.cloudName)}/image/upload`;
  let response;
  try {
    response = await fetch(endpoint, { method: 'POST', body: form });
  } catch {
    throw new Error(`上传截图失败（网络请求异常）：${shot.relPath}`);
  }

  let data;
  try {
    data = await response.json();
  } catch {
    data = null;
  }

  if (!response.ok) {
    const safeMsg = data?.error?.message ? String(data.error.message) : `HTTP ${response.status}`;
    throw new Error(`Cloudinary 上传失败（${shot.relPath}）：${safeMsg}`);
  }

  const secureUrl = typeof data?.secure_url === 'string' ? data.secure_url.trim() : '';
  if (!secureUrl.startsWith('https://')) {
    throw new Error(`Cloudinary 返回结果缺少有效的 HTTPS secure_url：${shot.relPath}`);
  }
  return secureUrl;
}

/**
 * 调用 gh issue create 创建单条原子 Issue（临时正文写系统 tmp 目录并立即清理）。
 *
 * @param {string} title 完整 Issue 标题
 * @param {string} body 正文 Markdown
 * @param {'P0' | 'P1' | 'P2'} severity 严重度
 * @param {string} repo 可选仓库 owner/name
 * @returns {string} 新建 Issue URL
 */
function createGitHubIssue(title, body, severity, repo) {
  const priorityLabel = `priority:${severity.toLowerCase()}`;
  const tmpFile = path.join(
    os.tmpdir(),
    `auriga-qa-issue-${process.pid}-${Date.now()}-${crypto.randomBytes(4).toString('hex')}.md`,
  );
  fs.writeFileSync(tmpFile, body, 'utf8');
  try {
    const args = [
      'issue',
      'create',
      '--title',
      title,
      '--label',
      'bug',
      '--label',
      'ai-ui-qa',
      '--label',
      priorityLabel,
      '--body-file',
      tmpFile,
    ];
    if (repo) {
      args.push('--repo', repo);
    }
    return runGh(args).trim();
  } finally {
    fs.rmSync(tmpFile, { force: true });
  }
}

/**
 * 主执行入口。
 */
export async function main() {
  const opts = parseCliArgs(process.argv.slice(2));
  if (opts.help) {
    printUsage();
    return;
  }
  if (!opts.runDir) {
    printUsage();
    throw new Error('缺少产物目录参数 <run-dir>');
  }

  const resolvedRunDir = path.resolve(opts.runDir);
  const manifestPath = path.join(resolvedRunDir, 'issues.json');
  if (!fs.existsSync(manifestPath)) {
    throw new Error(`未找到清单文件：${manifestPath}`);
  }

  const manifest = JSON.parse(fs.readFileSync(manifestPath, 'utf8'));
  if (!Array.isArray(manifest.issues)) {
    throw new Error('issues.json 缺少 issues 数组');
  }

  const runId = String(manifest.runId || path.basename(resolvedRunDir)).trim();
  const selected = selectIssues(manifest.issues, {
    ids: opts.ids,
    all: opts.all,
    minSeverity: opts.minSeverity,
  });

  if (selected.length === 0) {
    console.log('没有符合筛选条件的缺陷需要发布。');
    return;
  }

  // 先校验所有目标条目与截图路径，避免中途才发现本地路径异常
  const prepared = selected.map(issue => {
    const fullTitle = formatIssueTitle(issue);
    const rawShots = Array.isArray(issue.screenshots) ? issue.screenshots : [];
    const shots = rawShots.map(relPath => ({
      relPath: String(relPath),
      absPath: resolveSafeScreenshotPath(resolvedRunDir, String(relPath), true),
    }));
    return { issue, fullTitle, shots };
  });

  let existingIssues = [];
  if (!opts.skipDedupe) {
    existingIssues = fetchExistingQaIssues(opts.repo);
  }

  // 仅当存在未重复条目且需要真实上传图片时，提前校验 Cloudinary 凭据
  const needsCloudinary =
    !opts.dryRun &&
    !opts.noUpload &&
    prepared.some(entry => {
      const dup = opts.skipDedupe ? null : findDuplicateIssue(entry.fullTitle, existingIssues);
      return !dup && entry.shots.length > 0;
    });
  const cloudinaryConfig = needsCloudinary ? resolveCloudinaryConfig() : null;

  let createdCount = 0;
  let duplicateCount = 0;
  let failedCount = 0;

  for (const entry of prepared) {
    const dup = opts.skipDedupe ? null : findDuplicateIssue(entry.fullTitle, existingIssues);
    if (dup) {
      duplicateCount += 1;
      console.log(`[SKIP-DUP] ${entry.issue.id} 已存在存量 Issue #${dup.number}: ${dup.url}`);
      continue;
    }

    if (opts.dryRun) {
      const previewBody = renderIssueBody(
        entry.issue,
        { runId, targetUrl: manifest.targetUrl, baseCommit: manifest.baseCommit },
        entry.shots.map(s => ({ relPath: s.relPath })),
      );
      console.log(`[DRY-RUN] ${entry.issue.id} -> ${entry.fullTitle}`);
      console.log(`  labels: bug, ai-ui-qa, priority:${entry.issue.severity.toLowerCase()}`);
      console.log(`  screenshots (${entry.shots.length}): ${entry.shots.map(s => s.relPath).join(', ') || '无'}`);
      console.log(`  bodyLength: ${previewBody.length} chars`);
      continue;
    }

    try {
      const uploadedShots = [];
      for (let idx = 0; idx < entry.shots.length; idx += 1) {
        const shot = entry.shots[idx];
        if (opts.noUpload) {
          uploadedShots.push({ relPath: shot.relPath });
        } else {
          const secureUrl = await uploadScreenshotToCloudinary(
            shot,
            runId,
            entry.issue.id,
            idx,
            cloudinaryConfig,
          );
          uploadedShots.push({ relPath: shot.relPath, secureUrl });
        }
      }

      const body = renderIssueBody(
        entry.issue,
        { runId, targetUrl: manifest.targetUrl, baseCommit: manifest.baseCommit },
        uploadedShots,
      );
      const issueUrl = createGitHubIssue(entry.fullTitle, body, entry.issue.severity, opts.repo);
      createdCount += 1;
      console.log(`[CREATED] ${entry.issue.id} -> ${issueUrl}`);
    } catch (err) {
      failedCount += 1;
      const msg = err instanceof Error ? err.message : String(err);
      console.error(`[FAILED] ${entry.issue.id}: ${msg}`);
    }
  }

  console.log(
    `汇总：共选中 ${prepared.length} 条，新建 ${createdCount} 条，重复跳过 ${duplicateCount} 条，失败 ${failedCount} 条。`,
  );

  if (failedCount > 0) {
    if (opts.cleanup) {
      console.warn('存在失败条目，已保留本地产物目录以便排查与重试。');
    }
    process.exitCode = 1;
    return;
  }

  if (opts.cleanup && !opts.dryRun) {
    const scriptDir = path.dirname(fileURLToPath(import.meta.url));
    const repoRoot = path.resolve(scriptDir, '..', '..');
    if (!isSafeCleanupDir(resolvedRunDir, repoRoot)) {
      throw new Error(
        `拒绝清理非 artifacts 子目录路径：${resolvedRunDir}（仅允许清理 testing/ai-qa/artifacts/<run>）`,
      );
    }
    fs.rmSync(resolvedRunDir, { recursive: true, force: true });
    console.log(`[CLEANUP] 已清空本次本地产物目录：${resolvedRunDir}`);
  }
}

const isMainModule =
  Boolean(process.argv[1]) && path.resolve(process.argv[1]) === fileURLToPath(import.meta.url);

if (isMainModule) {
  main().catch(err => {
    const msg = err instanceof Error ? err.message : String(err);
    console.error(`错误：${msg}`);
    process.exit(1);
  });
}
