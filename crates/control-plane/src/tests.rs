use super::*;
use contract::{
    AccessScope, ClientKind, ContractErrorCategory, DeltaMergeMode, DeviceAssertion, HelloFrame,
    MAX_SAFE_TIMELINE_SEQ, RemotePeerRole, TimelineGeneration,
};
use snapshot::{SessionDirtyState, SnapshotRecoveryState, SnapshotWatermark};

/// 测试使用的本次宿主启动标识。
const BOOT: u64 = 0xA1;

/// 本次宿主启动内第 `counter` 个分配的时间线代际。
const fn generation(counter: u64) -> TimelineGeneration {
    TimelineGeneration::new(BOOT, counter)
}

/// 全新会话（从未写入展示快照）的恢复依据。
const fn fresh_session() -> SnapshotRecoveryState {
    SnapshotRecoveryState {
        watermark: None,
        dirty: SessionDirtyState::Clean,
    }
}

/// 测试用签名核验器：仅当断言内容等于 `valid-jws` 且公钥非空时视为有效签名。
struct FixedJwsVerifier;

impl trust::DeviceSignatureVerifier for FixedJwsVerifier {
    fn verify(&self, public_key: &[u8], assertion: &DeviceAssertion) -> bool {
        !public_key.is_empty() && assertion.compact_jws == "valid-jws"
    }
}

fn owner() -> trust::OsUserId {
    trust::OsUserId::new("S-1-5-21-owner").unwrap_or_else(|| unreachable!())
}

fn assertion(device_id: &str, jws: &str) -> DeviceAssertion {
    DeviceAssertion {
        device_id: device_id.to_owned(),
        compact_jws: jws.to_owned(),
    }
}

#[test]
fn trust_gate_admits_local_owner_only_with_owner_evidence_and_local_client_kind() {
    let gate = trust::TrustGate::new(0xA1, owner(), Box::new(FixedJwsVerifier));
    assert_eq!(gate.host_boot_id(), 0xA1);
    let (test_read, write_tok) = trust::mint_verified_tokens_for_test(3);
    assert_eq!(test_read.auth_generation(), 3);
    assert_eq!(write_tok.auth_generation(), 3);

    let desktop = HelloFrame::current(ClientKind::DesktopWorkbench);
    let Ok(in_process) = gate.admit_local(&desktop, &trust::LocalPeerEvidence::InProcessChannel)
    else {
        unreachable!("进程内桌面通道必须获准");
    };
    assert_eq!(in_process.access_scope(), AccessScope::LocalOwner);
    assert!(in_process.read_token().is_some());
    assert!(in_process.write_token().is_some());
    assert!(in_process.owner_token().is_some());
    assert!(in_process.admin_token().is_some());
    assert!(in_process.notifier_token().is_none());
    assert!(in_process.device_id().is_none());
    assert!(gate.is_grant_current(&in_process));

    // 进程内通道不接受自报 CLI 形态。
    let cli = HelloFrame::current(ClientKind::LocalCli);
    assert_eq!(
        gate.admit_local(&cli, &trust::LocalPeerEvidence::InProcessChannel)
            .err(),
        Some(ContractErrorCategory::Unauthorized)
    );

    // 本机 Owner 通道在 Milestone 3 对端桌面程序核验落地前一律授予 LocalAdmin：
    // 持有管理令牌，但结构上物理不含会话读写令牌与 LocalOwner 令牌（ADR-0004、ADR-0005）。
    let same_user = trust::LocalPeerEvidence::OsPeerCredential(owner());
    let Ok(cli_grant) = gate.admit_local(&cli, &same_user) else {
        unreachable!("所有者本机 CLI 必须获准 LocalAdmin");
    };
    assert_eq!(cli_grant.access_scope(), AccessScope::LocalAdmin);
    assert!(cli_grant.admin_token().is_some());
    assert!(cli_grant.read_token().is_none());
    assert!(cli_grant.write_token().is_none());
    assert!(cli_grant.owner_token().is_none());
    assert!(cli_grant.notifier_token().is_none());
    assert!(gate.is_grant_current(&cli_grant));

    // 同机其他操作系统用户不得获得本机授权。
    let other_user = trust::LocalPeerEvidence::OsPeerCredential(
        trust::OsUserId::new("S-1-5-21-other").unwrap_or_else(|| unreachable!()),
    );
    assert_eq!(
        gate.admit_local(&cli, &other_user).err(),
        Some(ContractErrorCategory::Unauthorized)
    );
    // 本机通道上自报远程客户端形态同样拒绝。
    assert_eq!(
        gate.admit_local(&HelloFrame::current(ClientKind::ExternalClient), &same_user)
            .err(),
        Some(ContractErrorCategory::Unauthorized)
    );
    assert!(trust::OsUserId::new("  ").is_none());

    let policy = session_hub::SessionResourcePolicy::default();
    assert_eq!(policy.idle_reclaim_seconds, 3600);
    assert_eq!(
        session_hub::SessionResourcePolicy {
            idle_reclaim_seconds: 0,
            max_queued_inputs_per_session: 0,
        }
        .sanitized()
        .max_queued_inputs_per_session,
        1
    );
    const { assert!(ops::BACKUP_EXCLUDES_TRANSCRIPT_DB) };
}

