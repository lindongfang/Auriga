$ErrorActionPreference = 'Stop'
Push-Location (Join-Path $PSScriptRoot '../../..')
try {
    git diff --quiet 1e0e13e7 -- app clients/web package.json package-lock.json
    if ($LASTEXITCODE) { throw '产品文件与变更基线不一致' }
    $discovery = 'testing/probes/pi-harness/discovery'
    $manifest = 'testing/probes/pi-harness/acceptance/Cargo.toml'
    cargo fmt --manifest-path $manifest --all --check
    if ($LASTEXITCODE) { throw '验收包格式检查失败' }
    cargo clippy --manifest-path $manifest --target-dir app/target --all-targets --locked -- -D warnings
    if ($LASTEXITCODE) { throw '验收包 Clippy 检查失败' }
    cargo build --locked --manifest-path $manifest --bin pi-owned-probe --target-dir app/target
    if ($LASTEXITCODE) { throw '监督工具构建失败' }
    node --test "$discovery/startup.test.mjs"
    if ($LASTEXITCODE) { throw '状态或进程监督回归失败' }
    $lock = Get-Content "$discovery/package-lock.json" -Raw | ConvertFrom-Json -AsHashtable
    if ($lock.packages.Keys -match '(^|/)(pi|@earendil-works/pi-coding-agent)$') {
        throw '发现探针的锁文件包含 Pi 本体'
    }
    npm --prefix $discovery audit --audit-level=high
    if ($LASTEXITCODE) { throw '适配器依赖审计失败' }
    cargo test --locked --manifest-path $manifest --target-dir app/target --test controlled -- --nocapture
    if ($LASTEXITCODE) { throw '受控 ACP 或 Windows Job 验证失败' }
    cargo test --manifest-path app/Cargo.toml --locked --lib node_configuration_profile
    if ($LASTEXITCODE) { throw '配置解析测试失败' }
    cargo test --manifest-path app/Cargo.toml --locked --features acp-runtime-acceptance-fixtures --test acp_runtime_capabilities_config_wire --test acp_tool_projection_acceptance --test acp_runtime_ownership_io
    if ($LASTEXITCODE) { throw '协议或投影测试失败' }
    $originalPath = $env:PATH
    try {
        if ($env:NoDefaultCurrentDirectoryInExePath) { $env:PATH += ';.' }
        cargo test --manifest-path app/Cargo.toml --locked --test platform_owner -- --test-threads=4
        if ($LASTEXITCODE) { throw 'Windows 进程所有权测试失败' }
    } finally { $env:PATH = $originalPath }
    npm --prefix clients/web run test -- tests/catalog-workspace.test.ts
    if ($LASTEXITCODE) { throw 'Web 配置测试失败' }
    node clients/web/node_modules/vitest/vitest.mjs run --globals --root testing/probes/pi-harness profile-form.test.ts
    if ($LASTEXITCODE) { throw 'Pi 表单 wire 验证失败' }
    $node = (Get-Command node.exe).Source
    try {
        $env:PATH = Join-Path $env:SystemRoot System32
        $missing = & $node testing/probes/pi-harness/discovery/startup.mjs | ConvertFrom-Json
        if ($LASTEXITCODE -or $missing.status -ne 'not-run' -or $missing.missing -ne 'pi.cmd') {
            throw '缺失 Pi 前置条件未正确记录'
        }
    } finally { $env:PATH = $originalPath }
    $tempBase = (New-Item -Force -ItemType Directory '.tmp').FullName
    $empty = (New-Item -ItemType Directory (Join-Path $tempBase ("pi-missing-adapter-" + [guid]::NewGuid()))).FullName
    try {
        Set-Content -LiteralPath "$empty/pi.cmd" -Value '@exit /b 83' -Encoding ascii
        $env:PATH = "$empty;$originalPath"
        Copy-Item -LiteralPath "$discovery/startup.mjs","$discovery/handshake.mjs" -Destination $empty
        $missing = & $node "$empty/startup.mjs" | ConvertFrom-Json
        if ($LASTEXITCODE -or $missing.status -ne 'not-run' -or $missing.missing -ne 'pi-acp') {
            throw '缺失适配器前置条件未正确记录'
        }
    } finally {
        $env:PATH = $originalPath
        if ([IO.Path]::GetDirectoryName($empty) -ne $tempBase) { throw '临时目录越界' }
        Remove-Item -LiteralPath $empty -Recurse -Force
    }
} finally {
    Pop-Location
}
