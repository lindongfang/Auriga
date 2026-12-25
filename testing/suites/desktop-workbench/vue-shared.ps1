# IVW-016。两扇普通窗口，各自独立的 WebView 配置目录，共用同一测试宿主。
if (!('VueSharedChoiceInvoker' -as [type])) {
  Add-Type -ReferencedAssemblies UIAutomationClient,UIAutomationTypes,System.Threading,System.Threading.Thread -TypeDefinition @'
using System;
using System.Diagnostics;
using System.Runtime.InteropServices;
using System.Threading;
using System.Windows.Automation;

public sealed class VueSharedInvokeRecord {
    public long Begin;
    public long End;
    public double DurationMs;
}

public sealed class VueSharedPostReleaseInvokeException : InvalidOperationException {
    public Exception LeftError { get; }
    public Exception RightError { get; }
    public bool LeftCompleted { get; }
    public bool RightCompleted { get; }

    public VueSharedPostReleaseInvokeException(
        Exception leftError,
        Exception rightError,
        bool leftCompleted,
        bool rightCompleted)
        : base(
            "shared action invoke failed after release (no cross-process rollback): " +
            (leftError != null ? leftError.Message : rightError != null ? rightError.Message : "unknown"),
            leftError ?? rightError) {
        LeftError = leftError;
        RightError = rightError;
        LeftCompleted = leftCompleted;
        RightCompleted = rightCompleted;
    }
}

public static class VueSharedChoiceInvoker {
    [DefaultDllImportSearchPaths(DllImportSearchPath.System32)]
    [DllImport("user32.dll", ExactSpelling = true, SetLastError = true)]
    private static extern bool MoveWindow(IntPtr hWnd, int x, int y, int width, int height, bool repaint);

    [DefaultDllImportSearchPaths(DllImportSearchPath.System32)]
    [DllImport("user32.dll", ExactSpelling = true)]
    private static extern bool ShowWindow(IntPtr hWnd, int cmdShow);

    [DefaultDllImportSearchPaths(DllImportSearchPath.System32)]
    [DllImport("user32.dll", ExactSpelling = true)]
    private static extern int GetSystemMetrics(int index);

    public static void ArrangeSideBySide(IntPtr leftHandle, IntPtr rightHandle) {
        if (leftHandle == IntPtr.Zero || rightHandle == IntPtr.Zero) return;
        int screenWidth = GetSystemMetrics(0);
        int screenHeight = GetSystemMetrics(1);
        if (screenWidth <= 0 || screenHeight <= 0) return;
        int width = Math.Max(640, Math.Min(900, (screenWidth / 2) - 20));
        int height = Math.Max(600, Math.Min(820, screenHeight - 80));
        int rightX = Math.Min(width + 20, Math.Max(10, screenWidth - width - 10));
        ShowWindow(leftHandle, 9);
        ShowWindow(rightHandle, 9);
        MoveWindow(leftHandle, 10, 20, width, height, true);
        MoveWindow(rightHandle, rightX, 20, width, height, true);
    }

    private static InvokePattern ResolveEnabledButton(IntPtr handle, int pid, string name) {
        AutomationElement window = AutomationElement.FromHandle(handle);
        if (window.Current.ProcessId != pid) {
            throw new InvalidOperationException("window changed");
        }
        var condition = new AndCondition(
            new PropertyCondition(AutomationElement.NameProperty, name),
            new PropertyCondition(AutomationElement.ControlTypeProperty, ControlType.Button),
            new PropertyCondition(AutomationElement.IsEnabledProperty, true)
        );
        AutomationElementCollection buttons = window.FindAll(TreeScope.Descendants, condition);
        if (buttons.Count != 1) {
            throw new InvalidOperationException("ambiguous action");
        }
        return (InvokePattern)buttons[0].GetCurrentPattern(InvokePattern.Pattern);
    }

    private static void TryCancel(CancellationTokenSource cts) {
        try { cts.Cancel(); } catch (ObjectDisposedException) { }
    }

    private static void WarmBarrier() {
        // 仅预热无副作用双线程屏障与高精度计时器，不触碰任何窗口控件，消除新进程首次并发调度偏斜。
        var warm = new Barrier(2);
        var w1 = new Thread(() => { try { warm.SignalAndWait(5000); Stopwatch.GetTimestamp(); } catch { } }) { IsBackground = true };
        var w2 = new Thread(() => { try { warm.SignalAndWait(5000); Stopwatch.GetTimestamp(); } catch { } }) { IsBackground = true };
        w1.SetApartmentState(ApartmentState.MTA);
        w2.SetApartmentState(ApartmentState.MTA);
        w1.Start();
        w2.Start();
        if (w1.Join(5000) && w2.Join(5000)) {
            warm.Dispose();
        }
    }

    public static VueSharedInvokeRecord[] InvokeSimultaneous(
        IntPtr leftHandle, int leftPid, string leftName,
        IntPtr rightHandle, int rightPid, string rightName) {
        return InvokeSimultaneousCore(
            () => {
                InvokePattern pattern = ResolveEnabledButton(leftHandle, leftPid, leftName);
                return () => pattern.Invoke();
            },
            () => {
                InvokePattern pattern = ResolveEnabledButton(rightHandle, rightPid, rightName);
                return () => pattern.Invoke();
            },
            12000,
            30000,
            CancellationToken.None
        );
    }

    // 两阶段并发放行协议：仅在两侧均准备完成且在 Barrier 后置动作中确认未中止/未取消时才放行执行；
    // 绝不调用 RemoveParticipant，任一侧放行前失败、超时或取消均保证两侧零派发。
    public static VueSharedInvokeRecord[] InvokeSimultaneousCore(
        Func<Action> leftPrepare,
        Func<Action> rightPrepare,
        int prepareTimeoutMs,
        int joinTimeoutMs,
        CancellationToken externalCancel) {
        if (leftPrepare == null) throw new ArgumentNullException(nameof(leftPrepare));
        if (rightPrepare == null) throw new ArgumentNullException(nameof(rightPrepare));
        if (prepareTimeoutMs <= 0) throw new ArgumentOutOfRangeException(nameof(prepareTimeoutMs));
        if (joinTimeoutMs <= 0) throw new ArgumentOutOfRangeException(nameof(joinTimeoutMs));

        externalCancel.ThrowIfCancellationRequested();
        WarmBarrier();
        externalCancel.ThrowIfCancellationRequested();

        var records = new VueSharedInvokeRecord[2];
        var prepErrors = new Exception[2];
        var invokeErrors = new Exception[2];
        var ready = new int[2];
        int aborted = 0;
        int released = 0;

        var cts = CancellationTokenSource.CreateLinkedTokenSource(externalCancel);
        var barrier = new Barrier(2, _ => {
            if (Volatile.Read(ref aborted) == 0 &&
                !cts.IsCancellationRequested &&
                Volatile.Read(ref ready[0]) == 1 &&
                Volatile.Read(ref ready[1]) == 1) {
                Volatile.Write(ref released, 1);
            }
        });

        void RunSide(int index, Func<Action> prepare) {
            Action action;
            try {
                if (Volatile.Read(ref aborted) != 0 || cts.IsCancellationRequested) {
                    return;
                }
                action = prepare();
                if (action == null) {
                    throw new InvalidOperationException("missing action");
                }
            } catch (Exception ex) {
                prepErrors[index] = ex;
                Interlocked.Exchange(ref aborted, 1);
                TryCancel(cts);
                return;
            }

            Volatile.Write(ref ready[index], 1);
            if (Volatile.Read(ref aborted) != 0 || cts.IsCancellationRequested) {
                return;
            }

            bool barrierPassed;
            try {
                barrierPassed = barrier.SignalAndWait(prepareTimeoutMs, cts.Token);
            } catch (OperationCanceledException ex) {
                if (externalCancel.IsCancellationRequested && prepErrors[index] == null) {
                    prepErrors[index] = ex;
                }
                return;
            } catch (Exception ex) {
                prepErrors[index] = ex;
                Interlocked.Exchange(ref aborted, 1);
                TryCancel(cts);
                return;
            }

            if (!barrierPassed) {
                prepErrors[index] = new TimeoutException("action prepare timeout");
                Interlocked.Exchange(ref aborted, 1);
                TryCancel(cts);
                return;
            }

            if (Volatile.Read(ref released) != 1) {
                return;
            }

            // 已过统一放行点，进入真实双侧调用阶段；此阶段异常无法做跨进程原子回滚。
            try {
                long begin = Stopwatch.GetTimestamp();
                action();
                long end = Stopwatch.GetTimestamp();
                records[index] = new VueSharedInvokeRecord {
                    Begin = begin,
                    End = end,
                    DurationMs = Math.Round((end - begin) * 1000.0 / Stopwatch.Frequency, 3),
                };
            } catch (Exception ex) {
                invokeErrors[index] = ex;
            }
        }

        var t0 = new Thread(() => RunSide(0, leftPrepare)) { IsBackground = true };
        var t1 = new Thread(() => RunSide(1, rightPrepare)) { IsBackground = true };
        t0.SetApartmentState(ApartmentState.MTA);
        t1.SetApartmentState(ApartmentState.MTA);

        var joinWatch = Stopwatch.StartNew();
        t0.Start();
        t1.Start();

        bool j0 = t0.Join(joinTimeoutMs);
        int rem = Math.Max(0, joinTimeoutMs - (int)joinWatch.ElapsedMilliseconds);
        bool j1 = t1.Join(rem);
        if (!j0 || !j1) {
            Interlocked.Exchange(ref aborted, 1);
            TryCancel(cts);
            if (!j0) j0 = t0.Join(200);
            if (!j1) j1 = t1.Join(200);
        }

        bool bothJoined = j0 && j1;
        if (bothJoined) {
            barrier.Dispose();
            cts.Dispose();
        }

        if (Volatile.Read(ref released) == 0) {
            Exception primaryPrep = PickPreparationError(prepErrors[0], prepErrors[1]);
            if (primaryPrep != null) throw primaryPrep;
            if (externalCancel.IsCancellationRequested) {
                throw new OperationCanceledException(externalCancel);
            }
            if (!bothJoined) {
                throw new TimeoutException("shared action thread timeout");
            }
            throw new InvalidOperationException("shared action preparation aborted before release");
        }

        if (!bothJoined) {
            throw new TimeoutException("shared action thread timeout after release");
        }
        if (invokeErrors[0] != null || invokeErrors[1] != null) {
            throw new VueSharedPostReleaseInvokeException(
                invokeErrors[0],
                invokeErrors[1],
                records[0] != null,
                records[1] != null
            );
        }
        if (records[0] == null || records[1] == null) {
            throw new InvalidOperationException("missing action");
        }
        return records;
    }

    private static Exception PickPreparationError(Exception left, Exception right) {
        if (left != null && !(left is OperationCanceledException)) return left;
        if (right != null && !(right is OperationCanceledException)) return right;
        return left ?? right;
    }
}
'@
}

