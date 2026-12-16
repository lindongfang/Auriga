// 产品族固定，版本与组件按实际目录分配。每件 MSI 另取唯一 PackageCode。
export const upgrade = '{D123A397-459B-41C3-B2FA-033DFFF938EE}'
export const previous = '0.0.1'
export const current = '0.1.0'
export const releases = {
  [previous]: {
    code: '{532AF379-F2F7-48CB-BC22-100865B0915F}',
    node: '{3A875C35-0D58-401F-86E2-9963363D37F0}',
    desktop: '{15231ECC-7D2D-4E0F-80EE-ABF829161161}',
    short: 'AURI001',
  },
  [current]: {
    code: '{7EE0FE05-327C-45D8-B02D-4011C20832BA}',
    node: '{B08B59EB-D145-4C7C-BEFF-CF7B528C2D3A}',
    desktop: '{62F2458A-8D79-48A6-AA34-97CE28361EC3}',
    short: 'AURI010',
  },
}

// 仅在专门请求隔离机样本时生成，不能靠安装属性把普通候选切到测试模式。
export const trials = {
  ordinary: {},
  'before-removal': { pause: true, fail: 'written' },
  'after-removal': { pause: true, fail: 'retired' },
  'observe-upgrade': { pause: true },
  'child-failure': { refuseChild: true },
  'commit-retain': { retain: true },
  'rollback-retain': { retain: true, fail: 'retired' },
  'commit-pause': { pauseCleanup: true },
  'rollback-pause': { pauseCleanup: true, fail: 'retired' },
  'partial-release': { partial: true },
  'commit-root-gap': { rootGap: true },
  'rollback-root-gap': { rootGap: true, fail: 'retired' },
  'commit-clear-failure': { clearFailure: true },
  'rollback-clear-failure': { clearFailure: true, fail: 'retired' },
}

export function versions(samples) {
  const regular = [{ version:current, trial:'ordinary' }]
  return samples ? [
    { version:previous, trial:'ordinary' },
    ...Object.keys(trials).map(trial => ({version:current,trial})),
  ] : regular
}
