use super::{
    Arc, BlobLeaseReleaseParams, ClientReadToken, ConnectionGrant, ContractErrorCategory,
    ControlPlaneApp, ControlStoreError, Duration, EmptyCommandAck, HostCreateDirectoryError,
    HostCreateDirectoryParams, HostCreateDirectoryResult, HostDirectoriesListRequest,
    HostDirectoryCreateRequest, HostListDirectoriesParams, HostListDirectoriesResult,
    SessionWriteToken, StagedBlobInfo, WorkspaceFilesListParams, WorkspaceFilesListRequest,
    WorkspaceFilesListResult, WorkspaceReadFileParams, WorkspaceReadFileRequest,
    WorkspaceReadFileResult, spawn_blocking,
};

impl ControlPlaneApp {
    /// 按当前连接读令牌及权威身份查询单个对象，返回前重新核对授权。
    /// # Errors
    /// 撤权、角色不符或底层读取失败时拒绝交付。
    pub async fn read_blob_range(
        &self,
        grant: &ConnectionGrant,
        id: String,
        range: Option<String>,
    ) -> Result<auriga_protocol::sideband::BlobReadOutcome, ContractErrorCategory> {
        if grant.read_token().is_none() || !self.trust().is_grant_current(grant) {
            return Err(ContractErrorCategory::Unauthorized);
        }
        let port = Arc::clone(&self.blob_lease);
        let owner = grant.client_id().to_owned();
        let result = spawn_blocking(move || port.read_range(&owner, &id, range.as_deref()))
            .await
            .map_err(|_| ContractErrorCategory::InternalUnavailable)?;
        if !self.trust().is_grant_current(grant) {
            return Err(ContractErrorCategory::Unauthorized);
        }
        result
    }

    /// 只读查询目标会话对应的已登记工作区规范物理路径（同时拦截空会话、不存在会话与并发硬删除会话）。
    async fn resolve_session_workspace_path(
        &self,
        session_id: &str,
    ) -> Result<String, ContractErrorCategory> {
        if session_id.trim().is_empty() || self.session_hub.is_deleting_session(session_id)? {
            return Err(ContractErrorCategory::InvalidRequest);
        }
        let sid = session_id.to_owned();
        let store = Arc::clone(&self.control_store);
        let bridge = spawn_blocking(move || {
            let Some(session) = store.get_session(&sid)? else {
                return Err(ControlStoreError::NotFound("会话不存在".to_owned()));
            };
            let Some(workspace) = store.get_workspace(&session.workspace_id)? else {
                return Err(ControlStoreError::NotFound("工作区不存在".to_owned()));
            };
            Ok::<_, ControlStoreError>(workspace.canonical_path)
        });
        tokio::time::timeout(Duration::from_secs(5), bridge)
            .await
            .map_err(|_| ContractErrorCategory::InternalUnavailable)?
            .map_err(|_| ContractErrorCategory::InternalUnavailable)?
            .map_err(|err| ContractErrorCategory::from(&err))
    }

    /// 只读查询工作区文件树与按需 Git 变更统计（需持 [`ClientReadToken`]）。
    ///
    /// # Errors
    ///
    /// 会话不存在/正在硬删除或参数非法返回 [`ContractErrorCategory::InvalidRequest`]，
    /// 未装配工作区适配器返回 [`ContractErrorCategory::CapabilityUnsupported`]，
    /// 底层存储或线程执行异常返回 [`ContractErrorCategory::InternalUnavailable`]。
    pub async fn workspace_files_list(
        &self,
        _read: &ClientReadToken,
        params: WorkspaceFilesListParams,
    ) -> Result<WorkspaceFilesListResult, ContractErrorCategory> {
        let canonical_workspace_path = self
            .resolve_session_workspace_path(&params.session_id)
            .await?;
        let req = WorkspaceFilesListRequest {
            session_id: params.session_id,
            canonical_workspace_path,
            changed_only: params.changed_only,
            path_prefix: params.path_prefix,
        };
        let query = self.workspace_fs.begin_query().await?;
        let (workspace_fs, _cancel) = query.map_or_else(
            || (Arc::clone(&self.workspace_fs), None),
            |q| (q.port, Some(q.cancel_on_drop)),
        );
        spawn_blocking(move || workspace_fs.list_files(&req))
            .await
            .map_err(|_| ContractErrorCategory::InternalUnavailable)?
    }

    /// 安全只读读取工作区文件源码及可选 Git `HEAD` 基线（`<= 128 KiB` 内联 + 短期只读 `ws-*` Blob 旁路，需持 [`ClientReadToken`]）。
    ///
    /// # Errors
    ///
    /// 会话不存在/正在硬删除、路径穿越或外链逃逸返回 [`ContractErrorCategory::InvalidRequest`]，
    /// 未装配工作区适配器返回 [`ContractErrorCategory::CapabilityUnsupported`]，
    /// 底层存储或线程执行异常返回 [`ContractErrorCategory::InternalUnavailable`]。
    pub async fn workspace_read_file(
        &self,
        _read: &ClientReadToken,
        params: WorkspaceReadFileParams,
    ) -> Result<WorkspaceReadFileResult, ContractErrorCategory> {
        let canonical_workspace_path = self
            .resolve_session_workspace_path(&params.session_id)
            .await?;
        let req = WorkspaceReadFileRequest {
            session_id: params.session_id,
            canonical_workspace_path,
            path: params.path,
            include_base: params.include_base,
        };
        let query = self.workspace_fs.begin_query().await?;
        let (workspace_fs, _cancel) = query.map_or_else(
            || (Arc::clone(&self.workspace_fs), None),
            |q| (q.port, Some(q.cancel_on_drop)),
        );
        spawn_blocking(move || workspace_fs.read_file(&req))
            .await
            .map_err(|_| ContractErrorCategory::InternalUnavailable)?
    }

