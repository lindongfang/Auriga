param([string]$EvidenceDir = 'testing/runs/integrate-pi-harness/coder')
$ErrorActionPreference = 'Stop'
Push-Location (Join-Path $PSScriptRoot '../../../..')
try {
    $evidence = (New-Item -Force -ItemType Directory $EvidenceDir).FullName
    cargo build --locked --manifest-path "$PSScriptRoot/Cargo.toml" --target-dir app/target
    if ($LASTEXITCODE) { throw '无法构建验收工具' }
    node testing/probes/pi-harness/discovery/startup.mjs --owned --browser --controlled --live | Tee-Object "$evidence/discovery-and-web.jsonl"
    if ($LASTEXITCODE) { throw '真实 Pi 验收失败' }
    cargo test --locked --manifest-path "$PSScriptRoot/Cargo.toml" --target-dir app/target --test controlled -- --nocapture
    if ($LASTEXITCODE) { throw '受控协议或进程验收失败' }
    cargo build --manifest-path app/Cargo.toml --locked --features native-dispatch-dev-fixtures --bin native_dispatch_dev_child --bin session_capacity_acceptance_peer
    if ($LASTEXITCODE) { throw '无法构建受控 WSS 对端' }
    $oldPeer = $env:SESSION_CAPACITY_ACCEPTANCE_PEER
    $oldSource = $env:SOURCE_SESSION_CHILD
    try {
        $env:SESSION_CAPACITY_ACCEPTANCE_PEER = (Resolve-Path app/target/debug/session_capacity_acceptance_peer.exe).Path
        $env:SOURCE_SESSION_CHILD = (Resolve-Path app/target/debug/native_dispatch_dev_child.exe).Path
        cargo test --manifest-path app/Cargo.toml --locked --features native-dispatch-dev-fixtures --lib sct_red_check_approval_uncontrolled_and_cross_epoch_two_step_rejected
        if ($LASTEXITCODE) { throw '失效审批注册未获验证' }
    } finally {
        $env:SESSION_CAPACITY_ACCEPTANCE_PEER = $oldPeer
        $env:SOURCE_SESSION_CHILD = $oldSource
    }
} finally {
    Pop-Location
}
