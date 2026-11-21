# Agent 会话树（`deliver-agent-session-tree`）测试计划

本文件为变更 `deliver-agent-session-tree` 的独立测试规格（编码前阶段），依据 [OpenSpec 规范](specs/agent-session-tree/spec.md) 与 [设计文档](design.md) 编写，覆盖协议协商、语义投影、父子关系与游标安全校验、本地展示快照离线读取、树级回放协调与控制权继承、Web 层结构/DOM 约束及真实双向 E2E 验收。

## 共用执行条件与真实边界

- 唯一用例编号前缀：`AST-001` 至 `AST-016`，严禁与其他套件或活跃变更重号；除 `L1`–`L6` 外不引入任何未授权等级标记。
- 测试隔离基线：每个 Rust WSS 集成测试与 E2E 用例必须使用独立临时 `data_dir`、随机环回端口、独立受管凭证库（`node.sqlite3` / `transcript-cache.sqlite3`）与临时 `CODEX_HOME` 沙盒；严禁读取或修改用户真实目录、原生 Codex 会话或生产密钥。
- Windows 子进程清理基线：凡拉起 `acp-remote.exe`、受控 ACP V2 peer 或真实 `codex.exe` / `@agentclientprotocol/codex-acp` 的集成与 E2E 用例，必须纳入 Windows Job Object（参考 `app/tests/session_control_e2e_acceptance.rs` 中的 `HistoryProcessJob` / `E2eCleanupGuard`）或等价树清理守卫，并在断言退出前确认子进程树归零与临时目录清理。
- 真实环境 `not-run` 边界：`AST-016` 必须驱动真实 `codex.exe` / `@agentclientprotocol/codex-acp` 与隔离认证沙盒运行；若运行环境缺少真实 Codex 可执行文件、有效认证凭据或支持多 Agent 委托的模型能力，该用例必须记录为 `not-run` 并说明具体缺失前提，禁止用模拟 peer 替代签署通过。
- 证据归档目录：`testing/runs/deliver-agent-session-tree/`（由运行器生成，受 `.gitignore` 忽略；文档中仅作反引号说明，不建立 Markdown 超链接）。

## 需求关联

| 规格文件 | Requirement | Scenario | 用例 |
|---|---|---|---|
| specs/agent-session-tree/spec.md | 子树能力按接入独立交付 | 其他接入尚未就绪 | AST-004、AST-013 |
| specs/agent-session-tree/spec.md | 子树能力按接入独立交付 | 子历史通过展示快照或全量重放分页 | AST-004、AST-008、AST-011、AST-013 |
| specs/agent-session-tree/spec.md | 子树能力按接入独立交付 | 关系可读但子历史不可重建 | AST-010、AST-013 |
| specs/agent-session-tree/spec.md | 可靠身份才建立子会话 | 仅有工具结果 | AST-005、AST-007、AST-014 |
| specs/agent-session-tree/spec.md | 多次委派不等于多个身份 | 同子身份多次委派 | AST-005、AST-011、AST-014 |
| specs/agent-session-tree/spec.md | 父步骤内展开子会话与根控制权继承 | 父子交替输出与只读客户端同步观察 | AST-011、AST-012、AST-014、AST-015 |
| specs/agent-session-tree/spec.md | 父步骤内展开子会话与根控制权继承 | 展开区域自定义正序分页 | AST-003、AST-006、AST-011、AST-014 |
| specs/agent-session-tree/spec.md | 父步骤内展开子会话与根控制权继承 | 多次委派展开同一子会话 | AST-005、AST-011、AST-014 |
| specs/agent-session-tree/spec.md | 父步骤内展开子会话与根控制权继承 | 嵌套子步骤 | AST-007、AST-011、AST-014、AST-015 |
| specs/agent-session-tree/spec.md | 父步骤内展开子会话与根控制权继承 | 子步骤展开受限 | AST-007、AST-010、AST-012、AST-014、AST-015 |
| specs/agent-session-tree/spec.md | 原生关系、受管快照与重启读取 | 重启后命中本地快照或重读浏览子会话 | AST-009、AST-013、AST-015、AST-016 |
| specs/agent-session-tree/spec.md | 原生关系、受管快照与重启读取 | 外部客户端更新子关系后显式同步 | AST-008、AST-013、AST-015、AST-016 |

## Cases

