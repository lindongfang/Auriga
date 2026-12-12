# 待规划事项

以下两项保留原路线图的设计约束，尚未排期。实施范围与验收条件由对应 OpenSpec 变更确定。

1. **活跃任务与待决审批期间防系统自动休眠（Keep Awake）**
   - **目标**：防止个人电脑空闲睡眠挂起 CPU 与网卡导致运行中 `Run` 中断或远程端无法连入审批。
   - **约束**：在 `crates/platform`（`auriga-platform`）封装三平台防空闲睡眠 RAII 守卫（Windows `SetThreadExecutionState(ES_SYSTEM_REQUIRED)`、macOS `IOPMAssertion` `PreventUserIdleSystemSleep`、Linux DBus / `systemd-inhibit`），仅阻止系统与网络休眠、允许正常熄屏锁屏；存在活跃 `Run` 或未决审批时自动持有，归零即释放，并提供全局开关。
2. **自动任务派发（Cron / 队列调度）与并发守卫**
   - **人工直通与出口信号量限流**：人工交互直通不排队；仅在自动调度器出口设置异步信号量（如默认 `Semaphore(4)`），未获许可前绝不提前拉起子进程，许可绑定根会话活跃 `Run` 生命周期并由 RAII 自动归还。
   - **防死锁与审批挂起让槽**：整棵根主会话与子 Agent 树合算父会话 1 个槽位，子 Agent 不额外申请全局槽位；自动任务若触发需真人确认的审批且超时未决，自动转入挂起态并让出调度槽位。
   - **跑完即卸、配额冷却与目录隔离**：`Run` 结束且无待决审批后立即（或短宽限期）卸载子进程；识别上游 `429` 或配额耗尽时暂停冷却队列；同物理 `cwd` 并发写任务自动串行或启用独立 Git Worktree（Windows 下须确认 Job Object 进程归零释放句柄后再清理目录）。