function Invoke-SharedChoice([string]$Left,[string]$Right) {
  $first.Refresh()
  $peer.Refresh()
  $records=[VueSharedChoiceInvoker]::InvokeSimultaneous(
    $first.MainWindowHandle,$first.Id,$Left,
    $peer.MainWindowHandle,$peer.Id,$Right
  )
  if ($records.Count -ne 2) { throw 'missing action' }
  $skew=[Math]::Abs($records[0].Begin-$records[1].Begin)*1000.0/[Diagnostics.Stopwatch]::Frequency
  $overlap=$records[0].Begin -lt $records[1].End -and $records[1].Begin -lt $records[0].End
  Write-Host "TRACE windows=2 ready=2 launchSkewMs=$([math]::Round($skew,3)) invokeOverlap=$overlap leftInvokeMs=$($records[0].DurationMs) rightInvokeMs=$($records[1].DurationMs)"
  if (!$overlap) { throw 'actions did not overlap' }
}

function Get-SharedField {
  $edit=Find-Control '消息正文' 'Edit'
  return $edit.GetCurrentPattern([System.Windows.Automation.ValuePattern]::Pattern).Current.Value
}

function Read-SharedDecision {
  $deadline=[DateTime]::UtcNow.AddSeconds(20)
  do {
    $shown=@(Read-Controls | Where-Object { $_.Current.Name -in '已裁决 · 允许本次','已裁决 · 拒绝并中断回合' })
    if ($shown.Count -eq 1) {
      if ($shown[0].Current.Name -eq '已裁决 · 允许本次') { return 'allow_once' }
      return 'reject_always'
    }
    Start-Sleep -Milliseconds 180
  } while ([DateTime]::UtcNow -lt $deadline)
  throw 'missing or ambiguous decision'
}