/// 创建已由本机管理端配对 `phone`（协同客户端）与 `relay`（推送中继）的信任闸门。
fn paired_gate() -> (trust::TrustGate, gateway::ConnectionGrant) {
    let gate = trust::TrustGate::new(0xA1, owner(), Box::new(FixedJwsVerifier));
    let Ok(local) = gate.admit_local(
        &HelloFrame::current(ClientKind::DesktopWorkbench),
        &trust::LocalPeerEvidence::InProcessChannel,
    ) else {
        unreachable!("进程内桌面通道必须获准");
    };
    let Some(admin_token) = local.admin_token() else {
        unreachable!("本机桌面连接必须持有管理令牌");
    };
    for (device_id, kind) in [
        ("phone", trust::PairedDeviceKind::Client),
        (
            "relay",
            trust::PairedDeviceKind::Notifier {
                notifier_scope_id: 0xBEEF,
            },
        ),
    ] {
        assert_eq!(
            gate.approve_pairing(
                admin_token,
                trust::PairedDevice {
                    device_id: device_id.to_owned(),
                    kind,
                    public_key: vec![1],
                },
            ),
            Ok(())
        );
    }
    assert_eq!(
        gate.approve_pairing(
            admin_token,
            trust::PairedDevice {
                device_id: String::new(),
                kind: trust::PairedDeviceKind::Client,
                public_key: vec![3],
            },
        ),
        Err(ContractErrorCategory::InvalidRequest)
    );
    (gate, local)
}

#[test]
fn trust_gate_derives_remote_scope_from_paired_registry_not_from_hello_claim() {
    let (gate, _local) = paired_gate();
    let external = HelloFrame::current(ClientKind::ExternalClient);
    let relay_hello = HelloFrame::current(ClientKind::NotifierRelay);

    let Ok(client_grant) = gate.admit_remote(&external, &assertion("phone", "valid-jws")) else {
        unreachable!("已配对客户端必须获准");
    };
    assert_eq!(client_grant.access_scope(), AccessScope::RemoteClient);
    assert_eq!(client_grant.remote_role(), Some(RemotePeerRole::Client));
    assert_eq!(client_grant.device_id(), Some("phone"));
    assert!(client_grant.read_token().is_some());
    assert!(client_grant.write_token().is_some());
    assert!(client_grant.owner_token().is_none());
    assert!(client_grant.admin_token().is_none());
    assert!(client_grant.notifier_token().is_none());

    let Ok(notifier_grant) = gate.admit_remote(&relay_hello, &assertion("relay", "valid-jws"))
    else {
        unreachable!("已配对推送中继必须获准");
    };
    assert_eq!(notifier_grant.access_scope(), AccessScope::RemoteNotifier);
    // RemoteNotifier 在结构上物理无会话读写令牌与 LocalOwnerToken。
    assert!(notifier_grant.read_token().is_none());
    assert!(notifier_grant.write_token().is_none());
    assert!(notifier_grant.owner_token().is_none());
    assert!(notifier_grant.admin_token().is_none());
    assert_eq!(
        notifier_grant
            .notifier_token()
            .map(trust::NotifierWatchToken::notifier_scope_id),
        Some(0xBEEF)
    );

    // 推送中继自报为协同客户端不能升级为 RemoteClient；客户端自报为中继同样拒绝；
    // 未配对设备、无效签名与本机专属形态一律拒绝。
    for (hello, device_id, jws) in [
        (&external, "relay", "valid-jws"),
        (&relay_hello, "phone", "valid-jws"),
        (&external, "stranger", "valid-jws"),
        (&external, "phone", "forged"),
        (
            &HelloFrame::current(ClientKind::DesktopWorkbench),
            "phone",
            "valid-jws",
        ),
    ] {
        assert_eq!(
            gate.admit_remote(hello, &assertion(device_id, jws)).err(),
            Some(ContractErrorCategory::Unauthorized),
            "{device_id} / {jws} / {:?}",
            hello.client_kind
        );
    }
}