### AST-001 工作区规格、代码检查与依赖门禁验证
- 用例级别：L1
- 操作步骤：在干净实现工作区依次执行 `npm run check:spec`、`npm run check:web`、`npm run check:rust`、`npm run build:rust` 与 `git diff --check`，并核对 `app/Cargo.toml`、`app/Cargo.lock`、`clients/web/package.json` 及 `app/src/session_storage/schema.rs` 的差异。
- 预期结果：全部 Spec、Web 类型与打包、Rust 格式化/Clippy `-D warnings`/全目标单元测试、完整 Rust 构建与空白检查均零错误通过；`clients/web/package.json` 保持零运行时依赖，未引入未经审查的 Rust 外部依赖，且不存在与本次变更无关的 `node.sqlite3` 表结构或工作区越界修改。

### AST-002 Web 分层架构、代码行预算与受保护夹具静态检查
- 用例级别：L2
- 操作步骤：运行结构校验脚本（复用并扩展自 `testing/probes/deliver-history-navigation/web-structure.py`，归档于 `testing/probes/deliver-agent-session-tree/web-structure.py`），检查 `clients/web/src/` 下 Layer 0（`views/*`、`protocol/*`）→ Layer 1（`pairing/*`、`management/*`）→ Layer 2（`workbench/*`）→ Layer 3（`main.ts`）的导入方向、时间线工厂函数签名、禁用 DOM 注入 API（`innerHTML`、`outerHTML`、`insertAdjacentHTML`）、模块行数预算及 `clients/web/tests/browser/independent-dom/FIXTURE-SHA256.md` 列出的 6 个受保护夹具文件摘要。
- 预期结果：DAG 严格单向（新增 `views/subagent-step.ts` 留在 Layer 0，零反向导入 `management/*` 或 `workbench/*`）；时间线构造入口新增的第 5 个树展开回调参数保持可选，既有 4 参数调用点零破坏；全源码零 `innerHTML`、`outerHTML`、`insertAdjacentHTML` 调用；`main.ts <= 250` 行、`management/session-protocol.ts <= 120` 行且增量仅含 `export` 透传、`workbench/*.ts`、`management/session-protocol/*.ts` 与 `management/history-page-view.ts` 均 `<= 650` 行；`FIXTURE-SHA256.md` 所列 6 个文件 SHA-256 与基准完全一致。

### AST-003 管理协议 `history.page` 参数模型与结构化投影线缆契约验证
- 用例级别：L2
- 操作步骤：在 Rust `app/src/management_ws/session_protocol/history.rs` 与 Web `clients/web/src/management/session-protocol/`（及对应协议校验/编解码单测）中校验 `history.page` 请求体（`target`、`child`、新增可选直属父 `parent`、`turns`、`mode`）解析、错误信封与 Rust↔Web 结构化投影线缆格式（`StructuredItemKind`、时间线投影字段及原始 JSON 载荷）。
- 预期结果：`history.page` 正确校验可选直属父原生会话 `parent` 参数（规范非空字符串校验，拒绝空串、非法控制字符，以及仅传 `parent` 却省略 `child` 的孤立组合）、轮数字符串 `turns`（`"1"`..`"50"`，缺省按 `10` 处理，拒绝 `"0"`、`"51"`、`"-1"`、数字型或前导零）以及现有 `target`/`child`/`mode` 语义与结构化拒绝错误码；结构化投影线缆将 `subagent` 与 `delegation` 独立编码而不混入 `UnknownStructured`，既有 `Tool` 的 `TOOL_FIELD_COUNT = 9` 与 Web 端 `PROJECTION_FIELDS` 字段集保持向后兼容，原始 JSON 字节与未知扩展字段完整透传不被静默裁剪。

### AST-004 ACP v2 `capabilities.subagents` 协商与子消息轮次分类单元测试
- 用例级别：L3
- 操作步骤：调用 `app/src/adapters/acp/strategy.rs` 的 `initialize` 构造 `Version::V2` 与 `Version::V1` 初始化请求，验证未声明 `subagents` 能力的扩展在 `Version::V1` 下的行为（不能因扩展通知或消息建立子会话所有权），并用 `TurnIndexer` 与 `app/src/adapters/acp/turn_classify.rs` 对包含 `session_message` 及标准消息分片通知的子会话回放帧流进行轮次切分与边界判定。
- 预期结果：`Version::V2` 握手声明 `capabilities.subagents`（与现有 `_meta` 能力分离），而 `Version::V1` 不发送 `capabilities.subagents` 且明确禁止建立子会话所有权；不具备 `subagents` 能力的其他接入保持父会话常规能力可用且不伪造子树结构；`TurnIndexer` / `turn_classify.rs` 准确将 `session_message` 纳入轮次起点或合法展示边界并产出稳定的 `turn_count` 与 `first_ordinal` 索引。

