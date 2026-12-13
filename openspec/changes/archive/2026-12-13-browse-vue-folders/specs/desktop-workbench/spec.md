# Spec Delta

## ADDED Requirements

### Requirement: Vue 受控工作目录选择

Vue 候选新建会话 MUST 在当前可写节点上复用受控目录浏览和创建能力。

#### Scenario: 跨平台导航与选择

- **WHEN** 在本机或远程新建会话中浏览文件夹
- **THEN** MUST 支持主目录、上级、盘符、面包屑、过滤、Git 标识和不可达回退，回填选中路径并保留表单。

#### Scenario: 创建与错误恢复

- **WHEN** 显式新建文件夹
- **THEN** MUST 校验单段名称、阻止重复提交、脱敏提示错误，创建成功刷新后允许进入或直接选择。

#### Scenario: 嵌套焦点与节点隔离

- **WHEN** 宽窄窗口内逐层退出、重新打开或节点授权变化
- **THEN** MUST 逐层响应 Esc 和还焦，不接受过期回执，不允许通知角色访问。
