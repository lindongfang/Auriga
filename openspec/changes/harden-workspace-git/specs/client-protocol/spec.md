# 文件变更清单可用性

## ADDED Requirements

### Requirement: 文件列表区分变更不可用与成功空集

工作区文件列表响应 MUST 兼容可选布尔字段 `changesAvailable`。提供该语义的宿主 MUST 在成功取得状态清单时返回 true，在非 Git 或清单获取失败时返回 false。缺省表示未知。该字段与列表截断和单项行数独立。

#### Scenario: 跨版本空列表与响应预算
- **WHEN** 客户端接收成功无变化、清单不可用、旧宿主缺省字段以及接近帧上限的响应
- **THEN** 新客户端 MUST 区分 true、false 与缺省，只有成功且未截断的空变更结果可断言查询范围内无变化，旧客户端可忽略新增字段，编码后控制帧 MUST 小于 256 KiB
