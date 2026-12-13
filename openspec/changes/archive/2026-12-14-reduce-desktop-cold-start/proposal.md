# 缩短桌面首次冷启动

## Why

Vue 候选在 Windows Release 五轮新目录冷启动到启动状态中位 1685 ms，计入退出 1786 ms，超过 DESK-003。热附着握手为 22 ms。

## Success Criteria

- SC1 按 DESK-003 保持原计时点和预算，Windows Vue Release 五轮冷启动 ready 与 total 中位均 ≤1500 ms，五轮热附着握手中位 ≤300 ms。
- SC2 本机握手与桌面设备身份隔离，保持有界退避、单次拉起、权限和故障清理。两项初始化结束后才可使用远程池。

## What Changes

减少独立初始化工作的串行等待，复验启动及多节点回归。

## Capabilities

### New Capabilities

无。

### Modified Capabilities

无。沿用 desktop-shell 的直启约定和性能基线，内部性能优化采用 skip_specs: true。

## Impact

仅限宿主桌面壳启动路径和测试，两个桌面入口共用，不改变数据接口、存储策略、用户偏好或权限。

## Exploration

基线 a9dea76a 的启动样本中，附着握手约 787 ms。附着成功后才开始同步准备桌面设备身份。新目录下第二份身份文件创建时距进程启动已约 1.3 秒。