#[test]
fn revocation_and_repairing_invalidate_existing_remote_grants() {
    let (gate, local) = paired_gate();
    let Some(admin_token) = local.admin_token() else {
        unreachable!("本机连接必须持有管理令牌");
    };
    let external = HelloFrame::current(ClientKind::ExternalClient);
    let Ok(client_grant) = gate.admit_remote(&external, &assertion("phone", "valid-jws")) else {
        unreachable!("已配对客户端必须获准");
    };

    // 撤销后既有连接授权立即失效，新连接也被拒绝。
    assert!(gate.is_grant_current(&client_grant));
    assert_eq!(gate.revoke_device(admin_token, "phone"), Ok(true));
    assert_eq!(gate.revoke_device(admin_token, "phone"), Ok(false));
    assert!(!gate.is_grant_current(&client_grant));
    assert_eq!(
        gate.admit_remote(&external, &assertion("phone", "valid-jws"))
            .err(),
        Some(ContractErrorCategory::Unauthorized)
    );

    // 重新配对推进认证代际：旧授权保持失效，新授权有效。
    assert_eq!(
        gate.approve_pairing(
            admin_token,
            trust::PairedDevice {
                device_id: "phone".to_owned(),
                kind: trust::PairedDeviceKind::Client,
                public_key: vec![1],
            },
        ),
        Ok(())
    );
    assert!(!gate.is_grant_current(&client_grant));
    let Ok(repaired) = gate.admit_remote(&external, &assertion("phone", "valid-jws")) else {
        unreachable!("重新配对后必须获准");
    };
    assert!(gate.is_grant_current(&repaired));
    assert!(repaired.auth_generation() > client_grant.auth_generation());
}

#[test]
fn reject_all_verifier_fails_closed_for_every_remote_device() {
    let gate = trust::TrustGate::new(1, owner(), Box::new(trust::RejectAllDeviceSignatures));
    let Ok(local) = gate.admit_local(
        &HelloFrame::current(ClientKind::LocalCli),
        &trust::LocalPeerEvidence::OsPeerCredential(owner()),
    ) else {
        unreachable!("所有者本机 CLI 必须获准");
    };
    assert_eq!(local.access_scope(), AccessScope::LocalAdmin);
    let Some(admin_token) = local.admin_token() else {
        unreachable!("本机 CLI 连接必须持有管理令牌");
    };
    assert_eq!(
        gate.approve_pairing(
            admin_token,
            trust::PairedDevice {
                device_id: "phone".to_owned(),
                kind: trust::PairedDeviceKind::Client,
                public_key: vec![1],
            },
        ),
        Ok(())
    );
    assert_eq!(
        gate.admit_remote(
            &HelloFrame::current(ClientKind::ExternalClient),
            &assertion("phone", "valid-jws"),
        )
        .err(),
        Some(ContractErrorCategory::Unauthorized)
    );
}