function Set-SharedSideBySide {
  # 仅在右侧协作抽屉关闭状态下并排摆放双窗，避免缩窄至 <1140px 触发协作区模态遮罩（inert）阻塞主画布按钮。
  $first.Refresh()
  $peer.Refresh()
  [VueSharedChoiceInvoker]::ArrangeSideBySide($first.MainWindowHandle,$peer.MainWindowHandle)
}

function Test-SharedDecision {
  $script:step='shared-approval'
  Set-SharedSideBySide
  foreach ($window in $first,$peer) {
    $script:app=$window
    $null=Find-Control '允许本次' 'Button'
    $null=Find-Control '拒绝并中断回合' 'Button'
  }
  Invoke-SharedChoice '允许本次' '拒绝并中断回合'
  $script:step='shared-decision'
  $script:app=$first
  $script:choice=Read-SharedDecision
  $null=Find-Marker 'resumed-after-approval'
  $script:app=$peer
  if ((Read-SharedDecision) -ne $script:choice) { throw 'decision differs' }
  $null=Find-Marker 'resumed-after-approval'
  Write-Host 'PASS both windows agree on the same decision'
}

function Test-SharedQueue {
  $script:step='shared-last-slot'
  Set-SharedSideBySide
  foreach ($window in $first,$peer) {
    $script:app=$window
    $null=Find-Marker '排队中 2 条'
  }
  $script:app=$first
  Set-Field '消息正文' 'QueuedThirdA'
  $null=Find-Control '排队' 'Button'
  $script:app=$peer
  Set-Field '消息正文' 'QueuedThirdB'
  $null=Find-Control '排队' 'Button'
  Invoke-SharedChoice '排队' '排队'
  $script:step='shared-confirm'
  $until=[DateTime]::UtcNow.AddSeconds(15)
  do {
    $script:app=$first
    $a=Get-SharedField
    $script:app=$peer
    $b=Get-SharedField
  } while ($a -and $b -and [DateTime]::UtcNow -lt $until)
  if ($a -ceq '' -and $b -ceq 'QueuedThirdB') { $script:choice='A';$winner=$first;$other=$peer }
  elseif ($b -ceq '' -and $a -ceq 'QueuedThirdA') { $script:choice='B';$winner=$peer;$other=$first }
  else { throw 'ambiguous draft after concurrent inputs' }
  $script:app=$other
  # 这组有效的同时提交争用最后一格，队满返回 InvalidRequest。检查实际错误，不能以本地满队提示替代。
  try {
    $null=Find-Control '提交提示词失败'
  } catch {
    $controls=@(Read-Controls)
    $hasLocalFull=@($controls | Where-Object { ([string]$_.Current.Name).Trim() -eq '排队已满，草稿已保留' }).Count -gt 0
    $queueButtons=@($controls | Where-Object { $_.Current.Name -eq '排队' -and $_.Current.ControlType.ProgrammaticName -eq 'ControlType.Button' })
    $queueDisabled=($queueButtons.Count -eq 1 -and !$queueButtons[0].Current.IsEnabled)
    Write-Host "TRACE shared-confirm choice=$script:choice loserServerErr=False loserLocalFull=$hasLocalFull loserQueueBtnDisabled=$queueDisabled"
    throw
  }
  $queued=@(Read-Controls | Where-Object { $_.Current.Name -eq '排队' })
  if ($queued.Count -ne 1 -or $queued[0].Current.IsEnabled) { throw 'losing window must keep its blocked queue action' }
  $null=Find-Control '允许本次' 'Button'
  Assert-Driver
  $script:step='shared-cancel'
  $script:app=$winner
  Press-Button '停止'
  foreach ($window in $winner,$other) {
    $script:app=$window
    $null=Find-Marker '已取消（未派发）'
    $records=@(Read-Controls | Where-Object { $_.Current.Name -eq '重新编辑未发送消息' })
    $enabled=@($records | Where-Object { $_.Current.IsEnabled }).Count
    if ($records.Count -ne 3 -or $enabled -ne $(if ($window.Id -eq $winner.Id) { 3 } else { 0 })) {
      throw 'expected three cancelled messages, enabled only in the empty composer'
    }
  }
  Assert-ComposeField '消息正文' $(if ($script:choice -eq 'A') { 'QueuedThirdB' } else { 'QueuedThirdA' })
  Write-Host 'PASS shared queue accepted one last input, refused the other and kept its draft'
}

