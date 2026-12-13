# 从当前提交导出最小 Vue 源码树，验证清退可行性，不改变工作区生产入口。
param([switch]$NativeRelease)
$ErrorActionPreference='Stop'
Set-Location (Join-Path $PSScriptRoot '../../..')
$revision=git rev-parse HEAD
if ($LASTEXITCODE) { throw '无法读取当前提交' }
Write-Output "Testing $revision"
$work=(New-Item -Type Directory -Path "testing/runs/vue-only-$(New-Guid)").FullName
Write-Output $work
git archive --format=tar -o "$work/input.tar" $revision -- assets/brand `
  clients/vitest.config.ts 'clients/tests/unit/vue-*.test.ts' 'clients/tests/e2e/vue-*.spec.ts' 'clients/tests/support/*.ts' `
  ':(exclude)clients/tests/e2e/vue-preview.spec.ts' ':(exclude)clients/tests/e2e/vue-workbench.spec.ts' `
  ':(exclude)clients/tests/e2e/vue-component.spec.ts' `
  clients/packages/contract-client clients/package.json clients/package-lock.json clients/tsconfig.base.json `
  clients/apps/desktop-workbench/package.json clients/apps/desktop-workbench/code clients/apps/desktop-workbench/markdown clients/apps/desktop-workbench/vue `
  clients/apps/desktop-workbench/vite.candidate.config.ts clients/apps/desktop-workbench/candidate/index.html clients/apps/desktop-workbench/tsconfig.vue.json ':(exclude)clients/apps/desktop-workbench/vue/dev'
if($LASTEXITCODE){throw 'export failed'}
tar -xf "$work/input.tar" -C $work
if($LASTEXITCODE){throw 'extract failed'}
Set-Location "$work/clients"
$a='apps/desktop-workbench'
$pkg=Get-Content package.json -Raw|ConvertFrom-Json -AsHashtable
$pkg.devDependencies.Remove('eslint-plugin-solid')
$pkg.devDependencies.Remove('vite-plugin-solid')
$pkg.scripts=@{build='tsc --build packages/contract-client && vue-tsc -p apps/desktop-workbench/tsconfig.vue.json && npm --workspace=@auriga/desktop-workbench run build'}
Set-Content package.json (ConvertTo-Json $pkg -Depth 12)
$p=Get-Content "$a/package.json" -Raw|ConvertFrom-Json -AsHashtable
$p.dependencies.Remove('solid-js')
$p.dependencies.Remove('@kobalte/core')
$p.scripts=@{build='vite build'}
Set-Content "$a/package.json" (ConvertTo-Json $p -Depth 12)
Set-Content "$a/index.html" ((Get-Content "$a/candidate/index.html" -Raw).Replace('../vue/main.ts','./vue/main.ts'))
Set-Content "$a/vite.config.ts" ((Get-Content "$a/vite.candidate.config.ts" -Raw).Replace('./candidate','./').Replace('dist/vue-candidate','dist/web'))
npm install --package-lock-only --offline --ignore-scripts --no-audit --no-fund
if($LASTEXITCODE){throw 'lock failed'}
npm ci --offline --no-audit --no-fund
if($LASTEXITCODE){throw 'install failed'}
npm run build
if($LASTEXITCODE){throw 'build failed'}
$legacy='solid-js|@kobalte|eslint-plugin-solid|vite-plugin-solid|mock-transport|__AURIGA_TEST|vue-preview'
if(Select-String -Path package-lock.json,"$a/dist/web/index.html","$a/dist/web/assets/*" -Pattern $legacy -Quiet){throw 'legacy marker found'}
if((Test-Path "$a/src") -or (Test-Path "$a/vue/dev")){throw 'unexpected source'}
npm ls --all --json > "$work/tree.json"
if($LASTEXITCODE -or (Select-String -Path "$work/tree.json" -Pattern $legacy -Quiet)){throw 'dependency failure'}
node node_modules/vitest/vitest.mjs run
if($LASTEXITCODE){throw 'isolated unit tests failed'}
@'
import { defineConfig } from "@playwright/test";
export default defineConfig({
  testDir: "./tests/e2e",
  fullyParallel: true, workers: 4, reporter: "list",
  use: { baseURL: "http://127.0.0.1:4175", trace: "off" },
  projects: [
    { name: "chromium", use: { browserName: "chromium" } },
    { name: "webkit", use: { browserName: "webkit" } },
  ],
  webServer: {
    command: "node ../../node_modules/vite/bin/vite.js preview --host 127.0.0.1 --port 4175 --strictPort",
    cwd: "./apps/desktop-workbench", url: "http://127.0.0.1:4175", reuseExistingServer: false,
  },
});
'@ | Set-Content playwright.config.ts
node node_modules/@playwright/test/cli.js test
if($LASTEXITCODE){throw 'isolated desktop tests failed'}
if ($NativeRelease) {
  Set-Location (Join-Path $PSScriptRoot '../../..')
  git archive --format=tar -o "$work/native.tar" $revision -- Cargo.toml Cargo.lock crates patches rust-toolchain.toml testing/suites/desktop-workbench/vue-startup.mjs
  if ($LASTEXITCODE) { throw 'native export failed' }
  tar -xf "$work/native.tar" -C $work
  if ($LASTEXITCODE) { throw 'native extraction failed' }
  node "$work/testing/suites/desktop-workbench/vue-startup.mjs" --vue-only --release
  if ($LASTEXITCODE) { throw 'standalone desktop startup failed' }
}
Write-Output 'PASS standalone'