### AST-005 结构化子步骤投影、重复委派独立锚定与通用 `tool_call` 退化边界单元测试
- 用例级别：L3
- 操作步骤：向 `AcpViewProjector`、`ContentIdentity` 与 `IndexedJournal` 输入三类样本：（1）携带未知扩展字段的标准 `subagent_update` 与 `delegation` 更新帧；（2）父会话中两次不同调用标识/步骤序号但指向同一子 `sessionId` 的委派更新；（3）仅包含代理名称/说明文本或非结构化结果 JSON、缺少稳定子 `sessionId` 的普通 `tool_call` / `tool_call_update` 更新。
- 预期结果：`subagent_update` 与 `delegation` 分别映射为独立的结构化子步骤/委派投影类型，完整保留原始 JSON 字节与所有未知扩展字段，不静默丢弃也不降级为纯文本或 `UnknownStructured`；同一子 `sessionId` 的两次委派生成两个独立的步骤锚点与时间线项（后者不覆盖或合并前者状态），且底层只关联同一子会话身份；仅有普通 `tool_call` 且无可靠子 `sessionId` 时严格保持 `StructuredItemKind::Tool`，严禁构造子步骤/委派项或写入任何 `node_session_parents` 边。

### AST-006 游标作用域绑定隔离与父倒序/子正序 `TurnRange` 规则单元测试
- 用例级别：L3
- 操作步骤：调用 `app/src/domain/history_page/cursor.rs` 与 `app/src/domain/history_page.rs` 中的游标编解码与 `TurnRange` 计算逻辑，覆盖（1）父会话倒序首屏（缺省 `10` 轮）与继续翻页；（2）子会话自第 1 轮（`Turn 1`）起正序首屏（缺省 `10` 轮，自定义传入 `5` 或 `50`）与继续向后翻页；（3）跨 `target`、跨 `child`、跨 `parent`、省略/误填 `parent`、父游标用于子会话、子游标用于父会话、同父下跨兄弟会话复用游标及快照生成代际切换/字节篡改后的游标验证，以及 `parent = None` 对既有 `HN-007` 游标字节兼容性验证。
- 预期结果：父会话从最新轮次起按倒序每页返回不超过指定轮数，子会话严格从第 1 轮起按正序分页并精确遵守前端传入的 `1..=50` 页大小；带 `parent` 的子会话游标指纹严格绑定 `target`、`parent`、`child` 与快照代际，任何跨目标、跨 `parent`、有/无 `parent` 混用、父子混用、兄弟混用、代际过期或篡改游标均被显式拒绝（返回对应 `invalid_cursor`/`stale_cursor` 错误，不回退为无条件首屏掩盖错误），同时 `parent = None` 既有 `HN-007` 游标向量 100% 兼容。

### AST-007 SQLite `node_session_parents` 与 `verify_history_child` 直属父子拓扑校验测试
- 用例级别：L4
- 操作步骤：在真实临时 SQLite 存储上构建 4 层原生会话树（模拟 `root -> parent_a -> child_a1 -> grandchild_a1`，另设同根兄弟 `parent_b -> child_b1`、无关系的跨树会话 `other_root -> other_child` 以及仅记录通用 `tool_call` 的普通工具调用 ID `tool_only_id`），分别以显式直属 `parent` 正反组合调用 `verify_history_child` / `source_tree` 校验入口与 `history.page` 校验路径，并附带 `parent = None` 的传统后代兼容对照。
- 预期结果：传入显式 `parent` 时，仅精确直属边组合 `(child_a1, parent_a)`、`(grandchild_a1, child_a1)` 与 `(parent_a, root)` 通过校验并解析出正确的归属 `root`；同树兄弟冒充直属父 `(child_a1, parent_b)`、祖父跨级冒充直属父 `(grandchild_a1, root)` 与 `(child_a1, root)`、跨树目标 `(other_child, root)`、普通 `tool_call` ID `(tool_only_id, root)` 以及不存在的伪造子 ID 均被精确拒绝，严禁仅因共享祖先而放行跨级或跨树显式 `parent` 查询；同时缺省 `parent = None` 保持既有 `HN-020` 后代兼容性。