#[test]
fn sequencer_enforces_keyed_in_place_updates_and_generation_reset() {
    let allocator = session_hub::TimelineGenerationAllocator::new(BOOT);
    let Ok(mut recovery) = session_hub::SessionEventSequencer::recover(fresh_session(), &allocator)
    else {
        return;
    };
    assert!(!recovery.resumed);
    assert_eq!(recovery.sequencer.generation(), generation(1));

    assert_eq!(
        recovery.sequencer.upsert_keyed_item(""),
        Err(session_hub::SequencerError::EmptyItemKey)
    );
    let Ok(tool_start) = recovery.sequencer.upsert_keyed_item("tool_call_1") else {
        return;
    };
    let Ok(msg_chunk) = recovery.sequencer.assign_new_anchor() else {
        return;
    };
    let Ok(tool_done) = recovery.sequencer.upsert_keyed_item("tool_call_1") else {
        return;
    };
    assert_eq!(tool_start.event_seq().get(), 1);
    assert_eq!(tool_start.anchor_seq().get(), 1);
    assert_eq!(msg_chunk.event_seq().get(), 2);
    assert_eq!(tool_done.event_seq().get(), 3);
    assert_eq!(tool_done.anchor_seq().get(), 1);
    assert!(tool_done.is_in_place_update());

    // 换代自动清空旧代条目键映射，同名键在新代作为全新首锚点而非沿用旧代 anchor_seq
    let Ok(new_gen) = recovery.sequencer.advance_generation(&allocator) else {
        return;
    };
    assert_eq!(new_gen, generation(2));
    let Ok(reborn_tool) = recovery.sequencer.upsert_keyed_item("tool_call_1") else {
        return;
    };
    assert_eq!(reborn_tool.generation(), generation(2));
    assert_eq!(reborn_tool.event_seq().get(), 1);
    assert_eq!(reborn_tool.anchor_seq().get(), 1);
    assert!(!reborn_tool.is_in_place_update());
}

#[test]
fn sequencer_recovery_resumes_only_clean_snapshots_and_never_reuses_generations() {
    let allocator = session_hub::TimelineGenerationAllocator::new(BOOT);
    // 快照来自上一次宿主启动：代际的启动标识与本次不同。
    let previous_boot_gen = TimelineGeneration::new(0x99, 7);
    let watermark = SnapshotWatermark::continuous(previous_boot_gen, 3);

    let Ok(clean_resumed) = session_hub::SessionEventSequencer::recover(
        SnapshotRecoveryState {
            watermark: Some(watermark),
            dirty: SessionDirtyState::Clean,
        },
        &allocator,
    ) else {
        return;
    };
    assert!(clean_resumed.resumed);
    assert_eq!(clean_resumed.sequencer.generation(), previous_boot_gen);
    assert_eq!(clean_resumed.sequencer.current_watermark(), watermark);

    // 缓存被清理、脏关闭、写入缺口与快照库不可用都必须分配本次运行内全新的代际。
    let cases = [
        fresh_session(),
        SnapshotRecoveryState {
            watermark: Some(watermark),
            dirty: SessionDirtyState::DirtyUnclosed,
        },
        SnapshotRecoveryState {
            watermark: Some(SnapshotWatermark::with_write_gap(previous_boot_gen, 3)),
            dirty: SessionDirtyState::Clean,
        },
        SnapshotRecoveryState::unavailable(),
    ];
    let mut seen = vec![previous_boot_gen];
    for case in cases {
        let Ok(fresh) = session_hub::SessionEventSequencer::recover(case, &allocator) else {
            return;
        };
        assert!(!fresh.resumed, "{case:?}");
        let generation = fresh.sequencer.generation();
        assert_eq!(generation.host_boot_id(), BOOT);
        assert!(!seen.contains(&generation), "代际被复用：{generation:?}");
        seen.push(generation);
    }

    // 水位超出 2^53 - 1 的损坏快照同样换代而不是续接。
    let Ok(corrupted) = session_hub::SessionEventSequencer::recover(
        SnapshotRecoveryState {
            watermark: Some(SnapshotWatermark::continuous(
                previous_boot_gen,
                MAX_SAFE_TIMELINE_SEQ + 1,
            )),
            dirty: SessionDirtyState::Clean,
        },
        &allocator,
    ) else {
        return;
    };
    assert!(!corrupted.resumed);
}

