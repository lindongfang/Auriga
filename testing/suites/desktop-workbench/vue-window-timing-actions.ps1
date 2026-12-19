#Requires -Version 7.4
# 对照真实窗口的受控 ACP 实收。主动放行只能作用于当前专用替身的唯一请求。
function Get-VueSubmitted {
    foreach ($entry in (Read-AurigaDriverEvents $test.Run 'agy')) {
        if ($entry.event -ceq 'session/prompt') { $entry.native }
    }
}

function Get-VueReceipt([string]$Label,[string[]]$Before) {
    $script:stage = 'prompt-receipt'
    $records = @(Read-AurigaDriverEvents $test.Run 'agy')
    $all = @($records | Where-Object event -ceq 'session/prompt')
    $fresh = @($all | Where-Object { $_.native -cnotin $Before })
    if ($all.Count -ne $Before.Count+1 -or $fresh.Count -ne 1 -or
        @($all | Where-Object { !$_.noOverrides -or !$_.oneText }).Count) { throw 'Unexpected dispatch count or input' }
    $receipt = $fresh[0]
    $sessions = @($records | Where-Object { $_.event -ceq 'session/new' -and $_.native -ceq $receipt.native })
    if ($receipt.label -cne $Label -or !$receipt.native -or !$receipt.turn -or $sessions.Count -ne 1 -or
        !$sessions[0].noOverrides -or $sessions[0].cwd -cne 'workspace' -or $sessions[0].observedModel -cne 'npkg-default' -or
        $sessions[0].processId -ne $receipt.processId -or $sessions[0].createdTime -cne $receipt.createdTime) {
        throw 'Unexpected request or driver'
    }
    Confirm-AurigaDriverProcess $test.Run 'agy' $receipt
    Wait-VueReceipt $receipt 'delta' 'started'
    $receipt['expectedPrompts'] = $all.Count
    $receipt
}

function Wait-VueReceipt($Receipt,[string]$Event,[string]$Stage='') {
    $clock = [Diagnostics.Stopwatch]::StartNew()
    do {
        $matches = @(Read-AurigaDriverEvents $test.Run 'agy' | Where-Object {
            $_.event -ceq $Event -and $_.native -ceq $Receipt.native -and (!$Stage -or $_.stage -ceq $Stage)
        })
        if ($matches.Count -gt 1) { throw 'Duplicate driver event' }
        if ($matches.Count -eq 1) {
            $row = $matches[0]
            if ($row.processId -ne $Receipt.processId -or $row.createdTime -cne $Receipt.createdTime -or
                ($Event -in 'delta','terminal' -and ($row.turn -cne $Receipt.turn -or $row.label -cne $Receipt.label)) -or
                ($Event -eq 'terminal' -and $row.cancel -ne $false)) { throw 'Driver or turn changed' }
            return
        }
        if ($test.Owner.WaitForExit(50)) { throw 'Node exited during driver action' }
    } while ($clock.ElapsedMilliseconds -lt 10000)
    throw 'No matching receipt'
}

function Confirm-VueTerminal($Receipt,[string]$Title) {
    $script:stage = 'terminal'
    Wait-VueReceipt $Receipt 'terminal'
    Wait-VueIdle $test $Title
    Assert-VueDelivery $Receipt
    $test.LastReceipt = $Receipt
}

function Assert-VueDelivery($Receipt) {
    # 完成后和关窗后均重读实收，避免多发的一整对请求和终态因数量相等而通过。
    $records = @(Read-AurigaDriverEvents $test.Run 'agy')
    $sent = @($records | Where-Object event -ceq 'session/prompt')
    $done = @($records | Where-Object event -ceq 'terminal')
    if ($sent.Count -ne $Receipt.expectedPrompts -or $sent.Count -ne $done.Count -or
        @($done | Where-Object cancel).Count -or @($records | Where-Object event -ceq 'session/cancel').Count -or
        @(Read-AurigaDriverEvents $test.Run 'codex' | Where-Object event -ceq 'turn/start').Count) {
        throw 'Unexpected downstream request or terminal'
    }
    $expectedApprovals = [int]($Receipt.label -ceq 'acp-approval')
    foreach ($event in 'permission','approved') {
        $decisions = @($records | Where-Object event -ceq $event)
        if ($decisions.Count -ne $expectedApprovals -or ($expectedApprovals -and
            ($decisions[0].native -cne $Receipt.native -or $decisions[0].processId -ne $Receipt.processId -or
             $decisions[0].createdTime -cne $Receipt.createdTime))) { throw 'Unexpected approval traffic' }
    }
    foreach ($request in $sent) {
        $matched = @($done | Where-Object {
            $_.native -ceq $request.native -and $_.turn -ceq $request.turn -and $_.label -ceq $request.label -and
            $_.processId -eq $request.processId -and $_.createdTime -ceq $request.createdTime
        })
        if ($matched.Count -ne 1) { throw 'Terminal does not match original request' }
    }
}