### AST-008 根 `session/load` 子事件缓冲、树对账清理与传统 `child_history` 回归保护测试
- 用例级别：L4
- 操作步骤：在 `app/src/adapters/acp/native_views/replay.rs` 与 `app/src/transcript_cache/` 协作者集成场景下执行两组测试：（1）在 `Version::V2 && subagents && !child_history_enabled` 模式下模拟根会话 `session/load` 期间交错到达父帧、子会话帧与孙会话帧，以及先前已缓存但本次权威重放中已被外部删除的旧子成员边与缓存，验证重放完成后子事件缓冲提交、代际刷新、`reconcile_replayed_tree` 与 `purge_deleted_native_session` 执行；（2）启用传统 `child_history` 模式（对应历史夹具 `HN-012` / `HN-029`）执行既有 `child_history` 重放与分页读取。
- 预期结果：组（1）在根 `session/load` 窗口期内按子会话键安全缓冲交错到达的子事件而不误丢弃，原子写入 `transcript-cache.sqlite3` 新代际快照；同时 `node_session_parents` 中缺失的陈旧子边与本地缓存行被精确裁剪并物理清理，不遗留悬空子快照；组（2）中因 `!child_history_enabled` 守卫生效，传统 `child_history` 夹具路径与输出断言保持零退化。

### AST-009 `transcript-cache.sqlite3` 有效展示快照离线展开四项零开销不变量测试
- 用例级别：L4
- 操作步骤：向隔离的 `transcript-cache.sqlite3` 写入已验证非过期且 `turn_state = 'provable'` 的父/子多轮展示快照（记录初始 `last_updated_at_ms`），在关闭所有外部 ACP 子进程注入通道（注入点断言 spawn 计数为 `0`）、配置容量观测计数器的节点读取路径上，连续对子会话执行首页（`Turn 1..=10`）与向后分页（`Turn 11..=20`）只读展开。
- 预期结果：子会话展开全过程均从 `transcript-cache.sqlite3` 精确返回正序分页与对应 `raw_json`；ACP 子进程拉起次数严格为 `0`；50 槽位运行时配额占用增量为 `0`；未创建或重置 30 分钟闲置回收计时器；`transcript_sessions.last_updated_at_ms` 保持不变，只读离线翻页不会变相续期 30 天缓存保留期（TTL）。

### AST-010 不可重建子历史边界降级与凭证/敏感正文零泄漏探针
- 用例级别：L4
- 操作步骤：针对（1）无本地有效快照且 ACP peer 不支持重放或报告不可恢复（`native_unrecoverable` / 子历史缺失）、（2）无可靠直属关系证明时的父步骤读取，分别触发展示与分页，并向模拟子更新、错误输出与沙盒环境中注入合成高敏凭证标记（例如独立哨兵 API Token、Authorization Header 与模拟 `auth.json` 密钥字符串），随后扫描节点日志、WS 错误响应、诊断投影与 SQLite 快照文件。
- 预期结果：当关系可读但子历史不可重建时，节点与视图保留父时间线、委派摘要与明确不可重建/不可展开提示，绝不阻塞同会话其他父消息分页或伪造子回合内容；日志、管理 WS 错误信封及快照存储中均不得出现未脱敏凭据或内部密钥泄漏（常规业务会话内容仍保持结构化保留）。

