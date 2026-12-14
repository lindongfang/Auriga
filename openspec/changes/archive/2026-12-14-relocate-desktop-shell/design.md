# Design

## Context

旧 Tauri 包通过相对路径访问独立工作台产物。保留当前工作台供构建与回归使用。

## Goals / Non-Goals

保持 Rust 包、二进制、npm 包、应用标识和用户目录稳定。不改 Vue、视图功能或节点协议。

## Decisions

### 目录与资源

工作台整体移至 clients/apps/desktop，Rust 包迁入 src-tauri，frontendDist 指向 ../dist/web。工作区根定位由 Cargo 清单和实际目录验证，二进制仍按真实目标目录查找。迁移受控文件，避免携带受忽略的本地私有数据。更新 npm 锁定链接和现行引用。

### 职责与隔离

桌面壳继续负责窗口权限、偏好、文件访问和节点附着。Client、Node 及双库职责不变。默认桌面不链接 Node，in-process 显式选择。前端排除原生目录和生成物，Vite 监听仅忽略原生子树，不影响 Cargo 和 Tauri。保持严格 CSP、窗口能力和附件来源校验。仅切换路径，不新增连接或订阅。

### 生产源码检查范围（RDS-R1-001）

桌面壳移出 crates 后，按 crates 子目录发现生产源码会漏掉桌面 Rust 文件。凭据检查显式遍历 src-tauri/src，保留工作台 src 扫描，并断言收集结果包含原生库、桌面二进制和工作台入口。缺失时立即报错。该检查独立于前端工具对原生目录的排除。

## Risks / Trade-offs

Windows 路径深度、已安装工作区链接、旧目录构建缓存可能掩盖断链。分别从仓库根和应用目录验证，使用独立构建目录。真实 WebView 与平台结果单列。

## Migration Plan

路径、工作区声明和验证资产一起切换。必要时整体回退本步骤，保留用户数据。