#[test]
fn indexed_stream_coalescer_folds_interleaved_subagents_and_enforces_byte_cap() {
    let allocator = session_hub::TimelineGenerationAllocator::new(BOOT);
    let Ok(mut recovery) = session_hub::SessionEventSequencer::recover(fresh_session(), &allocator)
    else {
        return;
    };
    let seq = &mut recovery.sequencer;
    let mut coalescer = gateway::IndexedStreamCoalescer::with_max_bytes(64);

    // 模拟两个子 Agent 与一个工具状态交错输出：[SubA#1, SubB#2, Tool#3, SubA#1, SubB#2, Tool#3]
    let Ok(s1) = seq.upsert_keyed_item("sub_a_msg") else {
        return;
    };
    let Ok(s2) = seq.upsert_keyed_item("sub_b_msg") else {
        return;
    };
    let Ok(s3) = seq.upsert_keyed_item("tool_1") else {
        return;
    };
    let Ok(s4) = seq.upsert_keyed_item("sub_a_msg") else {
        return;
    };
    let Ok(s5) = seq.upsert_keyed_item("sub_b_msg") else {
        return;
    };
    let Ok(s6) = seq.upsert_keyed_item("tool_1") else {
        return;
    };

    assert_eq!(
        coalescer.push(s1, DeltaMergeMode::Append, "Hello ".to_owned()),
        gateway::CoalesceOutcome::Buffered
    );
    assert_eq!(
        coalescer.push(s2, DeltaMergeMode::Append, "World".to_owned()),
        gateway::CoalesceOutcome::Buffered
    );
    assert_eq!(
        coalescer.push(s3, DeltaMergeMode::Replace, "running_v1".to_owned()),
        gateway::CoalesceOutcome::Buffered
    );
    assert_eq!(
        coalescer.push(s4, DeltaMergeMode::Append, "Auriga!".to_owned()),
        gateway::CoalesceOutcome::Buffered
    );
    assert_eq!(
        coalescer.push(s5, DeltaMergeMode::Append, "!".to_owned()),
        gateway::CoalesceOutcome::Buffered
    );
    assert_eq!(
        coalescer.push(s6, DeltaMergeMode::Replace, "done".to_owned()),
        gateway::CoalesceOutcome::Buffered
    );

    assert_eq!(coalescer.pending_len(), 3);
    let batch = coalescer.drain();
    assert_eq!(batch.len(), 3);
    // 排空顺序严格保持最新 event_seq 单调递增（4 -> 5 -> 6），同时保留各自首次 anchor_seq（1, 2, 3）
    assert_eq!(batch[0].stamp.anchor_seq().get(), 1);
    assert_eq!(batch[0].stamp.event_seq().get(), 4);
    assert_eq!(batch[0].payload, "Hello Auriga!");
    assert!(batch[0].coalesced);

    assert_eq!(batch[1].stamp.anchor_seq().get(), 2);
    assert_eq!(batch[1].stamp.event_seq().get(), 5);
    assert_eq!(batch[1].payload, "World!");
    assert!(batch[1].coalesced);

    assert_eq!(batch[2].stamp.anchor_seq().get(), 3);
    assert_eq!(batch[2].stamp.event_seq().get(), 6);
    assert_eq!(batch[2].payload, "done");
    assert!(batch[2].coalesced);

    // 已有积压时再超出单连接字节硬上限，清空积压并返回 StreamLaggedNotice
    let Ok(s7) = seq.assign_new_anchor() else {
        return;
    };
    assert_eq!(
        coalescer.push(s7, DeltaMergeMode::Append, "backlog".to_owned()),
        gateway::CoalesceOutcome::Buffered
    );
    let Ok(s8) = seq.assign_new_anchor() else {
        return;
    };
    let oversized = "x".repeat(80);
    let outcome = coalescer.push(s8, DeltaMergeMode::Append, oversized);
    assert_eq!(
        outcome,
        gateway::CoalesceOutcome::Lagged(contract::StreamLaggedNotice {
            generation: s8.generation(),
            watermark_event_seq: 8,
        })
    );
    assert_eq!(coalescer.buffered_bytes(), 0);
    assert_eq!(coalescer.pending_len(), 0);
}