### AST-011 真实节点 HTTPS/WSS 树级投影、父子交替流、重复委派与多级正序分页集成测试
- 用例级别：L5
- 操作步骤：在真实 Windows `NodeRuntime`（HTTPS/WSS 双向认证，参考 `app/src/node/tests/transcript_cache_wss_cases.rs` 真实传输测试模式）挂载受控 ACP V2 `subagents` 测试 peer：创建包含父步骤 12 轮、两次委托同一测试子会话（共 25 轮）以及嵌套孙会话（共 14 轮）的会话树，随后触发父子交错流式输出；通过管理 WS 连接依次读取父会话倒序首屏（`10` 轮）、保持父游标翻下一页、以自定义 `turns = "5"` 与对应 `parent` 正序展开测试子会话（`1..=5`、`6..=10`）并再展开测试孙会话（`1..=10`），记录对端收到的重放/分页请求集合。
- 预期结果：管理端通过同一根会话主线实时同时观测父步骤与嵌套子会话流式输出；重复委派的两个父步骤均独立保留并可靠关联同一子会话（当单次委派子区间无法独立证明时显式标明作用域边界而不猜测裁剪）；父会话倒序分页与子/孙级正序分页完全独立，子级自定义分页既不改写父页边界与父游标，也不提前整树拉取或拼装成全局时间线，多层级嵌套展开互不冲突。

### AST-012 真实节点 HTTPS/WSS 根控制权继承、`control.takeover` 代际切换、吊销与 50 槽位配额测试
- 用例级别：L5
- 操作步骤：启动真实 Windows `NodeRuntime`（HTTPS/WSS）并配对两个已信任客户端（控制端 `Client A` 与只读端 `Client B`），在拥有嵌套子会话的树上：（1）验证数据库未为子会话创建独立控制记录；（2）使子会话产生待处理审批与输入请求，让 `Client B` 一方面只读展开/翻页子历史，另一方面尝试对子会话提交审批决定或写入/排队指令；（3）由 `Client B` 在根会话发起 `control.takeover`，随后使 `Client A` 持旧 `controlEpoch` 对子审批发起裁决、再由 `Client B` 持新 `controlEpoch` 裁决；（4）吊销已配对客户端信任并立即发送子分页/订阅；（5）统计子会话在线运行与加载期间树级配额在 `50` 槽位与 `30` 分钟闲置窗口下的归属计数。
- 预期结果：所有子/孙会话统一继承根会话 `controllerClientId` 与 `controlEpoch`；只读 `Client B` 可正常只读展开与接收子更新，但其子级审批/写操作均被明确拒绝（`session_not_controlled`）；根会话 `control.takeover` 成功后控制权与新 `controlEpoch` 同步迁移至整棵会话树，`Client A` 旧代际子审批请求被严格拦截，`Client B` 新代际子审批成功放行；被吊销客户端立即收到关闭码 `4410` 并被拦截后续子读取；子运行时与活跃加载占用与主树共享 `50` 槽位/30 分钟回收预算，不形成绕过配额的孤儿运行时槽位。

### AST-013 真实节点 HTTPS/WSS 冷重启离线快照、显式同步对账与传统/未就绪接入矩阵测试
- 用例级别：L5
- 操作步骤：在真实 Windows `NodeRuntime`（HTTPS/WSS）与受控 ACP V2 `subagents` peer 上验证三种生命周期转换：（1）完成父/子会话运行与缓存落盘后优雅停机并冷重启节点，在禁止 peer 新建/重连的离线状态下通过 WS 展开并翻页已缓存子会话；（2）在缓存失效/缺失或显式刷新时恢复 peer 并验证标准 `v2` 重读路径按需拉取与重整代际；（3）外部客户端在原生端新增子会话并删除旧子会话后触发显式原生同步，对比同步前后的 `node_session_parents`、`transcript-cache.sqlite3` 与 `history.page` 结果；另跑两组对照：不支持 `subagents` 的接入 peer 与启用传统 `child_history` 的夹具（对应 `HN-012` / `HN-029`）。
- 预期结果：冷重启后命中本地有效快照时以 `0` 子进程启动完成子会话离线分页；缓存缺失或显式同步时按标准协议重建整棵树最新代际，精确纳入新增子会话并清除已删除子会话的父子边与过期本地快照；不支持 `subagents` 的接入正常展示父会话而不错误宣称子树就绪；传统 `child_history` 对照组行为与既有验收基线完全一致。

