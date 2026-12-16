# 桌面前端架构

本文定义 Vue 3 工作台的目标架构，相关决策见 [ADR-0033 至 ADR-0036 及 ADR-0047、0048](../decisions.md)。产品行为以[工作台规格](../../../openspec/specs/desktop-workbench/spec.md)及活动变更增量规格为准。

[编码规范](coding.md)约束实现与工程检查，[设计系统](design-system.md)维护控件与样式，[验证指南](../../../testing/guides/vue-workbench.md)提供复测方法。系统拓扑见[总体架构](../overview.md)，依赖引入遵循[准入规则](../dependencies.md)。

状态写入、异步并发、缓存和订阅规则见[状态管理与数据流](state.md)。

**整合期的适用范围**　[旧入口](../../../clients/apps/desktop/index.html)继续交付 SolidJS 工作台。[Vue 候选](../../../clients/apps/desktop/vue/index.html)与独立预览按[双入口约束](../../plans/frontend-refactor/overview.md#双入口期间的约束)分别构建。本文的目标目录和接口示例用于说明职责。核对当前代码时看下文的候选装配位置，切换条件仍按[清退验收](../../plans/frontend-refactor/overview.md#旧前端清退验收)执行。

## 1. 技术选型

| 范围 | 选择 | 依据及取舍 |
|---|---|---|
| 视图 | 已选 Vue 3，使用单文件组件、Composition API 和 `<script setup lang="ts">` | 模板便于逐区对照 HTML 原型，组合式函数便于提取交互逻辑。组件测试覆盖响应式更新与销毁 |
| 桌面与工程 | 延续 Tauri v2、严格 TypeScript、Vite、Vitest、Playwright | 保留宿主隔离和双内核检查。配套 Vue 类型检查、模板检查及构建插件 |
| 状态 | Pinia 管理跨视图低频状态，高频时间线单独管理 | 避免将全部历史消息放入深层响应式对象。按窗口隔离订阅与释放 |
| 组件与样式 | 语义 CSS、设计变量、Reka UI、WorkbenchIcon | 复用键盘与焦点行为，自行控制外观。浮层由 Shell 统一调度，控件处理局部键盘行为 |
| 列表 | 增量索引与窗口化渲染 | 处理动态行高和历史前插，保留阅读锚点和选区 |
| 导航 | 采用工作台内部位置模型 | 当前主流程需要记录面板来源、宽度与焦点。出现独立 URL 或深链接需求时再评估路由库 |

## 2. 两包边界与目录

[协议客户端](../../../clients/packages/contract-client/src/index.ts)继续提供 Rust 生成的类型、握手、连接恢复、多节点协调和时间线投影，保持零 DOM、零 Vue、零 Tauri 依赖。桌面工作台以 Vue 3 为唯一目标视图运行时，生产窗口只装配一套应用、协议客户端与生命周期管理。预览可以替换传输端口，生产入口不能通过运行时开关加载其他视图框架或模拟实现。

[Desktop 工作台](../../../clients/apps/desktop/) 与 [Tauri 壳](../../../clients/apps/desktop/src-tauri/) 共用应用根目录。原生壳保持独立 Rust 包，使用相邻的 `dist/web` 构建产物。下列两包指前端工作区的工作台和协议客户端，原生壳仍由 Cargo 构建。

工作台负责视图、用户操作和窗口内状态。原生壳负责窗口权限、系统通知、文件选择、附件代理和本机节点拉起。通用连接逻辑按[客户端访问边界](../backend/overview.md#客户端访问边界)复用。界面可汇总多节点信息，远程业务数据只驻留内存。

下列目录描述目标 `clients/apps/desktop/src/`，不增加前端工作区包。

```text
main.ts                       创建应用并启动
App.vue                       装配工作台、浮层和通知
app/                          bootstrap、providers、lifecycle、错误处理
  runtime/                    绑定通信事件与模型，协调窗口资源回收
shell/
  layout/  navigation/        五区布局、当前节点与会话键、返回记录
  overlays/  notifications/   浮层栈、焦点、窗口内通知
  window/  shortcuts/         窗口控件与快捷键分发
features/
  sidebar/                    会话树、状态筛选与归档导航
  session/                    新建、重命名、派生、恢复与删除对话框
  conversation/
    composer/                 输入、引用、附件与排队交互
  timeline/                   主子会话共用的消息、工具、审批与提问卡
  stage/
    files/  code-review/      文件树、源码与差异审阅
    plan/  subagents/  raw-inspector/
  settings/
    workbench/  environment/  remote/  system/
  command-center/  usage/
actions/
  session/  turn/  approval/  attachment/
  workspace/  node/  settings/
models/
  nodes/  sessions/  timeline/  workspace/
  permissions/  capabilities/  drafts/  attachments/  preferences/
backend/
  index.ts  client.ts         公共入口与窗口级客户端工厂
  api/                        会话、回合、审批、历史等受限接口
  events/                     类型化快照、增量与连接事件
  runtime/                    连接、订阅和通信资源管理
  transport/                  Tauri 通道与 Blob 旁路适配
services/
  platform/                   本地窗口、对话框与通知
ui/
  primitives/  overlays/  feedback/  content/  icons/  styles/
shared/                       无业务含义的纯函数和基础类型
dev/                          预览入口、模拟传输和固定数据
```

目录表示职责归属。简单操作可用单个 TypeScript 文件实现。仅在测量表明主线程计算影响交互时，在对应功能内引入 Worker，由使用方负责取消、忽略过期结果和关闭。

整合期源码在 [`vue/`](../../../clients/apps/desktop/vue/)。[代码与差异处理](../../../clients/apps/desktop/code/)和 [Markdown 解析](../../../clients/apps/desktop/markdown/)是同一工作台包内的无框架代码。当前文件与目标分工的对应关系如下。

| 职责 | 候选装配位置 |
|---|---|
| 窗口与连接 | [main.ts](../../../clients/apps/desktop/vue/main.ts) 创建 Vue 和 Pinia。[App.vue](../../../clients/apps/desktop/vue/App.vue) 为本窗装配目录、操作和关窗守护。[目录运行时](../../../clients/apps/desktop/vue/app/runtime/directory.ts) 把目录模型的事件接收函数交给通信层 |
| 宿主与协议 | [desktop.ts](../../../clients/apps/desktop/vue/backend/desktop.ts) 封装 Tauri 调用与事件。[directory.ts](../../../clients/apps/desktop/vue/backend/directory.ts) 管理连接和监听，按节点及连接实例提供[受限接口](../../../clients/apps/desktop/vue/backend/api/index.ts)。[blob.ts](../../../clients/apps/desktop/vue/backend/blob.ts) 处理资源旁路 |
| 工作台与协作 | [SessionWorkspace](../../../clients/apps/desktop/vue/shell/SessionWorkspace.vue) 组合五区、输入坞和协作入口，[WorkbenchLayout](../../../clients/apps/desktop/vue/shell/layout/WorkbenchLayout.vue) 接收尺寸和插槽。[SessionStage](../../../clients/apps/desktop/vue/features/stage/SessionStage.vue) 组织文件、审阅、任务、子代理及检查器。[SettingsCenter](../../../clients/apps/desktop/vue/features/settings/SettingsCenter.vue) 组织设置页 |

### 2.1 依赖方向

下表约束项目内部的源码导入。装配层通过接口注入运行时实例。功能模块之间只经公开入口引用，禁止循环依赖和全局业务事件总线。

| 导入方 | 允许依赖 | 边界 |
|---|---|---|
| `app` 装配入口 | 生产模块 | 创建模型、运行时和适配器，注入操作接口。生产入口不导入 `dev` |
| `app/runtime` | `backend`、`models`、`shared` | 绑定事件与模型写入入口，协调启停，不构造协议命令或决定业务动作 |
| `shell` | `features`、`models` 只读接口、`ui`、`shared` | 管理窗口位置和交互。快捷键调用注入的操作接口，不裁决业务 |
| `features` | `actions`、`models`、`ui`、`shared`、明确复用的功能 | 视图读取状态并触发操作，禁止直接访问 `backend`、协议传输或 Tauri |
| `actions` | `models`、`backend` 和 `services` 的受限接口、`shared` | 普通 TypeScript 函数协调业务流程，不持有长期业务状态，不引用视图、原始传输端口或具体适配器 |
| `models` | `contract-client` 的数据类型与无通信副作用的投影、`shared` | 收口状态写入、派生数据与规则。纯规则不依赖 Vue，响应式适配可使用 Vue 和获准的状态库。禁止主动通信或反向调用操作层 |
| `backend` | `contract-client`、`shared`、获准的宿主通信 API | 普通 TypeScript 实现，不依赖 Vue、Pinia、视图、模型或操作层 |
| `services` | `shared`、获准的本地平台 API | 只提供本地系统能力，不读写长期偏好或执行 Auriga 业务通信 |
| `ui` | `shared`、Vue、获准的 UI 依赖 | 只通过属性、事件和插槽交互，不读取业务模型 |
| `shared` | 无业务依赖 | 不放会话键、权限判断或协议副本 |
| `dev` | 预览所需的公开入口与模拟端口 | 仅独立预览入口可装配模拟传输，生产模块不得反向导入 |

菜单展开、局部搜索、拖拽等交互由组件或 Shell 直接处理，无需创建转发操作。

### 2.2 运行时与协议投影

每个窗口由 `app` 创建一套模型、操作和通信实例。`app/runtime` 先绑定事件接收函数，再启动通信，按节点和会话将快照、增量及连接状态交给受限的模型写入入口。`backend` 不持有模型引用。

`backend/runtime` 持有连接与协议订阅句柄，复用[多节点协调器](../../../clients/packages/contract-client/src/multinode.ts)和[恢复状态机](../../../clients/packages/contract-client/src/recovery.ts)。视图切换只替换模型的视图订阅，不能取消后台会话订阅或其他调用方仍在等待的共享探测。

[时间线模型](../../../clients/apps/desktop/vue/models/timeline.ts) 为每个节点上的根会话持有一个 [TimelineIndex](../../../clients/packages/contract-client/src/timeline-index.ts)。索引在协议客户端内复用[时间线投影](../../../clients/packages/contract-client/src/timeline.ts)的合并、排序和待决聚合。候选的[跟随操作](../../../clients/apps/desktop/vue/actions/streams.ts)持有受限订阅句柄，协调[历史提交与恢复](state.md#展示历史的连续恢复)。[阅读窗口](../../../clients/apps/desktop/vue/features/timeline/window.ts)只订阅投影变化。禁止在 Vue 中重复实现定序、恢复和审批计数规则。

`app/runtime` 协调关闭顺序。关窗守护允许关闭后，先停止接收新操作，取消临时读取、定时器和监听，再由 `backend` 取消协议订阅并在连接可用期间处理仍归本窗口的资源，最后关闭传输、解除事件绑定并销毁运行时。释放操作应可重复调用，窗口关闭不得误停宿主托管的执行任务。

候选页面收到 `pagehide` 且浏览器不保留页面缓存时卸载应用，根组件依次释放窗口操作、跟随和目录资源。每次装载使用独立的订阅标识前缀，隔离迟到的订阅事件。真实壳刷新时旧订阅能否及时清理，仍须按[窗口和连接专项](../../../openspec/changes/integrate-vue-workbench/tests.md)中的 IVS-010 与 IVW-018 复核。

### 2.3 模型读写权限

允许导入模型并不授予写权限。模型公共入口只暴露查询、只读订阅和公开类型。可变 Store、集合和写入函数留在模块内，由装配层按调用方提供受限接口。查询结果不能通过嵌套对象或数组反向改写状态。

| 调用方 | 读取业务模型 | 允许的写入入口 | 业务操作 |
|---|---|---|---|
| `app/runtime` | 按订阅范围 | 协议快照、事件与连接状态入口 | 不发起用户操作 |
| `shell` | 只读 | 无，窗口状态另管 | 通过注入接口 |
| `features` | 只读 | 明确授权的编辑接口，如按会话键更新草稿 | 调用所需操作 |
| `actions` | 按操作范围 | 模型公开的受控方法，不能代替宿主确认结果 | 按需组合 |
| `backend`、`services`、`ui` | 无 | 无 | 无 |

### 2.4 跨模块通信

| 场景 | 通信方式 | 示例 |
|---|---|---|
| 父子组件 | 属性、事件、插槽 | 输入区向容器报告提交意图 |
| 跨区定位 | Shell 注入的导航接口 | 打开文件、定位审批卡、从命令中心打开设置、返回上个会话 |
| 跨功能操作 | Actions | 引用文件选区、归档会话、回答提问 |
| 共享事实 | Models 只读查询和订阅 | 侧栏、提醒条与子代理读取同一待决投影 |

使用方只声明所需接口，例如时间线仅接收打开文件和定位条目的能力。由上层提供实现，避免反向导入 Shell 或注入整个工作台对象。

### 2.5 后端通信统一入口

Vue 工作台生产代码中，只有 `backend` 可以直接建立协议连接、执行原始命令、管理协议订阅或访问宿主资源传输通道。其他模块按第 2.1 节复用数据类型与投影，不得取得可执行通信的端口。

- **装配**　`backend/index.ts` 公开工厂和受限接口。仅装配层创建实例并持有完整生命周期控制权。禁止全局单例、导入时连接及向组件注入完整客户端。
- **命令**　`actions` 只接收所需的领域方法，例如发送和取消。按已批准的协议能力逐步建立接口，不公开通用 `sendCommand`。发送目标由操作发起时固定，`backend/api` 使用该目标调用多节点协调器，禁止从当前视图重新选取节点。执行或排队由宿主裁决。
- **事件**　`backend/events` 保留来源、协议代际和结构化内容，按协议区分快照、增量、关闭与错误。事件绑定由第 2.2 节的装配层负责。不得另建恢复、定序或审批聚合算法。
- **平台**　`backend` 内部复用 [SessionTransportPort 与 HostPlatformPort](../../../clients/packages/contract-client/src/index.ts)。按用途拆分混合平台能力，Blob 地址解析、分段读取和临时附件传输归 `backend/transport`，本地目录选择与系统通知归 `services`。宿主工作区查询和宿主配置走领域接口。远程资源仍由桌面 Rust 侧代理，遵守[客户端协议](../protocol.md)。

### 2.6 接口与依赖注入示例

下图只画主要源码依赖，完整允许范围以第 2.1 节为准。箭头从导入方指向被导入方，运行时事件通过回调传递。

```mermaid
flowchart TD
  App[app 装配] --> Shell[shell]
  App --> Runtime[app/runtime]
  App --> Actions[actions]
  Shell --> Features[features]
  Shell -->|只读| Models[models]
  Features --> UI[ui]
  Features --> Actions
  Features --> Models
  Actions --> Models
  Actions --> Backend[backend 受限入口]
  Actions --> Services[services]
  Runtime --> Backend
  Runtime -->|受限写入| Models
  Backend --> Contract[contract-client]
  Backend --> Transport[backend/transport]
  Models --> Pure[contract-client 类型和纯投影]
  Services --> Platform[本地平台能力]
```

以输入区为例。以下是客户端内部接口示意，省略领域类型定义。操作类型归 `actions/turn`，查询类型归模型公开入口。查询按复合键读取并追踪对应的响应式依赖，普通函数返回的静态快照须先由模型适配层绑定订阅。

```ts
interface ComposerActions {
  submit(intent: SubmitIntent): Promise<SubmitResult>;
  cancel(target: SessionKey): Promise<void>;
}
interface ComposerQueries {
  draftText(target: SessionKey): string;
  canSubmit(target: SessionKey): boolean;
}

// 输入区 Vue 适配层，键通过功能公开入口供 app 装配
const actionsKey: InjectionKey<ComposerActions> = Symbol("composer.actions");
const queriesKey: InjectionKey<ComposerQueries> = Symbol("composer.queries");

// app 在窗口根组件 setup 中提供已绑定本窗口的窄接口
provide(actionsKey, turnActions);
provide(queriesKey, composerQueries);

// 输入区组件 setup 中只读取当前目标
const actions = inject(actionsKey);
const queries = inject(queriesKey);
if (!actions || !queries) throw new Error("输入区依赖缺失");
const enabled = computed(() => queries.canSubmit(props.target));
```

`app` 是每个生产窗口唯一完整装配点。实际提供的对象只包含获准的方法，不能靠缩窄 TypeScript 类型隐藏完整客户端。缺失依赖交给初始化错误边界处理，测试可替换同一接口。草稿编辑另授受限写入方法。禁止跨模块读取内部 Store、注入万能 `useWorkbench()` 或通过全局服务查找器取得任意能力。

## 3. 工作台组件与导航

`WorkbenchShell` 选择主视图并装配插槽。`WorkbenchLayout` 只接收尺寸、开关和插槽，发出拖拽和抽屉事件。窗口安全区由平台样式统一提供。布局模型读取窗口面板宽度与本机阅读宽度，结合视口约束计算实际宽度，缩窗时不覆盖偏好。

设置中心由 `SettingsDialog`、导航注册表和独立页面组成。配对与设备管理界面归相应的环境和远程接入页面，运行诊断归系统页面。各页维护表单与错误展示，提交交给 `actions/node` 或 `actions/settings`。导航可见性与实际操作权限都依据宿主授予的范围，保留仅通知角色的受限入口。

### 3.1 功能模块示例

```text
features/conversation/composer/
  index.ts                    仅导出 ComposerDock 和公开事件类型
  ComposerDock.vue            输入区装配
  components/                 编辑器、附件、引用菜单、模型选择
  composables/                输入法组合、键盘、尺寸和清理
  model/                      输入语法和引用解析，业务条件取自 models
  tests/                      纯逻辑和组件交互测试
```

主对话与 `stage/subagents` 均通过 `features/timeline` 的公开入口渲染时间线。`stage` 仅装配页面，`files` 管理列表、筛选和选择，`code-review` 管理源码、差异、搜索与选区。`models/workspace` 保存索引，`actions/workspace` 通过 `backend` 请求分段读取。原始载荷由 `stage/raw-inspector` 按授权范围展示，Shell 只记录来源位置。

### 3.2 组件归属与复用

`ui` 提供无业务依赖的通用控件。跨区域业务组件由所属功能通过公开入口提供，具体复用方式见[编码规范](coding.md#组件与组合式函数)。

### 3.3 浮层与焦点调度

- `ui/overlays` 提供对话框、菜单等控件的视觉与局部键盘行为。`shell/overlays` 注册活动层，统一调度 Esc、层级和跨区焦点恢复。具体表单与关闭前确认由功能模块处理。
- `ui/feedback` 渲染提示、空态和加载状态。`shell/notifications` 管理窗口内通知队列、去重和时长。`services/platform` 只执行已授权的系统通知请求。
- 每次 Esc 最多由一个有效处理方消费。遵守现行后进先出焦点栈，已被输入法或控件消费的按键不再触发全局返回。

### 3.4 导航与焦点状态转换

`shell/navigation` 按窗口记录主视图、目标复合键、协作区位置、返回栈和布局模式。浮层栈独立管理。返回记录使用稳定的焦点标识和阅读锚点，不保存 DOM 节点、文件内容或权限副本。下表约束转换过程，交互顺序与断点由工作台规格确定。

| 事件 | 转换与副作用 | 状态约束 |
|---|---|---|
| 主动切换会话 | 先保存原锚点，再按新键绑定草稿与可见条目 | 后台输出、筛选和旧请求完成均不抢回选中项或焦点 |
| 从子代理进入审阅 | 按[从子代理查看文件再返回](state.md#从子代理查看文件再返回)记录来源并校验目标，成功进入后才提交返回位置 | 读取失败可重试，连续打开同一位置不堆叠重复记录 |
| 打开嵌套浮层、返回 | 记录触发控件，按第 3.3 节由有效层消费按键，关闭后在目标挂载完成时恢复焦点 | 一次操作最多退出一层，触发控件已卸载时聚焦所属区域的可用入口 |
| 视口跨断点、拖拽结束 | 从偏好宽度重算实际布局，保留逻辑目标。隐藏区域不再接收焦点 | 宽窄往返不丢草稿、不回写临时宽度，抽屉互斥遵循现行规格 |
| 删除会话、移除节点、撤销权限 | 使相关在途操作和返回记录失效，停止展示无权内容，回到仍获准的位置 | 返回不能重新打开失效目标。单纯断连保留重连上下文，不推断会话已删除 |

## 4. 内容与宿主安全

- Markdown、代码和原始载荷通过受控结构渲染。禁止将原型的字符串拼接、`innerHTML`、不可信 `v-html`、模拟能力表或全局事件分发搬入生产。
- 继续执行[安全边界](../security.md)与 [Harness 管控原则](../backend/harness.md)。WebView 不直接连接远程节点，不访问数据库。令牌、配对凭据及敏感正文不进入日志和测试快照。保持首帧握手、最小权限、严格内容安全策略及常规回合零隐式覆写。