    /// 受控只读浏览宿主机直接子目录列表（仅限持有 [`SessionWriteToken`] 的 `LocalOwner` / `RemoteClient`）。
    ///
    /// # Errors
    ///
    /// 路径非法、不存在或不可读返回 [`ContractErrorCategory::InvalidRequest`]，
    /// 未装配工作区适配器返回 [`ContractErrorCategory::CapabilityUnsupported`]，
    /// 底层线程执行异常返回 [`ContractErrorCategory::InternalUnavailable`]。
    pub async fn host_list_directories(
        &self,
        _write: &SessionWriteToken,
        params: HostListDirectoriesParams,
    ) -> Result<HostListDirectoriesResult, ContractErrorCategory> {
        let req = HostDirectoriesListRequest { path: params.path };
        let workspace_fs = Arc::clone(&self.workspace_fs);
        spawn_blocking(move || workspace_fs.list_directories(&req))
            .await
            .map_err(|_| ContractErrorCategory::InternalUnavailable)?
    }

    /// 受控在宿主机指定已存在父目录下创建单层子目录并返回细分脱敏错误（仅限 [`SessionWriteToken`]）。
    ///
    /// # Errors
    ///
    /// 父目录无效、名称非法、重名已存在、无写权限或端口不可用时返回对应 [`HostCreateDirectoryError`]。
    pub async fn host_create_directory_detailed(
        &self,
        _write: &SessionWriteToken,
        params: HostCreateDirectoryParams,
    ) -> Result<HostCreateDirectoryResult, HostCreateDirectoryError> {
        let req = HostDirectoryCreateRequest {
            parent_path: params.parent_path,
            name: params.name,
        };
        let workspace_fs = Arc::clone(&self.workspace_fs);
        spawn_blocking(move || workspace_fs.create_directory(&req))
            .await
            .map_err(|_| HostCreateDirectoryError::Unavailable)?
    }

    /// 由受控旁路入口为已授权连接暂存临时上行 `Blob`（归属严格取自 [`ConnectionGrant::client_id`]）。
    ///
    /// # Errors
    ///
    /// 标识非法、超出字节硬上限、碰撞冲突或底层存储不可用时返回对应 [`ContractErrorCategory`]。
    pub async fn stage_ephemeral_blob(
        &self,
        grant: &ConnectionGrant,
        _write: &SessionWriteToken,
        blob_id: String,
        media_type: String,
        bytes: Vec<u8>,
        expires_at_ms: i64,
    ) -> Result<StagedBlobInfo, ContractErrorCategory> {
        let blob_lease = Arc::clone(&self.blob_lease);
        let owner = grant.client_id().to_owned();
        spawn_blocking(move || {
            blob_lease.stage_ephemeral_blob(&blob_id, &owner, &media_type, &bytes, expires_at_ms)
        })
        .await
        .map_err(|_| ContractErrorCategory::InternalUnavailable)?
    }

    /// 显式释放属于当前连接的未转正临时 `Blob` 租约（幂等；已转正或越权拒绝）。
    ///
    /// # Errors
    ///
    /// 标识非法、越权或目标已转正时返回 [`ContractErrorCategory::InvalidRequest`]。
    pub async fn release_ephemeral_blob(
        &self,
        grant: &ConnectionGrant,
        _write: &SessionWriteToken,
        params: BlobLeaseReleaseParams,
    ) -> Result<EmptyCommandAck, ContractErrorCategory> {
        let blob_lease = Arc::clone(&self.blob_lease);
        let owner = grant.client_id().to_owned();
        spawn_blocking(move || blob_lease.release_ephemeral(&params.blob_id, &owner))
            .await
            .map_err(|_| ContractErrorCategory::InternalUnavailable)??;
        Ok(EmptyCommandAck { accepted: true })
    }

    /// 当指定 `client_id` 的活跃连接数归零时清理该客户端尚未转正的临时 `Blob`。
    ///
    /// # Errors
    ///
    /// 底层存储不可用时返回 [`ContractErrorCategory::InternalUnavailable`]。
    pub async fn release_owner_leases(
        &self,
        client_id: &str,
    ) -> Result<usize, ContractErrorCategory> {
        let blob_lease = Arc::clone(&self.blob_lease);
        let owner = client_id.to_owned();
        spawn_blocking(move || blob_lease.release_owner_leases(&owner))
            .await
            .map_err(|_| ContractErrorCategory::InternalUnavailable)?
    }
}
