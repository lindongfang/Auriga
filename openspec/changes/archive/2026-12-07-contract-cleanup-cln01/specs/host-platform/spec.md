## REMOVED Requirements

### Requirement: 跨平台工作区级外部只读连接池确定性驱逐

**Reason**: 下行驱动已全面完成去读池重构（`HA-01` 移除标准 ACP 读池、`HA-02` 将 Codex 读写收敛至节点级共享守护并通过 `SessionActor` 停用触发 `thread/unsubscribe` 解锁），`HarnessPort::evict_read_warmers_for_workspace` 与全后端 `ExternalReadWarmer` 缓存驱逐接口已无实际持有者并随本次净身一并物理清退。
**Migration**: Worktree 归档与硬删除前继续在 `WorkspaceCleaningGuard` 互斥守卫下等待绑定物理路径的 `SessionActor` 停用与进程组/共享守护线程卸载完成（`thread/unsubscribe` + 临时目录清理）即可安全释放目录句柄。