#[test]
fn coalescer_keeps_replace_semantics_when_append_follows_replace_in_window() {
    let allocator = session_hub::TimelineGenerationAllocator::new(BOOT);
    let Ok(mut recovery) = session_hub::SessionEventSequencer::recover(fresh_session(), &allocator)
    else {
        return;
    };
    let seq = &mut recovery.sequencer;
    let mut coalescer = gateway::IndexedStreamCoalescer::with_max_bytes(1024);

    let Ok(first) = seq.upsert_keyed_item("item") else {
        return;
    };
    let Ok(second) = seq.upsert_keyed_item("item") else {
        return;
    };
    let _ = coalescer.push(first, DeltaMergeMode::Replace, "state".to_owned());
    let _ = coalescer.push(second, DeltaMergeMode::Append, "+x".to_owned());

    let batch = coalescer.drain();
    assert_eq!(batch.len(), 1);
    // 窗口内出现过 Replace 时，合并帧携带的是完整状态，必须仍以 Replace 下发，
    // 否则客户端会把整段状态再追加到旧内容之后造成重复。
    assert_eq!(batch[0].merge_mode, DeltaMergeMode::Replace);
    assert_eq!(batch[0].payload, "state+x");
}

#[test]
fn coalescer_does_not_flag_single_oversized_frame_on_idle_connection_as_lagged() {
    let allocator = session_hub::TimelineGenerationAllocator::new(BOOT);
    let Ok(mut recovery) = session_hub::SessionEventSequencer::recover(fresh_session(), &allocator)
    else {
        return;
    };
    let seq = &mut recovery.sequencer;
    let mut coalescer = gateway::IndexedStreamCoalescer::with_max_bytes(8);

    let Ok(big) = seq.assign_new_anchor() else {
        return;
    };
    // 空闲连接上的单个超限帧不是慢连接积压，不得触发 StreamLagged。
    assert_eq!(
        coalescer.push(big, DeltaMergeMode::Append, "x".repeat(32)),
        gateway::CoalesceOutcome::Buffered
    );
    assert_eq!(coalescer.pending_len(), 1);

    // 已有积压时再超限才判定为慢连接并清空。
    let Ok(next) = seq.assign_new_anchor() else {
        return;
    };
    assert!(matches!(
        coalescer.push(next, DeltaMergeMode::Append, "y".to_owned()),
        gateway::CoalesceOutcome::Lagged(_)
    ));
    assert_eq!(coalescer.pending_len(), 0);
}

#[test]
fn coalescer_signals_generation_reset_instead_of_silently_dropping_pending_frames() {
    let allocator = session_hub::TimelineGenerationAllocator::new(BOOT);
    let Ok(mut recovery) = session_hub::SessionEventSequencer::recover(fresh_session(), &allocator)
    else {
        return;
    };
    let seq = &mut recovery.sequencer;
    let mut coalescer = gateway::IndexedStreamCoalescer::with_max_bytes(1024);

    let Ok(old_gen_frame) = seq.assign_new_anchor() else {
        return;
    };
    assert_eq!(
        coalescer.push(old_gen_frame, DeltaMergeMode::Append, "old".to_owned()),
        gateway::CoalesceOutcome::Buffered
    );
    let Ok(_) = seq.advance_generation(&allocator) else {
        return;
    };
    let Ok(new_gen_frame) = seq.assign_new_anchor() else {
        return;
    };
    let outcome = coalescer.push(new_gen_frame, DeltaMergeMode::Append, "new".to_owned());
    // 换代丢弃旧代待发帧时必须显式告知调用方，以便向客户端下发换代重置通知。
    assert_eq!(
        outcome,
        gateway::CoalesceOutcome::GenerationReset {
            previous_generation: generation(1),
            dropped_frames: 1,
        }
    );

    let batch = coalescer.drain();
    assert_eq!(batch.len(), 1);
    assert_eq!(batch[0].payload, "new");
    assert_eq!(batch[0].stamp.generation(), generation(2));
}
