/**
 * 与 `auriga-protocol` / `auriga-plugin-spi` 严格同构的前后端共享控制面与三环插件能力类型契约（F9 对齐）。
 */

/** 节点事件流复合游标，避免节点重启后序号归零导致静默丢流。 */
export interface NodeCursor {
  readonly nodeBootId: string;
  readonly nodeSequence: number;
}

/** 节点接入端点描述。 */
export interface NodeEndpointConfig {
  readonly nodeId: string;
  readonly baseUrl: string;
  readonly displayName: string;
}

/** 会话归属类别（支撑三阶段复用同一 `ManagedSession` 底座）。 */
export type OwnerKind = 'direct' | 'group_member' | 'workflow_step';

/** 统一持久化审批请求作用域（完整覆盖三阶段四类审批）。 */
export type ApprovalScope = 'tool_call' | 'user_input' | 'delegation' | 'workflow_gate';

/** 阶段 3 多路并行审批闸门可切入纠偏的上游会话目标。 */
export interface IntervenableTarget {
  readonly workItemId: string;
  readonly sessionId: string;
  readonly worktreeRef: string;
}

/** 插件运行时进程所有权与托管拓扑声明。 */
export type PluginRuntimeTopology =
  | 'external_shared_daemon'
  | 'node_managed_shared_host'
  | 'per_session_process';

/** 驱动真实隔离等级声明。 */
export type IsolationLevel = 'os_enforced_sandbox' | 'process_policy_gate' | 'unisolated';

/** 驱动原生审批介导能力声明。 */
export type ApprovalMediation = 'native_callback' | 'user_extension_passthrough' | 'unsupported';

/** 诚实三态能力声明（不含 OS 冻结式 `pause`）。 */
export type CapabilitySupport =
  | { readonly state: 'supported' }
  | { readonly state: 'degraded'; readonly reason: string }
  | { readonly state: 'unsupported' };

/** 驱动安全姿态与风险提示。 */
export interface SecurityPosture {
  readonly isolationLevel: IsolationLevel;
  readonly approvalMediation: ApprovalMediation;
  readonly securityNotes: readonly string[];
}

/** 第 1 环：Core 核心能力声明（与 Rust `CoreCapabilities` 逐字段同构）。 */
export interface CoreCapabilities {
  readonly resume: CapabilitySupport;
  readonly fork: CapabilitySupport;
  readonly steer: CapabilitySupport;
  readonly followUp: CapabilitySupport;
  readonly interrupt: CapabilitySupport;
  readonly nativeHistoryWatch: CapabilitySupport;
  readonly concurrentMultiWriter: CapabilitySupport;
  readonly securityPosture: SecurityPosture;
}

/** 第 2 环：Standard Slots 标准槽位声明（与 Rust `StandardSlots` 逐字段同构，区分原生审批与扩展 UI，审查 #5 修复）。 */
export interface StandardSlots {
  readonly skills: boolean;
  readonly attachments: boolean;
  readonly models: boolean;
  readonly nativeApprovals: boolean;
  readonly extensionUi: boolean;
  readonly nativeSessions: boolean;
}

/** 第 3 环配置字段描述（含字段级 `clearable` 语义）。 */
export interface ConfigFieldDescriptor {
  readonly key: string;
  readonly clearable: boolean;
  readonly scope: 'session_create' | 'next_turn';
}

/** 第 3 环动态动作声明（区分带可选 `inputSchema` 的结构化动作与自由文本斜杠命令，审查 #6 补齐）。 */
export type ActionDescriptor =
  | {
      readonly kind: 'structured';
      readonly actionId: string;
      readonly title: string;
      readonly inputSchema?: Readonly<Record<string, unknown>> | string;
      readonly risk: 'read_only' | 'mutating' | 'destructive';
    }
  | {
      readonly kind: 'slash_command';
      readonly command: string;
      readonly description?: string;
    };

/** 第 3 环开放命名空间特性值（支持布尔、数值、文本与 JSON 对象，与 Rust `ExtensionValue` 同构，审查 #6 补齐）。 */
export type ExtensionValue = boolean | number | string | Readonly<Record<string, unknown>>;

/** 第 3 环未归入 Core 的开放扩展事件（默认走瞬时流轨道，与 Rust `ExtensionEvent` 同构，审查 #6 补齐）。 */
export interface ExtensionEvent {
  readonly namespace: string;
  readonly eventType: string;
  readonly summary: string;
  readonly payload: Readonly<Record<string, unknown>>;
  readonly displayHint?: string;
}

/** 第 3 环：Open Extension 开放扩展面（与 Rust `OpenExtensions` 逐字段同构）。 */
export interface OpenExtensions {
  readonly configSchema: readonly ConfigFieldDescriptor[];
  readonly actions: readonly ActionDescriptor[];
  readonly features: Readonly<Record<string, ExtensionValue>>;
}

/** 三环开放插件能力快照（与 Rust `auriga_plugin_spi::DriverCapabilities` 严格同构嵌套）。 */
export interface DriverCapabilities {
  readonly driverId: string;
  readonly displayName: string;
  readonly runtimeTopology: PluginRuntimeTopology;
  readonly core: CoreCapabilities;
  readonly standardSlots: StandardSlots;
  readonly openExtensions: OpenExtensions;
}
