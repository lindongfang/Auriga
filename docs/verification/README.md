# 验证记录

每次验证按 `<id>-<run>.md` 记录，结果使用 `PASS`、`FAIL` 或 `PARTIAL`。

记录实际执行的命令、结果证据、未执行的检查及原因、不稳定行为和剩余风险。

## V0.1 直聊与远程审批

从[阶段 1 验收表和复跑命令](phase-one-v01.md)查看 11 项标准的实测结果与限制。分项记录包括[节点接入](node-device-pairing-2027-01-01.md)、[事件与恢复](node-events-v01.md)、[双驱动直聊](direct-harness-v01.md)、[Codex](codex-driver-v01.md)、[Pi](pi-driver-v01.md)和[工作台](workbench-v01.md)。

[会话底座加固验证](session-kernel-v01.md)记录审批重放、并发回执、超时隔离和监听清理的回归用例。

[直聊状态与缓存保护](session-status-v01.md)记录 2027-01-02 新增的两项验收要求。[子 Agent 原生事件探测](session-status-probe-v01.md)已复现两处状态缺口，两项验收均为 PARTIAL。

[Pi 子 Agent 插件复验](pi-subagents-v01.md)记录后台启动、主 Agent 再次回答时的状态误判、内部提问和缓存对照。

[会话状态、缓存与恢复复核](session-acceptance-v01.md)记录新旧节点对照、失败重试、慢网审批修正与复跑步骤。

[直聊四态与后台任务回归](session-activity-v01.md)记录双驱动改造后的实测结果、桌面与手机真机复验和复跑步骤。
