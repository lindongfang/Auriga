# IVS-009。单独对已有、已完全关闭的合成根复启。使用受测版的选项和普通生产保护。
function Measure-ExistingRoot([string]$Version) {
  $bin=Join-Path $dir "bin/$Version"
  $hostImage=Join-Path $bin 'auri.exe'
  $desktop=Join-Path $bin 'auri-desktop.exe'
  $script:step="restart-$Version"
  Assert-Artifact ($Version+'Desktop') $desktop
  Assert-Artifact ($Version+'Node') $hostImage
  $ready=@()
  $total=@()
  foreach ($i in 1..5) {
    Assert-AurigaTestOffline $data
    if (@(Get-TestDaemon).Count) { throw 'unexpected live owner' }
    $info=New-ProcessSpec $desktop ($cliArgs+'--smoke-exit-after-ready')
    $watch=[Diagnostics.Stopwatch]::StartNew()
    $window=[Diagnostics.Process]::Start($info)
    $authority=$null
    try {
      $discard=$window.StandardError.BaseStream.CopyToAsync([IO.Stream]::Null)
      $output=$window.StandardOutput.ReadToEndAsync()
      if (!$window.WaitForExit(45000)) { throw 'smoke timeout' }
      $watch.Stop()
      if ($window.ExitCode -or !$output.Wait(3000) -or !$discard.Wait(3000)) { throw 'smoke failed' }
      $start=@($output.Result.Split([char]10) | Where-Object { $_ -match '^\{.*"firstReadyMs"' })
      if ($start.Count -ne 1) { throw 'missing timing' }
      $row=$start[0]|ConvertFrom-Json -AsHashtable
      $pidRows=@(Get-TestDaemon)
      if ($pidRows.Count -ne 1 -or $pidRows[0].ParentProcessId -ne $window.Id) { throw 'unexpected owner' }
      $authority=Get-Process -Id $pidRows[0].ProcessId
      $null=$authority.Handle
      Assert-AurigaTestChild $authority $hostImage $authority.StartTime.ToFileTimeUtc()
      if ($authority.StartTime -lt $window.StartTime -or [AurigaChecks.TestEndpoint]::Peer($data) -ne $authority.Id -or
          !(Test-AurigaDataLock (Join-Path $data 'host.lock'))) { throw 'owner not verified' }
      $attach=$row.attachHandshakeMs
      $first=$row.firstReadyMs
      $ms=[Math]::Round($watch.Elapsed.TotalMilliseconds,2)
      if ($null -eq $attach -or $null -eq $first -or $attach -lt 0 -or $attach -gt $first -or $first -gt $ms+1) {
        throw 'invalid timing'
      }
      $ready+=$first
      $total+=$ms
      Write-Host "TRACE existing=$Version round=$i window=$($window.Id) owner=$($authority.Id) created=$($authority.StartTime.ToFileTimeUtc()) attach=$attach ready=$first total=$ms"
    } finally {
      try {
        if (!$window.HasExited) { Stop-AurigaTestChild $window $desktop $window.StartTime.ToFileTimeUtc() }
        if (!$authority) {
          $rows=@(Get-TestDaemon)
          if ($rows.Count -eq 1 -and $rows[0].ParentProcessId -eq $window.Id) { $authority=Get-Process -Id $rows[0].ProcessId }
        }
        if ($authority -and !$authority.HasExited) {
          Assert-AurigaTestChild $authority $hostImage $authority.StartTime.ToFileTimeUtc()
          if ([AurigaChecks.TestEndpoint]::Peer($data) -ne $authority.Id) { throw 'unexpected shutdown target' }
          Invoke-FixtureProcess $hostImage (@('stop')+$cliArgs)
          if (!$authority.WaitForExit(15000)) { throw 'shutdown timeout' }
        }
        Assert-AurigaTestOffline $data
      } finally {
        if ($authority) { $authority.Dispose() }
        $window.Dispose()
      }
    }
  }
  $medianReady=($ready|Sort-Object)[2]
  $medianTotal=($total|Sort-Object)[2]
  Write-Host "TRACE existing=$Version medianReady=$medianReady medianTotal=$medianTotal"
}
