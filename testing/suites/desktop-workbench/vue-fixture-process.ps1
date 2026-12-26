function New-ProcessSpec([string]$File,[string[]]$Arguments) {
  $spec=[Diagnostics.ProcessStartInfo]::new($File)
  $spec.UseShellExecute=$false
  $spec.WorkingDirectory=$dir
  $spec.CreateNoWindow=$true
  $spec.WindowStyle='Hidden'
  $spec.RedirectStandardOutput=$true
  $spec.RedirectStandardError=$true
  $spec.Environment.Clear()
  foreach ($item in $childEnv.GetEnumerator()) { $spec.Environment[$item.Key]=$item.Value }
  foreach ($arg in $Arguments) { $spec.ArgumentList.Add($arg) }
  return $spec
}

function Invoke-FixtureProcess([string]$File,[string[]]$Arguments,[switch]$Capture,[int]$Timeout=45) {
  $spec=New-ProcessSpec $File $Arguments
  # 隐藏的 pwsh 可能按本地代码页解码。受控命令和状态工具的输出为 UTF-8。
  if ($Capture) { $spec.StandardOutputEncoding=[Text.UTF8Encoding]::new($false,$true) }
  $process=[Diagnostics.Process]::Start($spec)
  try {
    $discard=$process.StandardError.BaseStream.CopyToAsync([IO.Stream]::Null)
    $output=if ($Capture) { $process.StandardOutput.ReadToEndAsync() }
            else { $process.StandardOutput.BaseStream.CopyToAsync([IO.Stream]::Null) }
    if (!$process.WaitForExit(1000*$Timeout)) {
      $process.Kill()
      $null=$process.WaitForExit(5000)
      throw 'child timed out'
    }
    if (!$output.Wait(3000) -or !$discard.Wait(3000)) { throw 'child streams failed' }
    if ($process.ExitCode) {
      if ($Capture -and $output.Result -match '"position":"(vue-(?:interaction|upgrade|compose|maintenance|compact|files|latency|concurrent|acp|config|empty|shared|receipts|external)-state\.mjs:\d+:\d+)"') {
        Write-Host "TRACE assertion=$($Matches[1])"
      }
      if ($Mode -eq 'Config' -and $Capture -and
          $output.Result -match '"requestIds":(\[\[(?:[0-9,]|null){0,512}\],\[(?:[0-9,]|null){0,512}\]\])') {
        Write-Host "TRACE requestIds=$($Matches[1])"
      }
      if ($Mode -eq 'Acp' -and $Capture -and
          $output.Result -match '"acpCounts":(\[[0-9]{1,9}(?:,[0-9]{1,9}){0,19}\])') {
        Write-Host "TRACE acpCounts=$($Matches[1])"
      }
      throw 'child failed'
    }
    if ($Capture) { return $output.Result.TrimEnd() }
  } finally { $process.Dispose() }
}
