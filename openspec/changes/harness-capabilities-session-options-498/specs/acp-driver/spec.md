# Spec Delta: acp-driver

## ADDED Requirements

### Requirement: 实时连接健康度下沉、ACP 握手能力矩针对齐、部分成功回报、常驻并发拉起池与声明式内置单一列表收敛

下行驱动与宿主适配层 MUST 履行五项契约：废弃 `HarnessPort` 错位 `connection_health` 并下沉至 `HarnessSessionHandle::connection_health` 直查通道与进程存活态；`AcpBackend` 按实测握手对齐 6 项能力边界位（含 `sessionCapabilities.list` 与 `promptCapabilities.image`）且同 Codex 均拒收未声明扩展选项；`set_session_config` 局部失败 via `SessionConfigApplyError.applied_patch` 如实回传已生效切片；`auriga-proc-spawner` 升级为 4 条永不回收常驻并发池；`descriptor.rs` 收敛为单一声明列表推导。

#### Scenario: 实时断连健康度观测、ACP 握手画像与部分成功回传、并发进程拉起池及内置描述符单一真源检验

- **WHEN** 在集成与单元测试中验证：（1）使活跃的 ACP 会话子进程与 Codex 共享守护/单连接通道意外退出或停机，查询对应 `HarnessSessionHandle::connection_health()`；（2）分别针对仅声明 `promptCapabilities.image == false` 且无 `list` 的标准 ACP 桩、完整声明 `image: true` + `session.list` + `loadSession` 的 ACP 桩及原生 Codex 后端执行探测与握手（覆盖冷态及建连态），并测试 ACP `set_mode` 成功而后续 `set_model` 失败与透传未声明 `session_options`/`turn_options`；（3）并发向 `auriga-proc-spawner` 提交多路包含阻塞等待/真实短生命周期子进程的启动请求，检查并发非阻塞完成与进程存活；以及（4）核验 `BUILTIN_DECLARATIVE_DESCRIPTORS` 对全部内置声明式 ID（`pi`/`agy`）与未知自定义 ID 的分派一致性时
- **THEN** 场景（1）活跃健壮连接返回 `Ready` 且子进程退出或传输断开后即时返回 `Disconnected`；场景（2）冷态标准 ACP 全边界位保持 `false`、握手后 `supports_image_attachments` 精确跟随 `promptCapabilities.image`、`supports_external_sessions` 跟随 `session.list`（同时 ACP v2 `"session": {}` 仍维持 `!supports_load_session`）、Codex 对齐真实真值，ACP 半成功配置失败时 `SessionConfigApplyError.applied_patch.permission_mode` 准确携出已生效模式且未声明扩展选项一律返回 `CapabilityUnsupported`；场景（3）并发拉起不再受单线程排队阻塞且常驻池线程不退场；场景（4）`descriptor.rs` 双函数通过单一列表推导完全一致
