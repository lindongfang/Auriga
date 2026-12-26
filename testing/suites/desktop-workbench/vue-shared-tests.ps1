#Requires -Version 7.4
# 纯内存回归测试：验证真实 VueSharedChoiceInvoker 两阶段并发准备与放行协议，不启动桌面、宿主或驱动。
$ErrorActionPreference = 'Stop'
Set-StrictMode -Version 3
. "$PSScriptRoot/vue-shared.ps1"

if (!('VueSharedInvokerTestHarness' -as [type])) {
  Add-Type -ReferencedAssemblies System.Threading,System.Threading.Thread -TypeDefinition @'
using System;
using System.Reflection;
using System.Threading;

public sealed class VueSharedInvokerCaseResult {
    public string Name;
    public bool Threw;
    public string ExceptionType;
    public string ExceptionMessage;
    public int LeftCalls;
    public int RightCalls;
    public bool Overlap;
    public bool PostRelease;
}

public static class VueSharedInvokerTestHarness {
    private static Array InvokeCore(
        Type invokerType,
        Func<Action> leftPrepare,
        Func<Action> rightPrepare,
        int prepareTimeoutMs,
        int joinTimeoutMs,
        CancellationToken cancel) {
        MethodInfo method = invokerType.GetMethod(
            "InvokeSimultaneousCore",
            BindingFlags.Public | BindingFlags.Static
        );
        if (method == null) throw new MissingMethodException("InvokeSimultaneousCore");
        try {
            return (Array)method.Invoke(null, new object[] {
                leftPrepare, rightPrepare, prepareTimeoutMs, joinTimeoutMs, cancel
            });
        } catch (TargetInvocationException tie) when (tie.InnerException != null) {
            throw tie.InnerException;
        }
    }

    public static VueSharedInvokerCaseResult RunNormalOverlap(Type invokerType) {
        int left = 0, right = 0;
        Array records = InvokeCore(
            invokerType,
            () => () => { Interlocked.Increment(ref left); Thread.Sleep(15); },
            () => () => { Interlocked.Increment(ref right); Thread.Sleep(15); },
            3000,
            10000,
            CancellationToken.None
        );
        object r0 = records.GetValue(0);
        object r1 = records.GetValue(1);
        Type recType = r0.GetType();
        long b0 = (long)recType.GetField("Begin").GetValue(r0);
        long e0 = (long)recType.GetField("End").GetValue(r0);
        long b1 = (long)recType.GetField("Begin").GetValue(r1);
        long e1 = (long)recType.GetField("End").GetValue(r1);
        bool overlap = b0 < e1 && b1 < e0;
        return new VueSharedInvokerCaseResult {
            Name = "normal_overlap",
            Threw = false,
            LeftCalls = Volatile.Read(ref left),
            RightCalls = Volatile.Read(ref right),
            Overlap = overlap,
            PostRelease = false,
        };
    }

    public static VueSharedInvokerCaseResult RunPrepFailure(Type invokerType, string mode, int failDelayMs) {
        int left = 0, right = 0;
        bool threw = false;
        string exType = null;
        string exMsg = null;
        bool postRelease = false;
        try {
            InvokeCore(
                invokerType,
                () => {
                    if (mode == "left" || mode == "both") {
                        if (failDelayMs > 0) Thread.Sleep(failDelayMs);
                        throw new InvalidOperationException("injected left missing button");
                    }
                    if (failDelayMs == 0) Thread.Sleep(5);
                    return () => { Interlocked.Increment(ref left); };
                },
                () => {
                    if (mode == "right" || mode == "both") {
                        if (failDelayMs > 0) Thread.Sleep(failDelayMs);
                        throw new InvalidOperationException("injected right missing button");
                    }
                    if (failDelayMs == 0) Thread.Sleep(5);
                    return () => { Interlocked.Increment(ref right); };
                },
                3000,
                10000,
                CancellationToken.None
            );
        } catch (Exception ex) {
            threw = true;
            exType = ex.GetType().Name;
            exMsg = ex.Message;
            postRelease = exType == "VueSharedPostReleaseInvokeException";
        }
        return new VueSharedInvokerCaseResult {
            Name = failDelayMs > 0 ? ("prep_fail_" + mode + "_after_peer_waiting") : ("prep_fail_" + mode),
            Threw = threw,
            ExceptionType = exType,
            ExceptionMessage = exMsg,
            LeftCalls = Volatile.Read(ref left),
            RightCalls = Volatile.Read(ref right),
            Overlap = false,
            PostRelease = postRelease,
        };
    }

    public static VueSharedInvokerCaseResult RunPrepTimeout(Type invokerType, string slowSide) {
        int left = 0, right = 0;
        bool threw = false;
        string exType = null;
        string exMsg = null;
        bool postRelease = false;
        using (var releaseSlow = new ManualResetEventSlim(false)) {
            var releaser = new Thread(() => {
                Thread.Sleep(350);
                releaseSlow.Set();
            }) { IsBackground = true };
            releaser.Start();
            try {
                InvokeCore(
                    invokerType,
                    () => {
                        if (slowSide == "left") releaseSlow.Wait(3000);
                        return () => { Interlocked.Increment(ref left); };
                    },
                    () => {
                        if (slowSide == "right") releaseSlow.Wait(3000);
                        return () => { Interlocked.Increment(ref right); };
                    },
                    120,
                    5000,
                    CancellationToken.None
                );
            } catch (Exception ex) {
                threw = true;
                exType = ex.GetType().Name;
                exMsg = ex.Message;
                postRelease = exType == "VueSharedPostReleaseInvokeException";
            } finally {
                releaseSlow.Set();
                releaser.Join(2000);
            }
        }
        // 等待一拍确认无后台残留派发。
        Thread.Sleep(40);
        return new VueSharedInvokerCaseResult {
            Name = "prep_timeout_" + slowSide,
            Threw = threw,
            ExceptionType = exType,
            ExceptionMessage = exMsg,
            LeftCalls = Volatile.Read(ref left),
            RightCalls = Volatile.Read(ref right),
            Overlap = false,
            PostRelease = postRelease,
        };
    }

    public static VueSharedInvokerCaseResult RunCancelledBeforeRelease(Type invokerType) {
        int left = 0, right = 0;
        bool threw = false;
        string exType = null;
        string exMsg = null;
        bool postRelease = false;
        using (var cts = new CancellationTokenSource())
        using (var slowGate = new ManualResetEventSlim(false)) {
            var canceler = new Thread(() => {
                Thread.Sleep(60);
                cts.Cancel();
                Thread.Sleep(40);
                slowGate.Set();
            }) { IsBackground = true };
            canceler.Start();
            try {
                InvokeCore(
                    invokerType,
                    () => () => { Interlocked.Increment(ref left); },
                    () => {
                        slowGate.Wait(2000);
                        return () => { Interlocked.Increment(ref right); };
                    },
                    3000,
                    5000,
                    cts.Token
                );
            } catch (Exception ex) {
                threw = true;
                exType = ex.GetType().Name;
                exMsg = ex.Message;
                postRelease = exType == "VueSharedPostReleaseInvokeException";
            } finally {
                slowGate.Set();
                canceler.Join(2000);
            }
        }
        Thread.Sleep(30);
        return new VueSharedInvokerCaseResult {
            Name = "prep_cancelled",
            Threw = threw,
            ExceptionType = exType,
            ExceptionMessage = exMsg,
            LeftCalls = Volatile.Read(ref left),
            RightCalls = Volatile.Read(ref right),
            Overlap = false,
            PostRelease = postRelease,
        };
    }

    public static VueSharedInvokerCaseResult RunPostReleaseInvokeError(Type invokerType) {
        int left = 0, right = 0;
        bool threw = false;
        string exType = null;
        string exMsg = null;
        bool postRelease = false;
        try {
            InvokeCore(
                invokerType,
                () => () => { Interlocked.Increment(ref left); Thread.Sleep(10); },
                () => () => {
                    Interlocked.Increment(ref right);
                    throw new InvalidOperationException("injected post-release UIA invoke fault");
                },
                3000,
                10000,
                CancellationToken.None
            );
        } catch (Exception ex) {
            threw = true;
            exType = ex.GetType().Name;
            exMsg = ex.Message;
            postRelease = exType == "VueSharedPostReleaseInvokeException";
            if (!postRelease) {
                throw new InvalidOperationException("expected VueSharedPostReleaseInvokeException, got " + exType);
            }
            bool leftCompleted = (bool)ex.GetType().GetProperty("LeftCompleted").GetValue(ex);
            bool rightCompleted = (bool)ex.GetType().GetProperty("RightCompleted").GetValue(ex);
            object leftErr = ex.GetType().GetProperty("LeftError").GetValue(ex);
            object rightErr = ex.GetType().GetProperty("RightError").GetValue(ex);
            if (!leftCompleted || rightCompleted || leftErr != null || rightErr == null) {
                throw new InvalidOperationException("post-release metadata mismatch");
            }
        }
        return new VueSharedInvokerCaseResult {
            Name = "post_release_invoke_error",
            Threw = threw,
            ExceptionType = exType,
            ExceptionMessage = exMsg,
            LeftCalls = Volatile.Read(ref left),
            RightCalls = Volatile.Read(ref right),
            Overlap = false,
            PostRelease = postRelease,
        };
    }
}
'@
}