# 只在受控对端提供的合成问题上选择，不调用外部服务。
function Select-SharedAnswer([string]$Label) {
  $item=Find-Marker $Label 'Button'
  Press-Button $item.Current.Name
}

function Test-SharedQuestions {
  $script:step='shared-questions'
  Set-SharedSideBySide
  foreach ($window in $first,$peer) {
    $script:app=$window
    $null=Find-Marker '已确认 0/2'
    Select-SharedAnswer 'Production'
    Press-Button '下一题'
    Select-SharedAnswer $(if ($window.Id -eq $first.Id) { '第一选项' } else { '第二选项' })
    $null=Find-Marker '已确认 2/2'
    $null=Find-Control '提交回答' 'Button'
  }
  $script:step='shared-submit'
  Invoke-SharedChoice '提交回答' '提交回答'
  $script:choice=''
  foreach ($window in $first,$peer) {
    $script:app=$window
    $null=Find-Marker 'codex-elicit-answered'
    $null=Find-Control '已回答'
    Press-Button '全部对照'
    $null=Find-Control 'Production'
    $options=@(Read-Controls | Where-Object { $_.Current.Name -in '第一选项','第二选项' })
    if ($options.Count -ne 1) { throw 'ambiguous selection' }
    $actual=if ($options[0].Current.Name -eq '第一选项') { 'A' } else { 'B' }
    if ($script:choice -and $script:choice -ne $actual) { throw 'answer mismatch' }
    $script:choice=$actual
    $null=Find-Control '取消本轮' 'Button'
  }
  $script:step='shared-cancel-after-answer'
  Press-Button '取消本轮'
  $null=Find-Control '已取消'
  $script:app=$first
  $null=Find-Control '已取消'
  Write-Host 'PASS multi-question decisions converged, subsequent approval cancelled'
}

