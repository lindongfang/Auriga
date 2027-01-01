import { existsSync } from 'node:fs';
import { readdir, readFile } from 'node:fs/promises';
import { spawnSync } from 'node:child_process';
import { basename, join, relative, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

/**
 * 依据根 `package.json` 的 `workspaces` 模式动态发现磁盘上全部真实 workspace 目录。
 * @param {string} rootDir
 * @param {string[]} workspacePatterns
 * @returns {Promise<string[]>}
 */
export async function discoverWorkspaceDirs(rootDir, workspacePatterns) {
  /** @type {Set<string>} */
  const dirs = new Set();
  for (const rawPattern of workspacePatterns) {
    const pattern = rawPattern.replace(/\\/g, '/').replace(/\/+$/, '');
    if (pattern.endsWith('/*')) {
      const parentRel = pattern.slice(0, -2);
      const parentAbs = join(rootDir, parentRel);
      if (!existsSync(parentAbs)) continue;
      const entries = await readdir(parentAbs, { withFileTypes: true });
      for (const entry of entries) {
        if (!entry.isDirectory()) continue;
        const candidateRel = `${parentRel}/${entry.name}`;
        if (existsSync(join(rootDir, candidateRel, 'package.json'))) {
          dirs.add(candidateRel);
        }
      }
    } else if (existsSync(join(rootDir, pattern, 'package.json'))) {
      dirs.add(pattern);
    }
  }
  return [...dirs].sort();
}

/**
 * 共享的 TypeScript Project References 覆盖检查：
 * 将每条 `references[].path` 解析为实际 `tsconfig.json` 路径（兼容 `./apps/web` 与 `./apps/web/tsconfig.json`），
 * 返回遗漏引用的 workspace 错误列表。
 * @param {string} rootDir
 * @param {string[]} workspaceDirs
 * @param {{ references?: Array<{ path: string }> }} rootTsconfig
 * @param {(absPath: string) => boolean} [hasFile]
 * @returns {string[]}
 */
export function findMissingWorkspaceTsconfigReferences(
  rootDir,
  workspaceDirs,
  rootTsconfig,
  hasFile = existsSync
) {
  /** @type {Set<string>} */
  const referencedConfigs = new Set();
  for (const ref of rootTsconfig.references ?? []) {
    if (!ref?.path) continue;
    const absTarget = resolve(rootDir, ref.path);
    const absConfig = absTarget.toLowerCase().endsWith('.json')
      ? absTarget
      : join(absTarget, 'tsconfig.json');
    referencedConfigs.add(relative(rootDir, absConfig).replace(/\\/g, '/').toLowerCase());
  }

  /** @type {string[]} */
  const missing = [];
  for (const wsDir of workspaceDirs) {
    const normalizedDir = wsDir.replace(/\\/g, '/').replace(/\/+$/, '');
    const wsConfigAbs = resolve(rootDir, normalizedDir, 'tsconfig.json');
    if (!hasFile(wsConfigAbs)) continue;
    const expectedKey = `${normalizedDir}/tsconfig.json`.toLowerCase();
    if (!referencedConfigs.has(expectedKey)) {
      missing.push(
        `${normalizedDir}: workspace has tsconfig.json but is missing from root tsconfig.json references`
      );
    }
  }
  return missing;
}

/**
 * 校验单个 package.json 与 lockfile 对应条目中的名称、版本和依赖声明一致，且不含未固定外部源。
 * 兼容 npm lockfile v3 对与目录同名的非作用域 workspace 省略 `name` 的规则，同时校验其 workspace link 指向正确目录。
 * @param {string} label
 * @param {Record<string, any>} manifest
 * @param {Record<string, any> | undefined} lockEntry
 * @param {Record<string, any> | undefined} [allLockPackages]
 * @returns {string[]}
 */
export function validatePackageLockEntry(label, manifest, lockEntry, allLockPackages) {
  /** @type {string[]} */
  const errors = [];
  if (!lockEntry) {
    errors.push(`${label}: missing entry in package-lock.json`);
    return errors;
  }

  const normalizedLabel = label.replace(/\\/g, '/');
  let nameValid = lockEntry.name === manifest.name;
  if (!nameValid && lockEntry.name === undefined && normalizedLabel !== 'root') {
    const isUnscopedDirMatch =
      typeof manifest.name === 'string' &&
      !manifest.name.startsWith('@') &&
      basename(normalizedLabel) === manifest.name;
    const linkEntry = allLockPackages?.[`node_modules/${manifest.name}`];
    const resolvedLink =
      typeof linkEntry?.resolved === 'string'
        ? linkEntry.resolved.replace(/\\/g, '/').replace(/\/+$/, '')
        : null;
    if (isUnscopedDirMatch && linkEntry?.link === true && resolvedLink === normalizedLabel) {
      nameValid = true;
    }
  }

  if (!nameValid || lockEntry.version !== manifest.version) {
    errors.push(
      `${label}: name/version differs between package.json (${manifest.name}@${manifest.version}) and package-lock.json (${lockEntry.name}@${lockEntry.version})`
    );
  }

  for (const field of [
    'dependencies',
    'devDependencies',
    'optionalDependencies',
    'peerDependencies',
  ]) {
    const expected = manifest[field] ?? {};
    const actual = lockEntry[field] ?? {};
    if (JSON.stringify(expected) !== JSON.stringify(actual)) {
      errors.push(`${label}: ${field} differs between package.json and package-lock.json`);
    }
    for (const name of Object.keys(expected)) {
      const spec = expected[name];
      if (/^(git|git\+|https?:|file:)/.test(spec)) {
        errors.push(`${label}: ${field}.${name} uses an unfixed external source`);
      }
    }
  }
  const expectedPeerMeta = manifest.peerDependenciesMeta ?? {};
  const actualPeerMeta = lockEntry.peerDependenciesMeta ?? {};
  if (JSON.stringify(expectedPeerMeta) !== JSON.stringify(actualPeerMeta)) {
    errors.push(`${label}: peerDependenciesMeta differs between package.json and package-lock.json`);
  }
  return errors;
}

/**
 * 校验根包及全部 npm workspaces 与 package-lock.json（v3）同步。
 * @param {Record<string, any>} rootPkg
 * @param {Record<string, any>} lockData
 * @param {Array<{ dir: string, manifest: Record<string, any> }>} workspaces
 * @returns {string[]}
 */
export function validateNpmWorkspaceLock(rootPkg, lockData, workspaces) {
  /** @type {string[]} */
  const errors = [];
  if ((lockData.lockfileVersion ?? 0) < 3) {
    errors.push('package-lock.json must use lockfileVersion 3 or newer');
  }
  const allPackages = lockData.packages;
  errors.push(...validatePackageLockEntry('root', rootPkg, allPackages?.[''], allPackages));
  for (const ws of workspaces) {
    errors.push(...validatePackageLockEntry(ws.dir, ws.manifest, allPackages?.[ws.dir], allPackages));
  }
  return errors;
}

const isMain = process.argv[1] && resolve(process.argv[1]) === fileURLToPath(import.meta.url);
if (isMain) {
  const rootDir = process.cwd();
  const packagePath = join(rootDir, 'package.json');
  const lockPath = join(rootDir, 'package-lock.json');
  const cargoLockPath = join(rootDir, 'Cargo.lock');

  const pkg = JSON.parse(await readFile(packagePath, 'utf8'));
  const lockExists = existsSync(lockPath);
  const lock = lockExists ? JSON.parse(await readFile(lockPath, 'utf8')) : {};
  /** @type {string[]} */
  const errors = [];

  if (!lockExists) {
    errors.push('package-lock.json is missing');
  }

  const workspacePatterns = Array.isArray(pkg.workspaces) ? pkg.workspaces : [];
  const workspaceDirs = await discoverWorkspaceDirs(rootDir, workspacePatterns);
  if (workspaceDirs.length === 0) {
    errors.push('no npm workspaces discovered from package.json');
  }

  /** @type {Array<{ dir: string, manifest: Record<string, any> }>} */
  const loadedWorkspaces = [];
  for (const wsDir of workspaceDirs) {
    const wsManifestPath = join(rootDir, wsDir, 'package.json');
    loadedWorkspaces.push({
      dir: wsDir,
      manifest: JSON.parse(await readFile(wsManifestPath, 'utf8')),
    });
  }

  if (lockExists) {
    errors.push(...validateNpmWorkspaceLock(pkg, lock, loadedWorkspaces));
  }

  // 校验 Cargo.lock 完整依赖图（不加 --no-deps，且 --locked 禁止改写锁文件）
  if (!existsSync(cargoLockPath)) {
    errors.push('Cargo.lock is missing');
  } else {
    const cargoMeta = spawnSync(
      'cargo',
      ['metadata', '--locked', '--format-version', '1'],
      { encoding: 'utf8', maxBuffer: 64 * 1024 * 1024 }
    );
    if (cargoMeta.status !== 0) {
      errors.push(`cargo metadata --locked failed:\n${cargoMeta.stderr.trim()}`);
    }
  }

  const rustc = spawnSync('rustc', ['--version'], { encoding: 'utf8' });
  if (rustc.status !== 0) {
    errors.push('rustc is not available in PATH');
  } else {
    const match = /rustc\s+(\d+)\.(\d+)\.(\d+)/.exec(rustc.stdout);
    if (!match) {
      errors.push(`unable to parse rustc version: ${rustc.stdout.trim()}`);
    } else {
      const major = Number(match[1]);
      const minor = Number(match[2]);
      if (major < 1 || (major === 1 && minor < 101)) {
        errors.push(`rustc ${match[1]}.${match[2]}.${match[3]} is below required 1.101.0`);
      }
    }
  }

  if (errors.length > 0) {
    console.error(errors.join('\n'));
    process.exitCode = 1;
  } else {
    console.log(
      `dependency and lockfile check passed (${workspaceDirs.length} npm workspaces + Cargo.lock --locked + ${rustc.stdout.trim()})`
    );
  }
}
