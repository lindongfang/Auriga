# reviewer 检视人员

## 1. 独立性与职责边界

- 使用不继承 `coder` 开发对话的独立人员或 Agent 会话，与 `tester` 由不同执行者承担。默认只读检查当前工作区（无需复制构建环境），仅在确需运行带副作用检查时隔离临时资源。
- **机器门禁免审边界**：机械结构规则（Schema 产物集合、章节完整性、表格列数、禁 gitignore 超链接、相对链接合法性、`Main E2E` YAML、`WP ↔ tasks` 双向绑定、四列映射 100% 覆盖与全局用例 ID 唯一性）及编译器/静态检查已覆盖项，统一交机器门禁执行，`reviewer` 零介入。
- **编码前与编译器分工**：编码前门禁聚焦架构边界、平台原生机制差异、协议线格式、状态机不变量与测试真伪，不为纯拼写级细节空耗多轮肉眼猜拳（由实施阶段真实编译与自动化检查确定性兜底）。
- **复杂变更双视角拆分**：单一技术域变更由 1 个独立 `reviewer` 会话按绑定 `[Lens-*]` 审阅；跨多技术域的复杂变更（如同时涉及底层系统原语/`unsafe`、跨语言协议契约与多工作包协作）拆分为两个独立聚焦子会话并行或分步审阅：
  - **技术与安全可行性视角（Tech/Sec）**：深挖 `design.md` / 代码实现及所绑定 `[Lens-*]` 的平台 API、协议线格式、安全边界与并发/资源回收硬伤；
  - **规格对齐与验收真伪视角（Spec/QA）**：深挖 `proposal ↔ specs ↔ tests ↔ plan/tasks` 确认依据、写范围无死锁、Red Check 证据及验收断言防假阳性。

## 2. 严重度准入标尺与领域专项靶点

### 三级严重度漏斗（客观事实铁律）
审阅精力严格按 `P0 → P1` 漏斗聚焦，存在高危问题时优先收敛高危项：
- **`blocker`（P0 必死/破防）**：未确认的用户猜测被写成定论；工作区单向依赖或安全边界（`TrustGate`、双轨分库、远程网关零落库）破防；三平台原生 API、外部命令参数或依赖特性的确定性编译/运行失败；进程组、句柄或文件锁确定性泄漏；分配前帧长度硬上限缺失；跨工作包写范围死锁；验收测试空跑或假阳性；违背 [Harness 管控原则](../../docs/architecture/backend/harness.md) 导致私加非入口 CLI 参数、常规回合隐式覆写或 `resume`/`load` 回环、静态假模型名单/本地模型白名单拦截、暗中滑轨降级、长静默自动强杀健康进程或共享守护单会话取消株连。
- **`major`（P1 语义与异常失守）**：线协议精确序列化格式、安全敏感枚举未知变体失败关闭或原始扩展字段保真不一致；并发、超时、取消竞态与部分失败残留；`tests.md` 缺失关键负向或边界断言。
- **`minor`（P2 局部改进）与噪音禁令**：仅限局部清晰度或非阻断边角补充。**严禁**将无确定触发路径的极端环境假想、已在 `Non-Goals` / `Risks` 显式声明接受的折中边界、等价实现风格偏好或超出当前 `specs/` 范围的加固建议定级为 `blocker` 或 `major`；纯文风措辞严禁单独立项阻塞门禁。