function Assert-SharedReadOnly {
  # 同时核对子详情的待审批内容和主画布的唯一动作，防止子页尚未加载时空断言通过。
  $null=Find-Control '待审批 · 当前只读'
  $view=Find-Control '子代理对话'
  $rows=@($view.FindAll([System.Windows.Automation.TreeScope]::Descendants,[System.Windows.Automation.Condition]::TrueCondition))
  $pending=@($rows | Where-Object { $_.Current.Name -eq '待审批 · 当前只读' })
  $actions=@($rows | Where-Object { $_.Current.Name -in '允许本次','拒绝并中断回合','取消本轮','跳过','提交回答' })
  if ($pending.Count -ne 1 -or $actions.Count) { throw 'child must have one read-only decision' }
  $null=Find-Control '允许本次' 'Button'
  if (@(Read-Controls | Where-Object { $_.Current.Name -eq '允许本次' }).Count -ne 1) { throw 'duplicated action' }
  Write-Host 'TRACE childPending=1 childActions=0 mainAllow=1'
}

function Open-SharedChildHistory {
  # 旧窗口已收到实时子事件。另一窗口只读主首屏与索引，按原规则显式展开固定样本的第一项。
  $script:step='shared-child-history'
  $null=Find-Control '查看子代理' 'Button'
  $delegations=@(Read-Controls | Where-Object { $_.Current.Name -eq '查看子代理' -and $_.Current.IsEnabled })
  if ($delegations.Count -ne 2) { throw 'missing test delegations' }
  $delegations[0].GetCurrentPattern([System.Windows.Automation.InvokePattern]::Pattern).Invoke()
  Assert-SharedReadOnly
  Press-Button '关闭协作区'
  $script:step='shared-child-on-main'
}

