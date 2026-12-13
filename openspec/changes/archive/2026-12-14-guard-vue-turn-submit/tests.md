# Tests

## 共用执行条件与真实边界

在仓库根目录执行 `npm --prefix clients run test:unit -- vue-prompts vue-management`，再执行 `npm --prefix clients run build:candidate` 和 `npm --prefix clients run test:e2e -- vue-prompts vue-context`。使用合成会话和可控桥接响应，按会话统计派发命令。浏览器使用独立上下文和测试服务端口，结束或失败时关闭上下文、订阅与受管服务。覆盖真实 Vue 候选、键盘事件和客户端操作层，宿主及流事件由夹具模拟，不接入真实驱动、用户数据或系统剪贴板。

## 需求关联

| 当前增量路径 | Requirement | Scenario | 用例 |
| --- | --- | --- | --- |
| proposal.md | Success Criteria | SC1 | VTSG-001 |
| proposal.md | Success Criteria | SC2 | VTSG-002、VTSG-003 |

## Cases

### VTSG-001 输入框停止组合键

- 用例级别：L6
- 操作步骤：在 Chromium 和 WebKit 的 Vue 普通会话中，先以 Enter 发送并在运行时排队。分别在有草稿、有选区时按 Ctrl+C。清空草稿与选区，在输入框逐次触发 Ctrl+C 叠加 Shift、Alt、Meta，以及 repeat 为真的 Ctrl+C。核对桥接命令，再单按 Ctrl+C，模拟仍在运行并点击停止。
- 预期结果：发送和排队各产生一次 session_prompt。所有反例均无 session_cancel。最后两次有效操作分别新增一次针对当前会话的 session_cancel，无转向命令。

### VTSG-002 摘要与显示代际错位

- 用例级别：L5
- 操作步骤：让在线可写会话的摘要先换代，保留旧显示代际。在空闲有稿、运行有稿且队列未满、运行空稿三种状态下直接调用普通提交，检查命令和草稿。同步显示后核对未自动派发，再主动提交。
- 预期结果：错位时 session_prompt 和 session_cancel 均为零，原稿保留。恢复本身无命令，主动确认后发送或排队仅产生一次 session_prompt，空稿停止仅产生一次 session_cancel。

### VTSG-003 文件列表等待期间提交失效

- 用例级别：L5
- 操作步骤：在会话 A 手打未缓存的 @ 文件路径并提交，暂扣文件列表响应。分别在响应前让摘要与显示一起换到新代际、切到 B、切到 B 再返回 A。放回列表，等待提交结束并回到 A，核对命令、草稿和等待状态，再以有效状态主动提交。
- 预期结果：旧操作不向任何会话发送或排队，不触发停止。A 保留原稿并解除等待，B 不受影响。恢复不自动重试，再次确认才向 A 发送一次。
