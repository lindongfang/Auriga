import { constants, existsSync, statSync } from 'node:fs';
import { copyFile, mkdir, readdir, readFile, rm, writeFile } from 'node:fs/promises';
import { spawnSync } from 'node:child_process';
import { dirname, join, relative, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import {
  TAURI_FORBIDDEN_PATTERN,
  extractInlineScriptsFromHtml,
  stripJsComments,
  validateDesktopNoPwa,
  validateNoRawNavigatorLocks,
  validateServiceWorkerBehavior,
} from './arch-check.mjs';
import { discoverWorkspaceDirs } from './dependency-check.mjs';

const tscBin = resolve('node_modules/typescript/bin/tsc');

/**
 * 执行构建子步骤并在非零退出时终止。
 * @param {string} command
 * @param {string[]} args
 * @param {string} label
 */
function runStep(command, args, label) {
  const result = spawnSync(command, args, { stdio: 'inherit' });
  if (result.status !== 0) {
    console.error(`build step failed: ${label}`);
    process.exit(result.status ?? 1);
  }
}

/**
 * 递归读取目录下全部文件内容，用于构建产物边界自检。
 * @param {string} dir
 * @param {string} baseDir
 * @returns {Promise<Array<{ relPath: string, content: string }>>}
 */
async function readDirectoryFiles(dir, baseDir = dir) {
  const entries = await readdir(dir, { withFileTypes: true });
  /** @type {Array<{ relPath: string, content: string }>} */
  const files = [];
  for (const entry of entries) {
    const fullPath = join(dir, entry.name);
    if (entry.isDirectory()) {
      files.push(...(await readDirectoryFiles(fullPath, baseDir)));
    } else {
      files.push({
        relPath: relative(baseDir, fullPath).replace(/\\/g, '/'),
        content: await readFile(fullPath, 'utf8'),
      });
    }
  }
  return files;
}

/**
 * 递归复制静态资源目录至构建输出目录，并拒绝覆盖任何已存在的编译产物文件。
 * @param {string} publicDir
 * @param {string} distDir
 * @param {string} rootDir
 * @returns {Promise<string[]>}
 */
export async function copyPublicWithoutOverwrite(publicDir, distDir, rootDir = process.cwd()) {
  if (!existsSync(publicDir)) return [];
  /** @type {string[]} */
  const conflicts = [];

  /** @param {string} currentDir */
  async function walk(currentDir) {
    const entries = await readdir(currentDir, { withFileTypes: true });
    for (const entry of entries) {
      const srcPath = join(currentDir, entry.name);
      const relFromPublic = relative(publicDir, srcPath);
      const destPath = join(distDir, relFromPublic);
      if (entry.isDirectory()) {
        await walk(srcPath);
        continue;
      }
      if (existsSync(destPath)) {
        conflicts.push(
          `${relative(rootDir, srcPath).replace(/\\/g, '/')} conflicts with compiled output ${relative(rootDir, destPath).replace(/\\/g, '/')}`
        );
        continue;
      }
      await mkdir(dirname(destPath), { recursive: true });
      await copyFile(srcPath, destPath);
    }
  }

  await walk(publicDir);
  return conflicts;
}

/**
 * @param {string} source
 * @param {string} output
 * @param {string} dist
 */
function browserImports(source, output, dist) {
  return source.replaceAll(/from (['"])@auriga\/(client|ui)\1/g, (_match, _quote, name) => {
    const module = join(dist, name === 'ui' ? 'client/ui' : 'client', 'index.js');
    const path = relative(dirname(output), module).replaceAll('\\', '/');
    return "from '" + (path.startsWith('../') ? path : './' + path) + "'";
  });
}

export async function buildFrontends() {
  const rootDir = process.cwd();
  const rootPkg = JSON.parse(await readFile(join(rootDir, 'package.json'), 'utf8'));
  const workspaceDirs = await discoverWorkspaceDirs(
    rootDir,
    Array.isArray(rootPkg.workspaces) ? rootPkg.workspaces : []
  );

  // 每次构建先彻底清空所有输出目录，避免残留已删除的静态资源
  runStep(process.execPath, [tscBin, '--build', '--clean', 'tsconfig.json'], 'clean TS build');
  for (const wsDir of workspaceDirs) {
    await rm(resolve(rootDir, wsDir, 'dist'), { recursive: true, force: true });
  }
  runStep(process.execPath, [tscBin, '--build', 'tsconfig.json'], 'build TS workspaces');

  // 生成两份独立裁剪的前端产物：apps/web/dist（纯净 Web/PWA）与 apps/desktop/dist（无 PWA/SW）
  const webDist = resolve(rootDir, 'apps/web/dist');
  const desktopDist = resolve(rootDir, 'apps/desktop/dist');
  const icon = resolve(rootDir, 'packages/auriga-ui/brand/auriga-icon-obsidian.svg');
  for (const dist of [webDist, desktopDist]) {
    await mkdir(dist, { recursive: true });
    await copyFile(icon, join(dist, 'auriga.svg'), constants.COPYFILE_EXCL);
  }

  const client = resolve('packages/auriga-client/dist');
  const shared = resolve('packages/auriga-ui/assets');
  const shell = await readFile(join(shared, 'shell.html'), 'utf8');
  for (const dist of [webDist, desktopDist]) {
    for (const file of await readDirectoryFiles(dist)) {
      if (!file.relPath.endsWith('.js')) continue;
      const output = join(dist, file.relPath);
      await writeFile(output, browserImports(file.content, output, dist));
    }
    for (const { folder, target } of [
      { folder: client, target: 'client' },
      { folder: resolve('packages/auriga-ui/dist'), target: 'client/ui' },
    ]) {
      for (const file of await readDirectoryFiles(folder)) {
        if (!file.relPath.endsWith('.js')) continue;
        const output = join(dist, target, file.relPath);
        await mkdir(dirname(output), { recursive: true });
        await writeFile(output, browserImports(file.content, output, dist), { flag: 'wx' });
      }
    }
    for (const asset of ['pairing.css', 'sky.svg']) {
      await copyFile(join(shared, asset), join(dist, asset), constants.COPYFILE_EXCL);
    }
  }

  const conflicts = [
    ...(await copyPublicWithoutOverwrite(resolve(rootDir, 'apps/web/public'), webDist, rootDir)),
    ...(await copyPublicWithoutOverwrite(
      resolve(rootDir, 'apps/desktop/public'),
      desktopDist,
      rootDir
    )),
  ];
  if (conflicts.length > 0) {
    console.error('build failed: static assets overwrite compiled output:\n' + conflicts.join('\n'));
    process.exit(1);
  }

  // 双端 HTML 入口文件必检（均为存在的普通文件）
  for (const entryRel of ['apps/web/dist/index.html', 'apps/desktop/dist/index.html']) {
    const entryAbs = resolve(rootDir, entryRel);
    if (!existsSync(entryAbs) || !statSync(entryAbs).isFile()) {
      console.error(`build failed: missing required HTML entrypoint ${entryRel}`);
      process.exit(1);
    }
    const page = await readFile(entryAbs, 'utf8');
    if (!page.includes('<!--auriga-->')) throw new Error(`Cannot mount shell in ${entryRel}`);
    await writeFile(entryAbs, page.replace('<!--auriga-->', () => shell));
  }

  // Web 产物边界与 SW 字节一致 + 运行时多监听器放行自检
  const sourceSwBytes = await readFile(resolve(rootDir, 'apps/web/public/sw.js'));
  const distSwPath = resolve(webDist, 'sw.js');
  if (!existsSync(distSwPath) || !existsSync(resolve(webDist, 'manifest.webmanifest'))) {
    console.error('apps/web/dist missing PWA assets (sw.js / manifest.webmanifest)');
    process.exit(1);
  }
  const distSwBytes = await readFile(distSwPath);
  if (!sourceSwBytes.equals(distSwBytes)) {
    console.error('apps/web/dist/sw.js differs from tested apps/web/public/sw.js');
    process.exit(1);
  }
  const swViolations = validateServiceWorkerBehavior(
    distSwBytes.toString('utf8'),
    'apps/web/dist/sw.js'
  );
  if (swViolations.length > 0) {
    console.error(swViolations.join('\n'));
    process.exit(1);
  }

  const webDistFiles = await readDirectoryFiles(webDist, rootDir);
  /** @type {Array<{ relPath: string, content: string }>} */
  const distScripts = [];
  for (const file of webDistFiles) {
    if (/\.(?:html|htm)$/i.test(file.relPath)) {
      const inlineScripts = extractInlineScriptsFromHtml(file.relPath, file.content);
      for (const inline of inlineScripts) {
        distScripts.push(inline);
        if (TAURI_FORBIDDEN_PATTERN.test(stripJsComments(inline.content))) {
          console.error(`${inline.relPath} leaked Tauri references`);
          process.exit(1);
        }
      }
      continue;
    }
    if (!/\.(?:js|mjs|cjs)$/i.test(file.relPath)) continue;
    distScripts.push(file);
    if (TAURI_FORBIDDEN_PATTERN.test(stripJsComments(file.content))) {
      console.error(`${file.relPath} leaked Tauri references`);
      process.exit(1);
    }
  }

  // Desktop 产物边界自检（结合 JSON 内容与 HTML 引用拦截任意换名 PWA 清单及 SW）
  const desktopDistFiles = await readDirectoryFiles(desktopDist, rootDir);
  for (const file of desktopDistFiles) {
    if (/\.(?:js|mjs|cjs)$/i.test(file.relPath)) {
      distScripts.push(file);
    } else if (/\.(?:html|htm)$/i.test(file.relPath)) {
      distScripts.push(...extractInlineScriptsFromHtml(file.relPath, file.content));
    }
  }
  const desktopViolations = validateDesktopNoPwa(desktopDistFiles);
  if (desktopViolations.length > 0) {
    console.error(desktopViolations.join('\n'));
    process.exit(1);
  }

  // 校验随双端发布的全部静态/入口脚本均无未受控 navigator.locks 调用
  const wrappers = ['apps/web', 'apps/desktop'].map((app) => app + '/dist/client/auth/refresh-lock.js');
  for (const wrapper of wrappers) {
    const builtWrapper = await readFile(wrapper);
    if (!builtWrapper.equals(await readFile(join(client, 'auth/refresh-lock.js')))) {
      throw new Error(`${wrapper} must match the compiled SDK wrapper`);
    }
  }
  const distLockViolations = validateNoRawNavigatorLocks(distScripts, wrappers);
  if (distLockViolations.length > 0) {
    console.error(distLockViolations.join('\n'));
    process.exit(1);
  }

  return { webDist, desktopDist };
}

if (process.argv[1] && resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  const { webDist, desktopDist } = await buildFrontends();
  runStep('cargo', ['build', '--locked', '--workspace'], 'build Rust workspace');
  runStep(
    'cargo',
    ['run', '--locked', '--quiet', '--bin', 'auriga-node', '--', '--health-check', '--no-web'],
    'smoke check auriga-node'
  );
  runStep(
    'cargo',
    ['run', '--locked', '--quiet', '--bin', 'auriga-desktop', '--', '--version'],
    'smoke check auriga-desktop'
  );

  console.log(`build completed: ${webDist}, ${desktopDist}, and Rust workspace binaries (--locked)`);
}
