import { existsSync } from 'node:fs';
import { readdir, readFile } from 'node:fs/promises';
import { spawnSync } from 'node:child_process';
import { extname, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import ts from 'typescript';

const roots = ['packages', 'apps', 'scripts', 'test', 'crates/plugins/auriga-plugin-pi/host'];
const ignoredDirs = new Set(['node_modules', 'dist', 'target', '.git']);
const jsExtensions = new Set(['.js', '.mjs', '.cjs', '.jsx']);
const tsExtensions = new Set(['.ts', '.tsx', '.mts', '.cts']);
const forbiddenEscapeMarkers = ['@ts' + '-ignore', '@ts' + '-nocheck', 'eslint' + '-disable'];

/**
 * 递归收集 JS/TS 源码文件。
 * @param {string} directory
 * @returns {Promise<string[]>}
 */
async function collectFiles(directory) {
  if (!existsSync(directory)) return [];
  const entries = await readdir(directory, { withFileTypes: true });
  /** @type {string[]} */
  const files = [];
  for (const entry of entries) {
    if (ignoredDirs.has(entry.name)) continue;
    const fullPath = join(directory, entry.name);
    if (entry.isDirectory()) {
      files.push(...(await collectFiles(fullPath)));
    } else {
      const ext = extname(entry.name).toLowerCase();
      if (jsExtensions.has(ext) || tsExtensions.has(ext)) {
        files.push(fullPath);
      }
    }
  }
  return files;
}

/**
 * 使用 TypeScript 编译器公开 API 校验 `.jsx`（及 `.tsx`）文件的语法诊断，
 * 避免 `.jsx` 因绕过 `node --check` 与 `tsconfig` 而放行语法错误（F9 修复）。
 * @param {string} filePath
 * @param {string} source
 * @returns {string[]}
 */
export function checkJsxSyntax(filePath, source) {
  const result = ts.transpileModule(source, {
    fileName: filePath,
    reportDiagnostics: true,
    compilerOptions: {
      allowJs: true,
      jsx: ts.JsxEmit.Preserve,
      target: ts.ScriptTarget.ESNext,
      module: ts.ModuleKind.ESNext,
    },
  });
  /** @type {string[]} */
  const errors = [];
  for (const diag of result.diagnostics ?? []) {
    if (diag.category !== ts.DiagnosticCategory.Error) continue;
    const msg = ts.flattenDiagnosticMessageText(diag.messageText, '\n');
    const posInfo =
      diag.file && typeof diag.start === 'number'
        ? diag.file.getLineAndCharacterOfPosition(diag.start)
        : null;
    const loc = posInfo ? `:${posInfo.line + 1}:${posInfo.character + 1}` : '';
    errors.push(`${filePath}${loc}: TS${diag.code} ${msg}`);
  }
  return errors;
}

const isMain = process.argv[1] && resolve(process.argv[1]) === fileURLToPath(import.meta.url);
if (isMain) {
  const files = (await Promise.all(roots.map(collectFiles))).flat().sort();
  /** @type {string[]} */
  const failures = [];

  for (const file of files) {
    const ext = extname(file).toLowerCase();
    const source = await readFile(file, 'utf8');

    if (ext === '.js' || ext === '.mjs' || ext === '.cjs') {
      const syntaxCheck = spawnSync(process.execPath, ['--check', file], { encoding: 'utf8' });
      if (syntaxCheck.status !== 0) {
        failures.push(`${file}\n${syntaxCheck.stderr.trim()}`);
      }
    } else if (ext === '.jsx') {
      failures.push(...checkJsxSyntax(file, source));
    }

    if (/\beval\s*\(/.test(source)) failures.push(`${file}: eval is not allowed`);
    if (/\bnew\s+Function\s*\(/.test(source)) {
      failures.push(`${file}: dynamic Function is not allowed`);
    }
    for (const marker of forbiddenEscapeMarkers) {
      if (source.includes(marker)) {
        failures.push(`${file}: forbidden lint/type bypass marker "${marker}"`);
      }
    }
  }

  const clippy = spawnSync(
    'cargo',
    ['clippy', '--locked', '--workspace', '--all-targets', '--', '-D', 'warnings'],
    { encoding: 'utf8' }
  );
  if (clippy.status !== 0) {
    const details = [clippy.stdout, clippy.stderr].filter(Boolean).join('\n').trim();
    failures.push(`cargo clippy failed:\n${details}`);
  }

  if (failures.length > 0) {
    console.error(failures.join('\n'));
    process.exitCode = 1;
  } else {
    console.log(
      `lint passed for ${files.length} JS/TS files + cargo clippy (--locked --all-targets)`
    );
  }
}