function Confirm-VueModel($Receipt,[string]$Title,[string]$Phase) {
    $script:stage = 'selected-model'
    $clock = [Diagnostics.Stopwatch]::StartNew()
    $selector = [Windows.Automation.PropertyCondition]::new([Windows.Automation.AutomationElement]::ClassNameProperty,'selector')
    do {
        Assert-AurigaAction $test $clock $Title
        $buttons = @($test.UI.FindAll([Windows.Automation.TreeScope]::Descendants,$selector) | Where-Object {
            !$_.Current.IsOffscreen -and $_.Current.Name.StartsWith('模型 · ') -and
            $_.Current.ControlType -eq [Windows.Automation.ControlType]::Button
        })
        if ($buttons.Count -eq 1) {
            $values = @(Get-AurigaModelValues $buttons[0])
            # WebView2 的按钮有时只公开 aria-label。这里读取此会话的选中触发器，排除候选项。
            $label = $buttons[0].Current.Name.Substring('模型 · '.Length)
            $named = Test-AurigaModelValue $Receipt.label $false @($label)
            if ($named -and (!$values.Count -or (Test-AurigaModelValue $Receipt.label $false $values))) {
                Assert-AurigaAction $test $clock $Title
                Write-VueTiming @{event='model'; phase=$Phase; selectedMatches=$true; children=$values.Count}
                return
            }
        }
        if ($test.App.WaitForExit(50)) { throw 'Window unavailable' }
    } while ($clock.ElapsedMilliseconds -lt 7000)
    Write-VueTiming @{event='modelMismatch'; phase=$Phase; count=$buttons.Count
        trigger=($buttons.Count -eq 1 -and $named); childCount=$(if ($buttons.Count -eq 1) { $values.Count } else { 0 })}
    throw 'Wrong selected model'
}

function Test-VueGuard([string]$Title,[int]$Approvals) {
    $script:stage = 'close-guard'
    foreach ($action in '取消','确认关闭') {
        Assert-AurigaAction $test ([Diagnostics.Stopwatch]::StartNew()) $Title
        if (!$test.App.CloseMainWindow()) { throw 'Close request failed' }
        $null = Wait-AurigaControl $test '确认关闭窗口' 'modal'
        $null = Wait-AurigaControl $test "当前有 1 项运行中的任务，$Approvals 项待审批。"
        if ($action -eq '取消') {
            Invoke-AurigaButton $test '取消' 'btn-secondary'
            $null = Wait-AurigaControl $test '新建会话' 'icon-btn'
            if ($Approvals) { $null = Wait-AurigaControl $test 'Allow once' 'tone-allow' }
            Assert-AurigaAction $test ([Diagnostics.Stopwatch]::StartNew()) $Title
        } else {
            Invoke-AurigaButton $test '确认关闭' 'btn-danger'
            if (!$test.App.WaitForExit(8000) -or $test.App.ExitCode) { throw 'Confirmed close failed' }
            $test.App.Dispose()
            $test.App = $null
            $test.UI = $null
            $test.WindowIdentity = $null
        }
    }
}

function Test-VueBusyWindow([string]$Kind) {
    Start-VueSample @{scenario=$Kind}
    $test.Run = New-AurigaDriverRun $EvidenceRoot $AcpMock $CodexMock
    $approval = $Kind -eq 'approval'
    $title = if ($approval) { 'NpkgApproval' } else { 'NpkgActive' }
    $label = if ($approval) { 'acp-approval' } else { 'acp-hold' }
    Open-VueWindow $test
    New-VueConversation $test $title
    Confirm-VueOwner
    Send-VueTurn $test $title $label
    $receipt = Get-VueReceipt $label @()
    if ($approval) {
        Wait-VueReceipt $receipt 'permission'
        $null = Wait-AurigaControl $test 'Allow once' 'tone-allow'
    }
    Confirm-VueModel $receipt $title 'started'
    $original = Get-AurigaDriverProof $test
    Write-VueTiming @{event='active'; scenario=$Kind; pid=$test.Owner.Id; created=$test.Scope.OwnerTime.ToString()
        desktopPid=$test.App.Id; desktopCreated=$test.Scope.AppTime.ToString()
        driverPid=$receipt.processId; driverCreated=$receipt.createdTime; pending=$approval}
    Test-VueGuard $title ([int]$approval)
    foreach ($step in 'closed','reopened') {
        $script:stage = $step
        if ($step -eq 'reopened') {
            Start-VueSample @{scenario=$Kind; reopening=$true}
            Open-VueWindow $test
            Confirm-VueOwner
            $script:stage = 'select-session'
            Select-AurigaConversation $test $title
            $null = Wait-AurigaControl $test "*$label-closed*"
            Confirm-VueModel $receipt $title $step
        }
        Assert-AurigaDaemon $test -CheckFiles
        Confirm-AurigaDriverProcess $test.Run 'agy' $receipt
        Send-AurigaDriverStep $test.Run $label $step
        Wait-VueReceipt $receipt 'delta' $step
        $observed = Get-AurigaDriverProof $test
        $records = @(Read-AurigaDriverEvents $test.Run 'agy')
        if ($observed.starts.Count -ne $original.starts.Count -or
            @($records | Where-Object event -ceq 'session/prompt').Count -ne 1 -or
            @($records | Where-Object { $_.event -cin 'terminal','approved','session/load','session/resume','session/cancel' }).Count) {
            throw 'Unexpected startup, delivery or decision'
        }
        Write-VueTiming @{event=$step; sameOwner=$true; sameTurn=$true; sameDriver=$true; checkedLaunches=$observed.starts.Count}
    }
    $null = Wait-AurigaControl $test "*$label-reopened*"
    if ($approval) {
        $script:stage = 'approve'
        Wait-VueReceipt $receipt 'permission'
        Invoke-AurigaButton $test 'Allow once' 'tone-allow' $title
        Wait-VueReceipt $receipt 'approved'
    }
    Send-AurigaDriverStep $test.Run $label 'finish'
    Confirm-VueTerminal $receipt $title
    Write-VueDriverProof 'terminal'
    Close-AurigaIdleWindow $test
    Assert-AurigaDaemon $test
    Stop-VueNode
}