function Test-SharedChild {
  $script:step='shared-child-source'
  $script:app=$first
  Press-Button '查看来源子代理'
  Assert-SharedReadOnly
  Press-Button '关闭协作区'
  $script:step='shared-child-approval'
  Set-SharedSideBySide
  Invoke-SharedChoice '允许本次' '拒绝并中断回合'
  $script:choice=''
  foreach ($window in $first,$peer) {
    $script:app=$window
    $actual=Read-SharedDecision
    if ($script:choice -and $script:choice -ne $actual) { throw 'child decision mismatch' }
    $script:choice=$actual
    $null=Find-Control 'Continue?'
    $null=Find-Control '跳过' 'Button'
  }
  $script:step='shared-skip-child'
  Press-Button '跳过'
  $null=Find-Control '已跳过'
  $script:app=$first
  $null=Find-Control '已跳过'
  Write-Host 'PASS child source view, approval and skipped question converged'
}

function Test-SharedWindows {
  $cases=@{SharedApproval='approval_suspend';SharedQueue='approval_suspend';SharedChild='subagent_diagnostics';SharedQuestions='elicit_happy'}
  if ($RealCodex -or !$cases.ContainsKey($Mode) -or $childEnv.AURIGA_MOCK_CODEX_MODE -ne $cases[$Mode]) {
    throw 'requires controlled approval'
  }
  $script:step='shared-hold'
  Set-Field '消息正文' 'HoldApproval'
  Press-Button '发送'
  $ready=if ($Mode -eq 'SharedQuestions') { '下一题' } else { '允许本次' }
  $null=Find-Control $ready 'Button'
  Assert-Driver
  if ($Mode -eq 'SharedQueue') {
    $script:step='shared-first-two'
    foreach ($body in (Get-ComposeMessage 'Queued'),'QueuedSecond') {
      Set-Field '消息正文' $body
      Press-Button '排队'
      $null=Find-Control '停止' 'Button'
      Assert-ComposeField '消息正文' ''
    }
  }
  $first=$app
  $profile=$childEnv.WEBVIEW2_USER_DATA_FOLDER
  $peer=$null
  try {
    $script:app=$null
    $childEnv.WEBVIEW2_USER_DATA_FOLDER=Join-Path $data 'peer-webview-profile'
    Start-FixtureWindow
    $peer=$app
    if ($first.HasExited -or $peer.Id -eq $first.Id) { throw 'missing peer process' }
    Assert-Driver
    $script:step='shared-open'
    Press-Button $second
    if ($Mode -eq 'SharedChild') { Open-SharedChildHistory }
    $null=Find-Control $ready 'Button'
    switch ($Mode) {
      'SharedQueue' { Test-SharedQueue }
      'SharedChild' { Test-SharedChild }
      'SharedQuestions' { Test-SharedQuestions }
      'SharedApproval' { Test-SharedDecision }
    }
    Assert-Driver
  } finally {
    $childEnv.WEBVIEW2_USER_DATA_FOLDER=$profile
    if (!$peer -and $app -and $app.Id -ne $first.Id) { $peer=$app }
    $script:app=$first
    if ($peer) {
      try {
        if (!$peer.HasExited) {
          $script:app=$peer
          $null=$peer.CloseMainWindow()
          if (!$peer.WaitForExit(2000)) {
            if (@(Read-Controls | Where-Object { $_.Current.Name -eq '确认关闭窗口' }).Count) { Press-Button '确认关闭' }
            if (!$peer.WaitForExit(13000)) { throw 'peer close failed' }
          }
        }
        if ($peer.ExitCode -ne 0) { throw 'abnormal peer exit' }
      } finally {
        $script:app=$first
        if (!$peer.HasExited) { $peer.Kill(); $null=$peer.WaitForExit(5000) }
        $peer.Dispose()
      }
    }
  }
  Assert-Driver
}
