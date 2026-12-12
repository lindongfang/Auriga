# acp-driver Specification

## MODIFIED Requirements

### Requirement: Codex 原生附件安全透传（image Data URL 与受控临时 localImage）

原生 Codex 驱动 MUST 校验 `root_session_id` 与 `session_blob_refs` 附件归属并拒绝内部或非法 ID、超限和不支持的附件。预算内光栅图以 `image` Data URL 下发，超出内联预算的光栅图以带安全扩展名的只读 `localImage { path }` 副本下发，合法 UTF-8 文本转 `text`，主动载荷不得伪装为图片。暂存目录为受 `host.lock` 保护的 `runtime/staged-attachments/codex/`，支持受控回退。正常或取消终态后 MUST 按回合独立保留副本 30 秒（测试可缩时）再异步清理。停机或下行断连 MUST 收束会话清理任务，有界处理占用的文件。启动 MUST 持锁清扫本实例受控及旧版暂存目录中的孤儿。所有清理 MUST 保留原文件、永久 Blob 和其他实例的副本。

#### Scenario: 小图 Data URL、大图受控临时 localImage 清理与主动载荷拦截

- **WHEN** 已授权原生 Codex 会话提交携带（1）预算内小尺寸光栅图与合法 UTF-8 文本，（2）超出内联预算的大尺寸合法光栅图，或（3）伪造扩展名的 SVG 或 HTML 主动载荷、跨会话、未转正、`cm-*` 或 `tz-*` 附件的回合
- **THEN** 场景（1）下发 `image` Data URL 与 `text` 项。场景（2）只读副本位于 `<data_dir>/runtime/staged-attachments/codex/`，经 `localImage` 下发，工作区和系统临时目录不产生副本。场景（3）的合法 UTF-8 主动文本仅可作为 `text` 下发，越权或非法附件在出站前拒绝，活跃连接保持健康

#### Scenario: 正常终态、取消与连续回合的副本隔离

- **WHEN** 连续运行两个带暂存附件的回合，分别收到正常与取消终态，第一回合的追加输入回执可能迟到或超时，旧回合终态也可能重复到达
- **THEN** 各回合副本 MUST 在自身宽限期内可用，到期后清理，重复处理已删除的副本安全。回执迟到或超时的副本仍按预期回合归属处理，旧终态不会开启下一回合的宽限计时

#### Scenario: 会话退出、有界回收与宿主持锁启动清扫

- **WHEN** 正在等待清理时遇会话停机或下行断连，部分暂存文件暂时或持续被占用，随后宿主持锁冷启动且另一实例仍有活跃附件
- **THEN** 退出 MUST 取消等待、等候已开始的清理并回收本会话目录。短暂占用解除后完成回收，持续占用的有界重试结束后留给启动清扫。启动仅处理本实例受控目录下的孤儿，原文件、永久 Blob 和其他实例的活跃副本保留
