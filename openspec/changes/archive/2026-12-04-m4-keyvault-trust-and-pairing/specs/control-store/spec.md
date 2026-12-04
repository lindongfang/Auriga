# control-store Delta Specification

## ADDED Requirements

### Requirement: 信任账本持久化事务端口与内存替身一致性

控制面存储端口及其纯内存参考实现 MUST 提供持久化信任账本（`paired_devices`）的原子登记或重配对（同设备更新角色/公钥/签名并严格递增 `auth_generation` 且重置撤销标志）、列表查询（含完整 `record_signature` 供启动逐条验签）、原子撤销（置 `revoked = true` 并推进 `auth_generation` 且更新签名）及按当前节点身份签名重设或清空接口；纯内存参考实现与真实 SQLite 控制面库在正常写入、代际递增、重复撤销与节点身份轮转清空语义上 MUST 保持完全一致。

#### Scenario: 信任账本增改查撤与身份轮转在内存与 SQLite 存储间语义一致

- **WHEN** 分别针对纯内存存储替身与真实 SQLite 控制面存储执行设备登记、重配对更新（核对 `auth_generation` 递增且 `revoked` 复位）、全量列出读取原始签名载荷、首次撤销（返回已生效且推进代际）与重复撤销（返回未改变）、以及跨机身份轮转时
- **THEN** 两种实现的返回值、代际递增轨迹、签名字段持久保真以及身份轮转后配对设备表彻底清空的结果 MUST 完全一致