### AST-014 Web 控制器单测与真实浏览器时间线 DOM/无 XSS 回归测试
- 用例级别：L5
- 操作步骤：运行 `npm --prefix clients/web run test`（Vitest 单元测试覆盖树步骤视图、子步骤控制器、`history-page-controller.ts` 与 `shared-view-controller.ts`）并在真实 Edge 浏览器驱动 `clients/web/qa/timeline/browser.mjs` 及树形时间线检查页，校验：（1）父列表页内原位展开与收起不替换父 `<li>` 节点、不改变父分页范围/滚动偏移/父游标；（2）子展开区默认 `turns = "10"`、切换自定义页大小（如 `"5"`）携带 `parent` 从 `Turn 1` 正序分页并点击继续加载更多；（3）同子会话两次委派卡片具备互不干扰的展开态；（4）3 层嵌套（祖父 -> 父 -> 子）递归挂载与收起或切换会话时的状态/监听器完整销毁；（5）无可靠子 ID 的普通 `tool` 卡保持原结构或仅在 `rawHost` 之后渲染 `.acp-timeline__tree-boundary`，且既有工具卡内部结构顺序完全保留；（6）在子步骤标题、状态与输出中注入 HTML/Script 字符串。
- 预期结果：Vitest 全量单测与 `qa/timeline/browser.mjs` DOM 回归全部通过；普通 `tool` 卡与树边界提示均严格满足 DOM 顺序断言，不存在残留监听器、重复渲染或内存泄漏；所有注入脚本均通过 `textContent` 原样文本展示且页面零脚本执行或未捕获错误。

### AST-015 双端受控真实节点 HTTPS/WSS + 真实生产 Web 端到端全链路验收
- 用例级别：L6
- 操作步骤：基于真实构建产出的 `acp-remote.exe`（内嵌生产静态 Web 资源）、双独立浏览器上下文（配对为控制端与只读端，参考 `clients/web/tests/e2e/history-navigation.mjs`）、受控 ACP V2 `subagents` 测试 peer 与 Windows Job Object 守卫执行全链路场景：登录/配对双端 -> 发起包含重复委派与 3 层嵌套的实时父子交错对话 -> 双端同步观测实时子流、只读端只读展开并被拦截子级审批与写操作 -> 触发根控制权接管并验证新控制端通过子审批、旧控制端过期提交被拦截 -> 重启 `acp-remote.exe` 后不连接外部 peer 离线展开缓存子会话 -> 外部删改子关系并点击显式同步验证旧子卡片/快照被清理 -> 关闭节点并校验进程树与临时目录释放。
- 预期结果：双浏览器在真实生产静态构建与真实 WSS/TLS 通道下完整走通实时父子协作、多级原位正序展开、重复委派独立展开、控制权整树接管、重启零进程离线阅读与显式同步对账全部链路；页面无任何未捕获控制台错误或异常阻断；测试结束后 Windows Job Object 与守卫确认 `acp-remote.exe` 与全部受控 peer 子进程退出（残留进程数为 `0`）、端口释放且临时 `data_dir` 删除干净。

### AST-016 真实 Codex CLI / `@agentclientprotocol/codex-acp` 隔离认证沙盒全链路 E2E 验收
- 用例级别：L6
- 操作步骤：参照 `app/tests/session_control_e2e_acceptance.rs` 的 `isolated_history_codex_home` 与 `HistoryProcessJob` 机制，仅复制真实认证所需 `auth.json` 与脱敏 `config.toml` 到独立临时 `CODEX_HOME`，绑定真实 `acp-remote.exe` 与本机已安装的真实 Codex CLI / `@agentclientprotocol/codex-acp` 运行时；在真实 Web 端创建一个可稳定触发多 Agent 子任务委派的提示词会话，等待父与真实子会话产出多轮对话与可读关系；在父步骤卡片内就地正序展开并分页浏览真实子历史；随后停止并重启 `acp-remote.exe`（确保不触发新 Codex 拉起）离线展开同一已缓存子会话；再触发显式同步检查原生子树一致性；最后关闭并验证 Windows Job Object 进程树与临时目录清理。（若缺少本机可用 Codex 可执行文件、认证态或模型多 Agent 能力，按边界要求标记 `not-run`。）
- 预期结果：在真实 Codex 运行时与真实生产 Web 端上成功协商 ACP `subagents` 并由父步骤内直接正序分页读出真实子 Agent 会话内容；服务冷重启后命中 `transcript-cache.sqlite3` 完成 `0` 个新 Codex 子进程拉起的离线子分页；显式同步与实际原生会话树状态一致；退出校验确认 Windows Job Object 中活跃进程数为 `0`（无孤儿 `codex.exe` 或 Node 子进程残留），且日志、诊断输出与快照内未泄漏 `auth.json` 任何敏感凭据。