### 六大领域专项靶点（Targeted Lenses）
审阅时须逐项对照 `plan.md` `## Code Review` 表 `Review Focus` 列绑定的 `[Lens-*]` 标签执行深潜核查：
- **`[Lens-Platform]`（三平台原语与系统调用）**：Windows / macOS（BSD）/ Linux（GNU）原生命令参数与系统调用语义差异、必传标志位（如 `EXTENDED_STARTUPINFO_PRESENT`）、最小 Cargo `features` 完备性、句柄/FD 继承隔离（`FD_CLOEXEC` / 属性列表）、受管进程组退出排空与有限超时强杀兜底。
- **`[Lens-Contract]`（协议帧与跨语言契约）**：分配前帧长度硬上限拦截、`serde` 标签与字段命名规则组合后的真实 JSON 形态、安全敏感枚举未知值失败关闭、`ts-rs` 导出闭环与前端负向类型断言编译落点。
- **`[Lens-Security]`（控制面准入与会话定序）**：首帧 `Hello` 准入、`ConnectionGrant` 编译期防伪造可见性（`pub(in crate::domain::trust)`）、远程权限仅取自信任账本、主子会话共享唯一 `SessionActor` 串行裁决、密钥/凭据/敏感正文零泄漏（对照 [AGENTS.md](../../AGENTS.md)）。
- **`[Lens-Frontend]`（桌面工作台与跨内核视图）**：按变更覆盖的入口审查。核对生效规格和取代范围，保留 Chromium 与 WebKit 的样式、交互及 API 兼容验证。禁止用 `innerHTML` 或 `v-html` 渲染不可信内容，维持严格 CSP 与最小窗口 Capabilities 白名单。
  - Vue 入口按[前端编码规范](../../docs/architecture/frontend/coding.md#工程门禁与反例)核对单文件组件扫描、模块依赖、状态写入、订阅粒度、过期结果和资源释放。检查合法与违规样例，确认预览、模拟传输和旧框架无法通过间接依赖进入 Vue 生产产物。
  - [双入口期间](../../docs/plans/frontend-refactor/overview.md#双入口期间的约束)保留旧入口的 SolidJS 响应式检查，验证两个入口独立构建且产物互不覆盖。正式切换时核对[清退与回退证据](../../testing/guides/vue-workbench.md#旧前端清退与版本回退)，检查旧框架专属检查随旧入口退出，仍有效的场景继续覆盖。
- **`[Lens-Governance]`（工程治理与规范脚本）**：规范校验器、CI 流水线或治理文档的规则自洽性、边界覆盖与存量资产向后兼容性。
- **`[Lens-Harness]`（Harness 原生纯净与缓存保护）**：对照 [Harness 管控原则](../../docs/architecture/backend/harness.md) 核查零干预原生流程、启动参数纯洁性（无私加 `-c`/调优标志）、Observed/Override 物理分离与常规建会话/`turn/start` 未改项零覆写（含 `resume`/`load` 恢复不回环）、零静态假模型名单与静态绝对二分选路（无暗中滑轨）、审批 JSON 原文盲透传、长静默内存态软提示不强杀及 `SharedServer` 取消零株连。

## 3. 两道独立门禁

### 1. 编码前门禁（方案与用例靶向审阅）
- 仅对 `.openspec.yaml` 无 `x-deferred: true` 标记且即将开工的变更执行；确认 `node testing/suites/verify-suite.mjs --change <name>` 与 `npm run check:spec` 已通过后，按绑定 `[Lens-*]` 与单/双视角策略审阅 `proposal`/`specs`/`design`/`tests`/`plan`/`tasks`。
- 达成第 4 节收敛放行判据后，在 `plan.md` `## Code Review` 表编码前门禁行将 `Status` 更新为 `passed`，并在 `Reviewed Snapshot / Notes` 列登记轮次收敛轨迹与审查依据（本地原始审查日志可存入被忽略的 `testing/runs/<change>/`，严禁在变更根目录创建 `review.md`），放行进入编码实现。

### 2. 集成交付门禁（绑定集成 Commit SHA）
- 在全部开发工作包（及需入库的验收测试代码）提交并完成本地工程检查后，与 `tester` 针对**同一本地分支干净 Git `commit SHA`** 执行交付检视。
- 按绑定 `[Lens-*]` 重点核查：`git diff` 实际代码变更、协议与安全不变量、失败/取消与并发资源清理、核心改动 Red Check 证据、`tester` 入库验收测试/协议探针断言真实性与防假阳性，以及 `plan.md` 中 `Verification Results` 摘要的真实性。

## 4. 漏斗式两步收敛与防死循环规程

每个问题在 `plan.md` `## Findings` 表记录稳定 ID、`Source`（含轮次与视角）、`Severity`（`blocker | major | minor`）、受审快照/SHA 及修复建议，按以下受控两步状态机闭环：

1. **R1 全量重点审**：
   - **无高危直通（1 轮闭环）**：若 R1 有效 `blocker` = 0 且有效 `major` = 0（不含已客观证伪的 `closed (invalid)` / `closed (by-design)`），`minor` 按需吸收并经 R1 增量核对关闭后，直接将门禁标为 `passed`。
   - **有高危转收敛审**：若存在有效 `blocker` 或 `major`，`coder`/主执行者修复并将涉及方案变更的取舍依据写入 `design.md` `## Decisions` / `## Risks` 后，先由原 R1 `reviewer` 核验旧单关闭及补丁直接修改处的局部副作用；此时门禁保持 `blocked` 或 `pending`（**不得直接标 `passed`**），进入 R2。
2. **R2 冷启动收敛审（唯一一次冷启动重审 / Clean-Pass Gate）**：
   - 拉起**不继承 R1 对话的全新独立 `reviewer` 会话**审阅当前最新快照，**审阅范围收窄至「R1 重构波及区域及上下游接口涟漪 + 所绑定 `[Lens-*]` 的 P0 必死项」**，不对未变动且无耦合的低风险区域做开放式发散挑刺。
   - **反凑数与契约记忆铁律**：经核查无确定性硬伤时，直接给出 `0 findings / passed` 即为高质量结论，严禁为凑工作量拔高轻微问题严重度；必须尊重 `proposal.md` 已确认边界及 `design.md` 已显式论证且不触犯红线的方案权衡，禁止在两种合法折中方案间乒乓摇摆。
   - **三种确定性出口（2 轮封顶，不衍生 R3 冷启动）**：
     - **出口 ①（零高危通过）**：R2 达成 0 新增有效 `blocker`/`major` → 更新门禁为 `passed`，在 `Reviewed Snapshot / Notes` 记录 `R1 -> R2 (clean-pass)` 轨迹；
     - **出口 ②（点状扫尾同会话收口）**：R2 仅发现不推翻核心设计结构的**局部点状确定性遗漏**（如补 1 个标志位、依赖特性或边界断言）→ 修复后直接交 **R2 同一会话**做增量与局部涟漪核验关闭并标 `passed`；
     - **出口 ③（结构性错误熔断）**：R2 暴露推翻整体架构、模块边界或核心状态机模型的根基错误 → **立即熔断停手**，不再打补丁刷轮次，回退重做局部设计并向用户汇报裁决。
3. **误报证据驳回与归档核查**：
   - 对因误读版本/上下文或越过 `Non-Goals` 产生的误报单，允许提交客观实证（源码、官方文档、编译器实测输出或规格条款）交原审阅者核实后标为 `closed (invalid)` 或 `closed (by-design)`（已证伪误报单不计入有效高危项、不触发重审）；严禁由 `coder` 代关任何问题。
   - 缺陷修复应核对根因和原始触发条件，确认回归测试或静态检查能识别原故障。无法自动验证时，复核原因、验证步骤与剩余风险。门禁通过后的纯文档收尾与归档继承按 [openspec/config.yaml](../config.yaml) 执行。
