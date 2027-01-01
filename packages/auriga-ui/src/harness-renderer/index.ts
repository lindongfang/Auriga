/**
 * 三环开放能力纯数据驱动渲染规划器。
 *
 * 边界纪律：完全基于与 Rust SPI 严格同构的三环嵌套 `DriverCapabilities` 驱动 UI 形态，
 * 严禁针对特定内置驱动标识编写品牌条件硬编码分支。
 */

import type { DriverCapabilities } from '@auriga/client';

/** 由三环能力推导出的 UI 控件显隐与安全横幅描述。 */
export interface HarnessUiRenderPlan {
  readonly showUnisolatedWarning: boolean;
  readonly securityNotes: readonly string[];
  readonly supportsSteer: boolean;
  readonly supportsConcurrentMultiWriter: boolean;
  readonly showSkillPicker: boolean;
  readonly showAttachmentPicker: boolean;
  readonly showModelSelector: boolean;
  readonly showNativeApprovalControls: boolean;
  readonly showExtensionUiSlot: boolean;
  readonly showNativeSessionDrawer: boolean;
  readonly clearableConfigKeys: readonly string[];
  readonly structuredActionCount: number;
  readonly slashCommandCount: number;
  readonly featureKeys: readonly string[];
}

/** 根据三环能力快照推导前端渲染计划（零品牌硬编码）。 */
export function buildHarnessUiRenderPlan(caps: DriverCapabilities): HarnessUiRenderPlan {
  const { securityPosture } = caps.core;
  const showUnisolatedWarning =
    securityPosture.isolationLevel === 'unisolated' ||
    securityPosture.approvalMediation === 'unsupported';

  const clearableConfigKeys = caps.openExtensions.configSchema
    .filter((field) => field.clearable)
    .map((field) => field.key);

  let structuredActionCount = 0;
  let slashCommandCount = 0;
  for (const action of caps.openExtensions.actions) {
    if (action.kind === 'structured') {
      structuredActionCount += 1;
    } else {
      slashCommandCount += 1;
    }
  }

  return {
    showUnisolatedWarning,
    securityNotes: securityPosture.securityNotes,
    supportsSteer: caps.core.steer.state !== 'unsupported',
    supportsConcurrentMultiWriter: caps.core.concurrentMultiWriter.state === 'supported',
    showSkillPicker: caps.standardSlots.skills,
    showAttachmentPicker: caps.standardSlots.attachments,
    showModelSelector: caps.standardSlots.models,
    showNativeApprovalControls: caps.standardSlots.nativeApprovals,
    showExtensionUiSlot: caps.standardSlots.extensionUi,
    showNativeSessionDrawer: caps.standardSlots.nativeSessions,
    clearableConfigKeys,
    structuredActionCount,
    slashCommandCount,
    featureKeys: Object.keys(caps.openExtensions.features).sort(),
  };
}
