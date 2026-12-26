$ErrorActionPreference = 'Stop'
if (!$IsWindows -or $MyInvocation.InvocationName -eq '.') { throw '请在 Windows 上使用 pwsh -File 独立运行' }
Set-Location (Join-Path $PSScriptRoot '../../..')

# 只对本次测试工作进程的 WebKit 网页子进程采样。进程改变时不可拼接两段趋势。
$webId = $null
$count = 0
npm --prefix clients run bench:soak | ForEach-Object {
    $line = $_
    if ($line -like '{"browserName":"webkit","workerPid":*') {
        $sample = ConvertFrom-Json -InputObject $line
        $pages = @(Get-Process -Name WebKitWebProcess -ErrorAction SilentlyContinue | Where-Object {
            $_.Parent.ProcessName -eq 'Playwright' -and $_.Parent.Parent.Id -eq $sample.workerPid
        })
        if ($pages.Count -ne 1) { throw '无法唯一识别本次 WebKit 网页进程' }
        $web = $pages[0]
        if ($null -ne $webId -and $webId -ne $web.Id) { throw 'WebKit 网页进程发生切换' }
        $webId = $web.Id
        $sample | Add-Member -NotePropertyName privateKiB -NotePropertyValue ([math]::Round($web.PrivateMemorySize64 / 1KB))
        $line = ConvertTo-Json -InputObject $sample -Compress
        $count++
    }
    Write-Output $line
}
if ($LASTEXITCODE -ne 0) { throw '长时间回收测试失败' }
if ($count -ne 31) { throw 'WebKit 采样不完整' }