$invoker = [VueSharedChoiceInvoker]
$results = @(
  [VueSharedInvokerTestHarness]::RunNormalOverlap($invoker),
  [VueSharedInvokerTestHarness]::RunPrepFailure($invoker, 'left', 0),
  [VueSharedInvokerTestHarness]::RunPrepFailure($invoker, 'right', 0),
  [VueSharedInvokerTestHarness]::RunPrepFailure($invoker, 'both', 0),
  [VueSharedInvokerTestHarness]::RunPrepFailure($invoker, 'left', 20),
  [VueSharedInvokerTestHarness]::RunPrepFailure($invoker, 'right', 20),
  [VueSharedInvokerTestHarness]::RunPrepTimeout($invoker, 'left'),
  [VueSharedInvokerTestHarness]::RunPrepTimeout($invoker, 'right'),
  [VueSharedInvokerTestHarness]::RunCancelledBeforeRelease($invoker),
  [VueSharedInvokerTestHarness]::RunPostReleaseInvokeError($invoker)
)

# 逐项严格断言
$normal = $results[0]
if ($normal.Threw -or $normal.LeftCalls -ne 1 -or $normal.RightCalls -ne 1 -or !$normal.Overlap) {
  throw "normal_overlap failed: $($normal | ConvertTo-Json -Compress)"
}
foreach ($name in 'prep_fail_left','prep_fail_right','prep_fail_both','prep_fail_left_after_peer_waiting','prep_fail_right_after_peer_waiting') {
  $item = $results | Where-Object { $_.Name -eq $name }
  if (!$item.Threw -or $item.LeftCalls -ne 0 -or $item.RightCalls -ne 0 -or $item.PostRelease -or $item.ExceptionMessage -notmatch 'missing button') {
    throw "$name failed: $($item | ConvertTo-Json -Compress)"
  }
}
foreach ($name in 'prep_timeout_left','prep_timeout_right') {
  $item = $results | Where-Object { $_.Name -eq $name }
  if (!$item.Threw -or $item.LeftCalls -ne 0 -or $item.RightCalls -ne 0 -or $item.PostRelease -or $item.ExceptionType -ne 'TimeoutException') {
    throw "$name failed: $($item | ConvertTo-Json -Compress)"
  }
}
$cancelled = $results | Where-Object { $_.Name -eq 'prep_cancelled' }
if (!$cancelled.Threw -or $cancelled.LeftCalls -ne 0 -or $cancelled.RightCalls -ne 0 -or $cancelled.PostRelease -or $cancelled.ExceptionType -ne 'OperationCanceledException') {
  throw "prep_cancelled failed: $($cancelled | ConvertTo-Json -Compress)"
}
$post = $results | Where-Object { $_.Name -eq 'post_release_invoke_error' }
if (!$post.Threw -or !$post.PostRelease -or $post.LeftCalls -ne 1 -or $post.RightCalls -ne 1 -or $post.ExceptionMessage -notmatch 'no cross-process rollback') {
  throw "post_release_invoke_error failed: $($post | ConvertTo-Json -Compress)"
}

Write-Host ($results | ConvertTo-Json -Depth 4)
Write-Host "PASS vue-shared-tests ($($results.Count)/$($results.Count): normal overlap, left/right/both prep fail, left/right prep timeout, cancel before release, post-release invoke fault)"
