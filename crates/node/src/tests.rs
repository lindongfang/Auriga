use std::fs;
use std::path::{Path, PathBuf};

use auriga_protocol::{
    AccessScope, ClientKind, ContractErrorCategory, DeltaMergeMode, DeviceAssertion, HelloFrame,
    MAX_SAFE_TIMELINE_SEQ, RemotePeerRole, TimelineGeneration,
};

use crate::domain::{ops, session_hub, trust};
use crate::ingress;
use crate::ports::snapshot::{SessionDirtyState, SnapshotRecoveryState, SnapshotWatermark};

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

/// 去除 Rust 源码中的行注释、支持嵌套的块注释及字符串字面量，仅保留代码词法与换行以便扫描单向导入边界。
fn strip_rust_comments_and_strings(source: &str) -> String {
    let bytes = source.as_bytes();
    let n = bytes.len();
    let mut out = String::with_capacity(n);
    let mut i = 0;

    while i < n {
        let b = bytes[i];
        if b == b'\n' {
            out.push('\n');
            i += 1;
            continue;
        }
        // 行注释 //
        if b == b'/' && bytes.get(i + 1) == Some(&b'/') {
            i += 2;
            while i < n && bytes[i] != b'\n' {
                i += 1;
            }
            continue;
        }
        // 嵌套块注释 /* ... */
        if b == b'/' && bytes.get(i + 1) == Some(&b'*') {
            let mut depth = 1_usize;
            i += 2;
            while i < n && depth > 0 {
                if bytes[i] == b'\n' {
                    out.push('\n');
                }
                if bytes[i] == b'/' && bytes.get(i + 1) == Some(&b'*') {
                    depth += 1;
                    i += 2;
                    continue;
                }
                if bytes[i] == b'*' && bytes.get(i + 1) == Some(&b'/') {
                    depth -= 1;
                    i += 2;
                    continue;
                }
                i += 1;
            }
            continue;
        }
        // 原始字符串 r"..." / r#"..."# / br#"..."#
        if b == b'r' || ((b == b'b' || b == b'c') && bytes.get(i + 1) == Some(&b'r')) {
            let r_pos = if b == b'r' { i } else { i + 1 };
            let mut k = r_pos + 1;
            while k < n && bytes[k] == b'#' {
                k += 1;
            }
            if k < n && bytes[k] == b'"' {
                let hashes = k - (r_pos + 1);
                i = k + 1;
                while i < n {
                    if bytes[i] == b'\n' {
                        out.push('\n');
                    }
                    if bytes[i] == b'"'
                        && i + hashes < n
                        && bytes[i + 1..=i + hashes].iter().all(|&ch| ch == b'#')
                    {
                        i += 1 + hashes;
                        break;
                    }
                    i += 1;
                }
                out.push(' ');
                continue;
            }
        }
        // 普通字符串 "..."
        if b == b'"' {
            i += 1;
            while i < n && bytes[i] != b'"' {
                if bytes[i] == b'\n' {
                    out.push('\n');
                }
                if bytes[i] == b'\\' && i + 1 < n {
                    if bytes[i + 1] == b'\n' {
                        out.push('\n');
                    }
                    i += 2;
                    continue;
                }
                i += 1;
            }
            if i < n {
                i += 1;
            }
            out.push(' ');
            continue;
        }

        out.push(b as char);
        i += 1;
    }
    out
}

fn collect_rs_files(dir: &Path, out: &mut Vec<PathBuf>) {
    let entries =
        fs::read_dir(dir).unwrap_or_else(|err| panic!("无法读取目录 {}: {err}", dir.display()));
    let mut paths: Vec<PathBuf> = entries
        .filter_map(|e| e.ok().map(|entry| entry.path()))
        .collect();
    paths.sort();
    for path in paths {
        if path.is_dir() {
            collect_rs_files(&path, out);
        } else if path.extension().is_some_and(|ext| ext == "rs") {
            out.push(path);
        }
    }
}

fn scan_forbidden_layer_references(
    source: &str,
    forbidden_patterns: &[&str],
) -> Vec<(usize, String)> {
    let cleaned = strip_rust_comments_and_strings(source);
    let mut hits = Vec::new();
    for (idx, line) in cleaned.lines().enumerate() {
        let compact: String = line.chars().filter(|c| !c.is_whitespace()).collect();
        for &pattern in forbidden_patterns {
            if compact.contains(pattern) {
                hits.push((idx + 1, pattern.to_owned()));
            }
        }
    }
    hits
}

#[test]
fn control_plane_internal_directories_enforce_one_way_layering() {
    // 扫描器自检：忽略注释与字符串，拦截真实反向模块路径（含换行空白变体）。
    assert!(
        scan_forbidden_layer_references(
            "//! 允许在文档注释提及 crate::ingress\nconst S: &str = \"crate::ingress\";",
            &["crate::ingress"]
        )
        .is_empty()
    );
    assert_eq!(
        scan_forbidden_layer_references(
            "use crate :: ingress :: IndexedStreamCoalescer;",
            &["crate::ingress"]
        )
        .len(),
        1
    );

    let src_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("src");
    let rules: &[(&str, &[&str])] = &[
        (
            "ports",
            &[
                "crate::domain",
                "crate::app",
                "crate::ingress",
                "super::domain",
                "super::app",
                "super::ingress",
            ],
        ),
        (
            "domain",
            &[
                "crate::app",
                "crate::ingress",
                "super::app",
                "super::ingress",
            ],
        ),
        ("app", &["crate::ingress", "super::ingress"]),
    ];

    let mut violations = Vec::new();
    for &(layer, forbidden) in rules {
        let layer_dir = src_dir.join(layer);
        let mut files = Vec::new();
        collect_rs_files(&layer_dir, &mut files);
        assert!(!files.is_empty(), "控制面分层目录 {layer} 不能为空");
        for file in files {
            let content = fs::read_to_string(&file)
                .unwrap_or_else(|err| panic!("无法读取 {}: {err}", file.display()));
            for (line, pattern) in scan_forbidden_layer_references(&content, forbidden) {
                let rel = file.strip_prefix(&src_dir).unwrap_or(&file);
                violations.push(format!(
                    "src/{}:{} 违反单向分层（{} 不得引用上层 {}）",
                    rel.display(),
                    line,
                    layer,
                    pattern
                ));
            }
        }
    }
    assert!(
        violations.is_empty(),
        "Node 控制面 内部目录反向依赖违规：\n{}",
        violations.join("\n")
    );
}

#[test]
fn trust_gate_admits_local_owner_only_with_owner_evidence_and_local_client_kind() {
    let gate = trust::TrustGate::new(0xA1, owner(), Box::new(FixedJwsVerifier));
    assert_eq!(gate.host_boot_id(), 0xA1);
    let (test_read, write_tok) = trust::mint_verified_tokens_for_test(3);
    assert_eq!(test_read.auth_generation(), 3);
    assert_eq!(write_tok.auth_generation(), 3);

    let desktop = HelloFrame::current(ClientKind::LocalWorkbench);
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
    let cli = HelloFrame::current(ClientKind::LocalAdminCli);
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
    // 本机通道上自报远程或未知客户端形态均必须失败关闭拒绝。
    for bad_kind in [ClientKind::RemoteSessionClient, ClientKind::Unknown] {
        assert_eq!(
            gate.admit_local(&HelloFrame::current(bad_kind), &same_user)
                .err(),
            Some(ContractErrorCategory::Unauthorized)
        );
        assert_eq!(
            gate.admit_local(
                &HelloFrame::current(bad_kind),
                &trust::LocalPeerEvidence::InProcessChannel
            )
            .err(),
            Some(ContractErrorCategory::Unauthorized)
        );
    }
    assert!(trust::OsUserId::new("  ").is_none());

    // 远程通道收到 Unknown 客户端形态即使签名有效也必须拒绝准入。
    assert_eq!(
        gate.approve_pairing(
            cli_grant.admin_token().unwrap_or_else(|| unreachable!()),
            trust::PairedDevice {
                device_id: "phone-unk".to_owned(),
                kind: trust::PairedDeviceKind::Client,
                public_key: vec![1, 2, 3],
            },
        ),
        Ok(())
    );
    assert_eq!(
        gate.admit_remote(
            &HelloFrame::current(ClientKind::Unknown),
            &assertion("phone-unk", "valid-jws")
        )
        .err(),
        Some(ContractErrorCategory::Unauthorized)
    );

    let policy = session_hub::SessionResourcePolicy::default();
    assert_eq!(policy.idle_reclaim_seconds, 1800);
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
fn paired_gate() -> (trust::TrustGate, trust::ConnectionGrant) {
    let gate = trust::TrustGate::new(0xA1, owner(), Box::new(FixedJwsVerifier));
    let Ok(local) = gate.admit_local(
        &HelloFrame::current(ClientKind::LocalWorkbench),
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
    let external = HelloFrame::current(ClientKind::RemoteSessionClient);
    let relay_hello = HelloFrame::current(ClientKind::RemoteNotifierRelay);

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
            &HelloFrame::current(ClientKind::LocalWorkbench),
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
    let external = HelloFrame::current(ClientKind::RemoteSessionClient);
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
        &HelloFrame::current(ClientKind::LocalAdminCli),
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
            &HelloFrame::current(ClientKind::RemoteSessionClient),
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
    let mut coalescer = ingress::IndexedStreamCoalescer::with_max_bytes(64);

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
        ingress::CoalesceOutcome::Buffered
    );
    assert_eq!(
        coalescer.push(s2, DeltaMergeMode::Append, "World".to_owned()),
        ingress::CoalesceOutcome::Buffered
    );
    assert_eq!(
        coalescer.push(s3, DeltaMergeMode::Replace, "running_v1".to_owned()),
        ingress::CoalesceOutcome::Buffered
    );
    assert_eq!(
        coalescer.push(s4, DeltaMergeMode::Append, "Auriga!".to_owned()),
        ingress::CoalesceOutcome::Buffered
    );
    assert_eq!(
        coalescer.push(s5, DeltaMergeMode::Append, "!".to_owned()),
        ingress::CoalesceOutcome::Buffered
    );
    assert_eq!(
        coalescer.push(s6, DeltaMergeMode::Replace, "done".to_owned()),
        ingress::CoalesceOutcome::Buffered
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
        ingress::CoalesceOutcome::Buffered
    );
    let Ok(s8) = seq.assign_new_anchor() else {
        return;
    };
    let oversized = "x".repeat(80);
    let outcome = coalescer.push(s8, DeltaMergeMode::Append, oversized);
    assert_eq!(
        outcome,
        ingress::CoalesceOutcome::Lagged(auriga_protocol::StreamLaggedNotice {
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
    let mut coalescer = ingress::IndexedStreamCoalescer::with_max_bytes(1024);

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
    let mut coalescer = ingress::IndexedStreamCoalescer::with_max_bytes(8);

    let Ok(big) = seq.assign_new_anchor() else {
        return;
    };
    // 空闲连接上的单个超限帧不是慢连接积压，不得触发 StreamLagged。
    assert_eq!(
        coalescer.push(big, DeltaMergeMode::Append, "x".repeat(32)),
        ingress::CoalesceOutcome::Buffered
    );
    assert_eq!(coalescer.pending_len(), 1);

    // 已有积压时再超限才判定为慢连接并清空。
    let Ok(next) = seq.assign_new_anchor() else {
        return;
    };
    assert!(matches!(
        coalescer.push(next, DeltaMergeMode::Append, "y".to_owned()),
        ingress::CoalesceOutcome::Lagged(_)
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
    let mut coalescer = ingress::IndexedStreamCoalescer::with_max_bytes(1024);

    let Ok(old_gen_frame) = seq.assign_new_anchor() else {
        return;
    };
    assert_eq!(
        coalescer.push(old_gen_frame, DeltaMergeMode::Append, "old".to_owned()),
        ingress::CoalesceOutcome::Buffered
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
        ingress::CoalesceOutcome::GenerationReset {
            previous_generation: generation(1),
            dropped_frames: 1,
        }
    );

    let batch = coalescer.drain();
    assert_eq!(batch.len(), 1);
    assert_eq!(batch[0].payload, "new");
    assert_eq!(batch[0].stamp.generation(), generation(2));
}

#[test]
fn indexed_stream_coalescer_clear_drops_buffered_frames_and_resets_bytes() {
    let allocator = session_hub::TimelineGenerationAllocator::new(BOOT);
    let Ok(mut recovery) = session_hub::SessionEventSequencer::recover(fresh_session(), &allocator)
    else {
        return;
    };
    let seq = &mut recovery.sequencer;
    let mut coalescer = ingress::IndexedStreamCoalescer::with_max_bytes(1024);

    let Ok(f1) = seq.upsert_keyed_item("k1") else {
        return;
    };
    let Ok(f2) = seq.upsert_keyed_item("k2") else {
        return;
    };
    assert_eq!(
        coalescer.push(f1, DeltaMergeMode::Append, "stale-one".to_owned()),
        ingress::CoalesceOutcome::Buffered
    );
    assert_eq!(
        coalescer.push(f2, DeltaMergeMode::Replace, "stale-two".to_owned()),
        ingress::CoalesceOutcome::Buffered
    );
    assert_eq!(coalescer.pending_len(), 2);
    assert!(coalescer.buffered_bytes() > 0);

    // 收到 StreamReset 换代通知时调用 clear()，必须彻底释放旧代际预积压帧与字节计数器，绝不泄漏给新代际。
    coalescer.clear();
    assert_eq!(coalescer.pending_len(), 0);
    assert_eq!(coalescer.buffered_bytes(), 0);
    assert!(coalescer.drain().is_empty());

    let Ok(_) = seq.advance_generation(&allocator) else {
        return;
    };
    let Ok(fresh_frame) = seq.upsert_keyed_item("k1") else {
        return;
    };
    assert_eq!(
        coalescer.push(
            fresh_frame,
            DeltaMergeMode::Append,
            "fresh-after-reset".to_owned()
        ),
        ingress::CoalesceOutcome::Buffered
    );
    let batch = coalescer.drain();
    assert_eq!(batch.len(), 1);
    assert_eq!(batch[0].stamp.generation(), generation(2));
    assert_eq!(batch[0].payload, "fresh-after-reset");
}

#[test]
fn in_memory_control_store_enforces_workspace_contracts() {
    use crate::ports::control_store::{
        ControlStore, ControlStoreError, InMemoryControlStore, StoreReadiness, WorkspaceRecord,
    };

    let store = InMemoryControlStore::new();
    assert_eq!(store.readiness(), Ok(StoreReadiness { schema_version: 9 }));

    let ws1 = WorkspaceRecord {
        workspace_id: "ws-1".to_owned(),
        canonical_path: "D:/work/alpha".to_owned(),
        display_name: "Alpha".to_owned(),
        created_at_ms: 100,
    };
    assert_eq!(store.register_workspace(ws1.clone()), Ok(ws1.clone()));

    // 同路径换 ID 应幂等返回已有工作区。
    let ws1_dup_path = WorkspaceRecord {
        workspace_id: "ws-other".to_owned(),
        canonical_path: "D:/work/alpha".to_owned(),
        display_name: "Ignored".to_owned(),
        created_at_ms: 200,
    };
    assert_eq!(store.register_workspace(ws1_dup_path), Ok(ws1.clone()));

    // 同 ID 换路径应返回 AlreadyExists。
    let ws1_conflict = WorkspaceRecord {
        workspace_id: "ws-1".to_owned(),
        canonical_path: "D:/work/beta".to_owned(),
        display_name: "Conflict".to_owned(),
        created_at_ms: 300,
    };
    assert!(matches!(
        store.register_workspace(ws1_conflict),
        Err(ControlStoreError::AlreadyExists(_))
    ));

    // 空输入校验。
    let ws_blank = WorkspaceRecord {
        workspace_id: "  ".to_owned(),
        canonical_path: "D:/work/gamma".to_owned(),
        display_name: "Gamma".to_owned(),
        created_at_ms: 300,
    };
    assert!(matches!(
        store.register_workspace(ws_blank),
        Err(ControlStoreError::InvalidInput(_))
    ));

    assert_eq!(store.get_workspace("ws-1"), Ok(Some(ws1)));
    assert_eq!(store.list_workspaces().map(|v| v.len()), Ok(1));
}

#[test]
fn in_memory_control_store_enforces_session_contracts_and_error_mapping() {
    use crate::ports::control_store::{
        ControlStore, ControlStoreError, InMemoryControlStore, SessionRecord, WorkspaceRecord,
    };

    let store = InMemoryControlStore::new();
    let ws1 = WorkspaceRecord {
        workspace_id: "ws-1".to_owned(),
        canonical_path: "D:/work/alpha".to_owned(),
        display_name: "Alpha".to_owned(),
        created_at_ms: 100,
    };
    assert_eq!(store.register_workspace(ws1.clone()), Ok(ws1));

    // 引用不存在的工作区应返回 NotFound。
    let orphan_session = SessionRecord {
        session_id: "s-orphan".to_owned(),
        workspace_id: "ws-missing".to_owned(),
        harness_id: "codex".to_owned(),
        native_session_id: None,
        title: None,
        archived: false,
        git_branch: None,
        is_worktree: false,
        worktree_path: None,
        worktree_cleaned: false,
        created_at_ms: 10,
        updated_at_ms: 10,
    };
    assert!(matches!(
        store.create_session(orphan_session),
        Err(ControlStoreError::NotFound(_))
    ));

    let s1 = SessionRecord {
        session_id: "s-1".to_owned(),
        workspace_id: "ws-1".to_owned(),
        harness_id: "codex".to_owned(),
        native_session_id: None,
        title: Some("First".to_owned()),
        archived: false,
        git_branch: None,
        is_worktree: false,
        worktree_path: None,
        worktree_cleaned: false,
        created_at_ms: 10,
        updated_at_ms: 10,
    };
    let s2 = SessionRecord {
        session_id: "s-2".to_owned(),
        workspace_id: "ws-1".to_owned(),
        harness_id: "codex".to_owned(),
        native_session_id: Some("native-2".to_owned()),
        title: None,
        archived: true,
        git_branch: None,
        is_worktree: false,
        worktree_path: None,
        worktree_cleaned: false,
        created_at_ms: 20,
        updated_at_ms: 50,
    };
    assert_eq!(store.create_session(s1.clone()), Ok(s1));
    assert_eq!(store.create_session(s2.clone()), Ok(s2));

    assert_eq!(store.list_sessions(false).map(|v| v.len()), Ok(1));
    assert_eq!(store.list_sessions(true).map(|v| v.len()), Ok(2));

    let updated = store
        .update_session_title("s-1", Some("Renamed".to_owned()), 99)
        .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(updated.title.as_deref(), Some("Renamed"));
    assert_eq!(updated.updated_at_ms, 99);
    assert!(matches!(
        store.update_session_title("missing", None, 100),
        Err(ControlStoreError::NotFound(_))
    ));

    assert_eq!(
        ContractErrorCategory::from(ControlStoreError::Unavailable("down".to_owned())),
        ContractErrorCategory::InternalUnavailable
    );
    assert_eq!(
        ContractErrorCategory::from(ControlStoreError::AlreadyExists("dup".to_owned())),
        ContractErrorCategory::InvalidRequest
    );

    let bound = store
        .bind_native_session_id("s-1", "native-bound-1", 120)
        .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(bound.native_session_id.as_deref(), Some("native-bound-1"));
    assert_eq!(bound.updated_at_ms, 120);
    assert!(matches!(
        store.bind_native_session_id("s-1", "  ", 121),
        Err(ControlStoreError::InvalidInput(_))
    ));
}

#[allow(clippy::too_many_lines)]
mod runtime_tests {
    mod greeting_window;

    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
    use std::time::{Duration, Instant};

    use auriga_protocol::{
        ClientFrame, CommandOutcome, CommandPayload, CommandResponse, ContractErrorCategory,
        DeltaMergeMode, DisconnectReason, HelloFrame, PROTOCOL_VERSION, ServerFrame,
        SessionCancelParams, SessionCreateParams, SessionPromptParams, StreamResumeCursor,
        SubscriptionCloseReason, SubscriptionTarget, TimelineDelta, TimelineEventStamp,
        TimelineGeneration, TimelineItemKind, WatchTopic,
    };
    use tokio::sync::{Notify, mpsc};
    use tokio_util::sync::CancellationToken;

    use crate::app::{AppConfig, ControlPlaneApp};
    use crate::domain::session_hub::SessionResourcePolicy;
    use crate::domain::trust::{
        LocalPeerEvidence, OsUserId, PairedDevice, PairedDeviceKind, RejectAllDeviceSignatures,
        TrustGate,
    };
    use crate::ingress::{
        ConnectionRegistry, HANDSHAKE_TIMEOUT, IngressPeerAuth,
        MAX_CONCURRENT_SUBSCRIPTIONS_PER_CONN, MAX_IN_FLIGHT_COMMANDS_PER_CONN,
        open_in_process_channel, serve_connection,
    };
    use crate::ports::control_store::{ControlStore, InMemoryControlStore};
    use crate::ports::harness::{
        BoxFuture, HarnessLaunchSpec, HarnessPort, HarnessSessionHandle, HarnessStreamEvent,
        OpenedHarnessSession,
    };
    use crate::ports::snapshot::{
        SnapshotRecoverySource, SnapshotRecoveryState, SnapshotWriteSink,
    };

    struct StaticRecovery(SnapshotRecoveryState);

    impl SnapshotRecoverySource for StaticRecovery {
        fn recovery_state(&self, _root_session_id: &str) -> SnapshotRecoveryState {
            self.0
        }
    }

    struct BlockingGateSnapshotSink {
        blocked: Arc<AtomicBool>,
        active_calls: AtomicUsize,
        delta_calls: AtomicUsize,
        flush_calls: AtomicUsize,
    }

    impl BlockingGateSnapshotSink {
        fn new(blocked: Arc<AtomicBool>) -> Self {
            Self {
                blocked,
                active_calls: AtomicUsize::new(0),
                delta_calls: AtomicUsize::new(0),
                flush_calls: AtomicUsize::new(0),
            }
        }
    }

    impl SnapshotWriteSink for BlockingGateSnapshotSink {
        fn mark_session_active(&self, _root_session_id: &str) {
            self.active_calls.fetch_add(1, Ordering::Relaxed);
        }

        fn append_delta(
            &self,
            _root_session_id: &str,
            _stamp: TimelineEventStamp,
            _merge_mode: DeltaMergeMode,
            _delta: TimelineDelta,
        ) {
            // 即使后台写入管线被测试门闩阻塞，控制面侧的 append_delta 也必须非阻塞立即返回。
            let _is_blocked = self.blocked.load(Ordering::Acquire);
            self.delta_calls.fetch_add(1, Ordering::Relaxed);
        }

        fn flush_session_clean(&self, _root_session_id: &str) {
            self.flush_calls.fetch_add(1, Ordering::Relaxed);
        }
    }

    enum FakeMode {
        /// 每次 prompt 发出指定条数 Delta 并结束回合。
        EmitAndFinish { count: usize },
        /// 挂起 prompt 响应直至被显式取消或释放门闩。
        HangPromptUntilRelease { release: Arc<Notify> },
        /// prompt 立即返回，持续流式发射直至 cancel。
        StreamUntilCancel,
    }

    struct FakeHarnessSession {
        mode: Arc<FakeMode>,
        events_tx: mpsc::Sender<HarnessStreamEvent>,
        cancelled: Arc<AtomicBool>,
        shutdown_called: Arc<AtomicBool>,
    }

    impl HarnessSessionHandle for FakeHarnessSession {
        fn prompt(
            &self,
            text: &str,
            _attachment_blob_ids: &[String],
        ) -> BoxFuture<'_, Result<(), ContractErrorCategory>> {
            let mode = Arc::clone(&self.mode);
            let tx = self.events_tx.clone();
            let text_owned = text.to_owned();
            let cancelled = Arc::clone(&self.cancelled);
            Box::pin(async move {
                match &*mode {
                    FakeMode::EmitAndFinish { count } => {
                        let count = *count;
                        tokio::spawn(async move {
                            for i in 0..count {
                                let key = if i % 2 == 0 { "msg_a" } else { "tool_b" };
                                let merge = if i % 2 == 0 {
                                    DeltaMergeMode::Append
                                } else {
                                    DeltaMergeMode::Replace
                                };
                                let _ = tx
                                    .send(HarnessStreamEvent::Delta {
                                        background: false,
                                        display: None,
                                        item_key: key.to_owned(),
                                        subagent_session_id: None,
                                        kind: if i % 2 == 0 {
                                            TimelineItemKind::AssistantMessage
                                        } else {
                                            TimelineItemKind::ToolCall
                                        },
                                        is_complete: i + 1 == count,
                                        merge_mode: merge,
                                        text_delta: Some(format!("[{text_owned}:{i}]")),
                                    })
                                    .await;
                            }
                            let _ = tx
                                .send(HarnessStreamEvent::TurnFinished {
                                    stop_reason: "end_turn".to_owned(),
                                })
                                .await;
                        });
                        Ok(())
                    }
                    FakeMode::HangPromptUntilRelease { release } => {
                        release.notified().await;
                        let _ = tx
                            .send(HarnessStreamEvent::TurnFinished {
                                stop_reason: "end_turn".to_owned(),
                            })
                            .await;
                        Ok(())
                    }
                    FakeMode::StreamUntilCancel => {
                        tokio::spawn(async move {
                            for i in 0..50_usize {
                                if cancelled.load(Ordering::Acquire) {
                                    let _ = tx
                                        .send(HarnessStreamEvent::TurnFinished {
                                            stop_reason: "cancelled".to_owned(),
                                        })
                                        .await;
                                    return;
                                }
                                let _ = tx
                                    .send(HarnessStreamEvent::Delta {
                                        background: false,
                                        display: None,
                                        item_key: format!("chunk_{i}"),
                                        subagent_session_id: None,
                                        kind: TimelineItemKind::AssistantMessage,
                                        is_complete: false,
                                        merge_mode: DeltaMergeMode::Append,
                                        text_delta: Some("x".repeat(48)),
                                    })
                                    .await;
                                tokio::time::sleep(Duration::from_millis(5)).await;
                            }
                            let _ = tx
                                .send(HarnessStreamEvent::TurnFinished {
                                    stop_reason: "end_turn".to_owned(),
                                })
                                .await;
                        });
                        Ok(())
                    }
                }
            })
        }

        fn cancel(&self) -> BoxFuture<'_, Result<(), ContractErrorCategory>> {
            let cancelled = Arc::clone(&self.cancelled);
            let tx = self.events_tx.clone();
            Box::pin(async move {
                cancelled.store(true, Ordering::Release);
                let _ = tx
                    .send(HarnessStreamEvent::TurnFinished {
                        stop_reason: "cancelled".to_owned(),
                    })
                    .await;
                Ok(())
            })
        }

        fn shutdown(&self) -> BoxFuture<'_, Result<(), ContractErrorCategory>> {
            let shutdown_called = Arc::clone(&self.shutdown_called);
            Box::pin(async move {
                shutdown_called.store(true, Ordering::Release);
                Ok(())
            })
        }
    }

    struct FakeHarnessPort {
        mode: Arc<FakeMode>,
        start_calls: AtomicUsize,
        resume_calls: AtomicUsize,
    }

    impl FakeHarnessPort {
        fn new(mode: FakeMode) -> Self {
            Self {
                mode: Arc::new(mode),
                start_calls: AtomicUsize::new(0),
                resume_calls: AtomicUsize::new(0),
            }
        }
    }

    impl HarnessPort for FakeHarnessPort {
        fn start_session(
            &self,
            _spec: HarnessLaunchSpec,
        ) -> BoxFuture<'_, Result<OpenedHarnessSession, ContractErrorCategory>> {
            let calls = self.start_calls.fetch_add(1, Ordering::Relaxed) + 1;
            let mode = Arc::clone(&self.mode);
            Box::pin(async move {
                let (tx, rx) = mpsc::channel(128);
                let handle = Arc::new(FakeHarnessSession {
                    mode,
                    events_tx: tx,
                    cancelled: Arc::new(AtomicBool::new(false)),
                    shutdown_called: Arc::new(AtomicBool::new(false)),
                });
                Ok(OpenedHarnessSession {
                    native_session_id: Some(format!("native-{calls}")),
                    handle,
                    events: rx,

                    session_capabilities: None,

                    initial_model: None,

                    initial_permission_mode: None,
                    initial_session_options: std::collections::BTreeMap::new(),
                })
            })
        }

        fn resume_session(
            &self,
            _spec: HarnessLaunchSpec,
            native_session_id: String,
        ) -> BoxFuture<'_, Result<OpenedHarnessSession, ContractErrorCategory>> {
            self.resume_calls.fetch_add(1, Ordering::Relaxed);
            let mode = Arc::clone(&self.mode);
            Box::pin(async move {
                let (tx, rx) = mpsc::channel(128);
                let handle = Arc::new(FakeHarnessSession {
                    mode,
                    events_tx: tx,
                    cancelled: Arc::new(AtomicBool::new(false)),
                    shutdown_called: Arc::new(AtomicBool::new(false)),
                });
                Ok(OpenedHarnessSession {
                    native_session_id: Some(native_session_id),
                    handle,
                    events: rx,

                    session_capabilities: None,

                    initial_model: None,

                    initial_permission_mode: None,
                    initial_session_options: std::collections::BTreeMap::new(),
                })
            })
        }
    }

    // 同一执行体握手前只有目录承诺，握手后已明确不支持。即使驱动会返回同一错误，
    // 也不能提前分配序号或调用执行登记，下一条合法发言应拿到第一个运行号。
    #[tokio::test]
    async fn dbnd_007_unavailable_at_open_never_admits_execution() {
        use crate::domain::session_hub::SessionHub;
        use auriga_protocol::{HarnessCapabilities, ReviewTargetWire};

        struct CatalogOnly(FakeHarnessPort);
        impl HarnessPort for CatalogOnly {
            fn capabilities(&self, _: &str) -> BoxFuture<'_, HarnessCapabilities> {
                Box::pin(async {
                    HarnessCapabilities {
                        supports_review: true,
                        supports_effort: true,
                        supported_efforts: vec!["high".into()],
                        ..Default::default()
                    }
                })
            }
            fn start_session(
                &self,
                spec: HarnessLaunchSpec,
            ) -> BoxFuture<'_, Result<OpenedHarnessSession, ContractErrorCategory>> {
                Box::pin(async move {
                    let mut opened = self.0.start_session(spec).await?;
                    opened.session_capabilities = Some(HarnessCapabilities::default());
                    Ok(opened)
                })
            }
            fn resume_session(
                &self,
                spec: HarnessLaunchSpec,
                native: String,
            ) -> BoxFuture<'_, Result<OpenedHarnessSession, ContractErrorCategory>> {
                self.0.resume_session(spec, native)
            }
        }

        for review in [true, false] {
            let sink = Arc::new(BlockingGateSnapshotSink::new(Arc::new(AtomicBool::new(
                false,
            ))));
            let driver = Arc::new(CatalogOnly(FakeHarnessPort::new(FakeMode::EmitAndFinish {
                count: 0,
            })));
            let hub = SessionHub::new(
                0xF00D,
                SessionResourcePolicy::standard(),
                64,
                Arc::new(InMemoryControlStore::default()),
                Arc::new(StaticRecovery(super::fresh_session())),
                sink.clone(),
                driver.clone(),
            );
            let created = hub
                .create_session(
                    env!("CARGO_MANIFEST_DIR").to_owned(),
                    "codex".to_owned(),
                    None,
                )
                .await
                .unwrap_or_else(|e| unreachable!("create: {e:?}"));
            let sid = &created.session_id;
            let error = if review {
                hub.review_session(sid, ReviewTargetWire::UncommittedChanges)
                    .await
                    .err()
            } else {
                hub.prompt_session_with_effort(
                    sid,
                    "input".into(),
                    vec![],
                    Some("high".into()),
                    "owner".into(),
                )
                .await
                .err()
            };
            assert_eq!(error, Some(ContractErrorCategory::CapabilityUnsupported));
            assert_eq!(driver.0.start_calls.load(Ordering::Relaxed), 1);
            assert_eq!(sink.active_calls.load(Ordering::Relaxed), 0);
            assert_eq!(sink.delta_calls.load(Ordering::Relaxed), 0);
            let accepted = hub
                .prompt_session(sid, "next".into(), vec![], "owner".into())
                .await
                .unwrap_or_else(|e| unreachable!("prompt: {e:?}"));
            assert_eq!(accepted.run_id, format!("run_{sid}_1"));
            assert_eq!(sink.active_calls.load(Ordering::Relaxed), 1);
            assert_eq!(driver.0.start_calls.load(Ordering::Relaxed), 1);
        }
    }

    type TestAppBundle = (
        Arc<ControlPlaneApp>,
        Arc<ConnectionRegistry>,
        Arc<FakeHarnessPort>,
        Arc<BlockingGateSnapshotSink>,
        Arc<InMemoryControlStore>,
    );

    fn build_test_app(
        mode: FakeMode,
        recovery: SnapshotRecoveryState,
        replay_cap: usize,
        coalescer_bytes: usize,
    ) -> TestAppBundle {
        build_test_app_with_verifier(
            mode,
            recovery,
            replay_cap,
            coalescer_bytes,
            Box::new(RejectAllDeviceSignatures),
        )
    }

    fn build_test_app_with_verifier(
        mode: FakeMode,
        recovery: SnapshotRecoveryState,
        replay_cap: usize,
        coalescer_bytes: usize,
        verifier: Box<dyn crate::domain::trust::DeviceSignatureVerifier>,
    ) -> TestAppBundle {
        let owner_id = OsUserId::new("owner-1000").unwrap_or_else(|| unreachable!());
        let trust = Arc::new(TrustGate::new(0xB007, owner_id, verifier));
        let control_store = Arc::new(InMemoryControlStore::new());
        let rec = Arc::new(StaticRecovery(recovery));
        let sink = Arc::new(BlockingGateSnapshotSink::new(Arc::new(AtomicBool::new(
            false,
        ))));
        let harness = Arc::new(FakeHarnessPort::new(mode));
        let mut cfg = AppConfig::new("node-test");
        cfg.policy = SessionResourcePolicy::standard();
        cfg.replay_ring_capacity = replay_cap;
        cfg.stream_coalescer_max_bytes = coalescer_bytes;
        let app = Arc::new(ControlPlaneApp::new(
            cfg,
            trust,
            control_store.clone(),
            rec,
            sink.clone(),
            harness.clone(),
        ));
        let registry = ConnectionRegistry::new();
        (app, registry, harness, sink, control_store)
    }

    #[tokio::test]
    async fn sess_002_capability_tokens_block_unauthorized_actions_and_idempotency_conflicts() {
        struct AllowVerifier;
        impl crate::domain::trust::DeviceSignatureVerifier for AllowVerifier {
            fn verify(&self, _pk: &[u8], _a: &auriga_protocol::DeviceAssertion) -> bool {
                true
            }
        }
        let (app, registry, harness, _sink, _store) = build_test_app_with_verifier(
            FakeMode::EmitAndFinish { count: 2 },
            super::fresh_session(),
            64,
            1024 * 1024,
            Box::new(AllowVerifier),
        );
        let shutdown = CancellationToken::new();

        // 1. LocalAdmin 通道：允许 HostStatus/HostDoctor，禁止任何会话读写与订阅。
        let (adm_tx, adm_rx) = mpsc::channel(32);
        let (adm_out_tx, mut adm_out_rx) = mpsc::channel(32);
        let owner_id = OsUserId::new("owner-1000").unwrap_or_else(|| unreachable!());
        tokio::spawn(serve_connection(
            Arc::clone(&app),
            Arc::clone(&registry),
            IngressPeerAuth::Local(LocalPeerEvidence::OsPeerCredential(owner_id.clone())),
            adm_rx,
            adm_out_tx,
            shutdown.child_token(),
        ));

        assert!(
            adm_tx
                .send(ClientFrame::Hello {
                    hello: HelloFrame::current(auriga_protocol::ClientKind::LocalAdminCli),
                    device_assertion: None,
                })
                .await
                .is_ok()
        );
        assert!(matches!(
            adm_out_rx.recv().await,
            Some(ServerFrame::Welcome { welcome }) if welcome.granted_scope == auriga_protocol::AccessScope::LocalAdmin
        ));

        for (rid, cmd) in [
            (
                "adm-1",
                CommandPayload::HostStatus(auriga_protocol::EmptyCommandParams {}),
            ),
            (
                "adm-2",
                CommandPayload::HostDoctor(auriga_protocol::EmptyCommandParams {}),
            ),
        ] {
            let _ = adm_tx
                .send(ClientFrame::Command {
                    request_id: rid.to_owned(),
                    command: cmd,
                })
                .await;
            assert!(matches!(
                adm_out_rx.recv().await,
                Some(ServerFrame::CommandResult {
                    outcome: CommandOutcome::Ok { .. },
                    ..
                })
            ));
        }

        for (rid, cmd) in [
            (
                "adm-bad-1",
                CommandPayload::SessionCreate(SessionCreateParams {
                    workspace_path: "D:/repo".to_owned(),
                    harness_id: "codex".to_owned(),
                    title: None,
                    model: None,
                    permission_mode: None,
                    use_worktree: None,
                    base_branch: None,
                    new_branch: None,
                    session_options: std::collections::BTreeMap::new(),
                }),
            ),
            (
                "adm-bad-2",
                CommandPayload::SessionPrompt(SessionPromptParams {
                    session_id: "s1".to_owned(),
                    text: "hi".to_owned(),
                    attachment_blob_ids: vec![],
                    effort: None,
                    turn_options: std::collections::BTreeMap::new(),
                }),
            ),
            (
                "adm-bad-3",
                CommandPayload::SessionCancel(SessionCancelParams {
                    session_id: "s1".to_owned(),
                }),
            ),
        ] {
            let _ = adm_tx
                .send(ClientFrame::Command {
                    request_id: rid.to_owned(),
                    command: cmd,
                })
                .await;
            assert!(matches!(
                adm_out_rx.recv().await,
                Some(ServerFrame::CommandResult {
                    outcome: CommandOutcome::Err {
                        category: ContractErrorCategory::Unauthorized,
                        ..
                    },
                    ..
                })
            ));
        }
        assert_eq!(harness.start_calls.load(Ordering::Relaxed), 0);

        for (sid, target) in [
            (
                "sub-adm-1",
                SubscriptionTarget::Watch {
                    topic: WatchTopic::SessionsSummary,
                },
            ),
            (
                "sub-adm-2",
                SubscriptionTarget::CursorStream {
                    stream_id: "s1".to_owned(),
                    resume_cursor: None,
                },
            ),
        ] {
            let _ = adm_tx
                .send(ClientFrame::Subscribe {
                    subscription_id: sid.to_owned(),
                    target,
                })
                .await;
            assert!(matches!(
                adm_out_rx.recv().await,
                Some(ServerFrame::SubscriptionRejected {
                    category: ContractErrorCategory::Unauthorized,
                    ..
                })
            ));
        }

        // 2. RemoteNotifier 模拟授权连接：仅可订阅 AttentionDigest，禁止会话操作与其他 WatchTopic。
        let notifier_grant = {
            let local = app
                .trust()
                .admit_local(
                    &HelloFrame::current(auriga_protocol::ClientKind::LocalAdminCli),
                    &LocalPeerEvidence::OsPeerCredential(owner_id),
                )
                .unwrap_or_else(|e| unreachable!("{e:?}"));
            let _ = app.trust().approve_pairing(
                local.admin_token().unwrap_or_else(|| unreachable!()),
                PairedDevice {
                    device_id: "relay-1".to_owned(),
                    kind: PairedDeviceKind::Notifier {
                        notifier_scope_id: 7,
                    },
                    public_key: vec![1],
                },
            );
            app.trust()
                .admit_remote(
                    &HelloFrame::current(auriga_protocol::ClientKind::RemoteNotifierRelay),
                    &auriga_protocol::DeviceAssertion {
                        device_id: "relay-1".to_owned(),
                        compact_jws: "ok".to_owned(),
                    },
                )
                .unwrap_or_else(|_| unreachable!())
        };
        let (not_tx, not_rx) = mpsc::channel(16);
        let (not_out_tx, mut not_out_rx) = mpsc::channel(16);
        tokio::spawn(serve_connection(
            Arc::clone(&app),
            Arc::clone(&registry),
            IngressPeerAuth::PreAuthorized(notifier_grant),
            not_rx,
            not_out_tx,
            shutdown.child_token(),
        ));
        let _ = not_tx
            .send(ClientFrame::Hello {
                hello: HelloFrame::current(auriga_protocol::ClientKind::RemoteNotifierRelay),
                device_assertion: None,
            })
            .await;
        assert!(matches!(
            not_out_rx.recv().await,
            Some(ServerFrame::Welcome { .. })
        ));
        for topic in [
            WatchTopic::HostStatus,
            WatchTopic::PairedDevices,
            WatchTopic::SessionsSummary,
        ] {
            let _ = not_tx
                .send(ClientFrame::Subscribe {
                    subscription_id: format!("not-{topic:?}"),
                    target: SubscriptionTarget::Watch { topic },
                })
                .await;
            assert!(matches!(
                not_out_rx.recv().await,
                Some(ServerFrame::SubscriptionRejected {
                    category: ContractErrorCategory::Unauthorized,
                    ..
                })
            ));
        }

        // 3. LocalOwner 通道正常创建并校验同 request_id 异参数幂等冲突。
        let (own_tx, mut own_rx) = open_in_process_channel(
            Arc::clone(&app),
            Arc::clone(&registry),
            shutdown.child_token(),
        );
        let _ = own_tx
            .send(ClientFrame::Hello {
                hello: HelloFrame::current(auriga_protocol::ClientKind::LocalWorkbench),
                device_assertion: None,
            })
            .await;
        assert!(matches!(
            own_rx.recv().await,
            Some(ServerFrame::Welcome { welcome }) if welcome.granted_scope == auriga_protocol::AccessScope::LocalOwner
        ));
        let _ = own_tx
            .send(ClientFrame::Command {
                request_id: "dup-req".to_owned(),
                command: CommandPayload::SessionCreate(SessionCreateParams {
                    workspace_path: "D:/repo".to_owned(),
                    harness_id: "codex".to_owned(),
                    title: Some("one".to_owned()),
                    model: None,
                    permission_mode: None,
                    use_worktree: None,
                    base_branch: None,
                    new_branch: None,
                    session_options: std::collections::BTreeMap::new(),
                }),
            })
            .await;
        assert!(matches!(
            own_rx.recv().await,
            Some(ServerFrame::CommandResult {
                outcome: CommandOutcome::Ok { .. },
                ..
            })
        ));
        let _ = own_tx
            .send(ClientFrame::Command {
                request_id: "dup-req".to_owned(),
                command: CommandPayload::SessionCreate(SessionCreateParams {
                    workspace_path: "D:/repo-other".to_owned(),
                    harness_id: "codex".to_owned(),
                    title: Some("two".to_owned()),
                    model: None,
                    permission_mode: None,
                    use_worktree: None,
                    base_branch: None,
                    new_branch: None,
                    session_options: std::collections::BTreeMap::new(),
                }),
            })
            .await;
        assert!(matches!(
            own_rx.recv().await,
            Some(ServerFrame::CommandResult {
                outcome: CommandOutcome::Err {
                    category: ContractErrorCategory::InvalidRequest,
                    ..
                },
                ..
            })
        ));

        // 4. 本机 OsPeerCredential 通道故意伪装自报 ClientKind::LocalWorkbench 时仅授予 LocalAdmin，禁止会话操作。
        let (spoof_tx, spoof_rx) = mpsc::channel(16);
        let (spoof_out_tx, mut spoof_out_rx) = mpsc::channel(16);
        let spoof_owner = OsUserId::new("owner-1000").unwrap_or_else(|| unreachable!());
        tokio::spawn(serve_connection(
            Arc::clone(&app),
            Arc::clone(&registry),
            IngressPeerAuth::Local(LocalPeerEvidence::OsPeerCredential(spoof_owner)),
            spoof_rx,
            spoof_out_tx,
            shutdown.child_token(),
        ));
        let _ = spoof_tx
            .send(ClientFrame::Hello {
                hello: HelloFrame::current(auriga_protocol::ClientKind::LocalWorkbench),
                device_assertion: None,
            })
            .await;
        assert!(matches!(
            spoof_out_rx.recv().await,
            Some(ServerFrame::Welcome { welcome }) if welcome.granted_scope == auriga_protocol::AccessScope::LocalAdmin
        ));
        let _ = spoof_tx
            .send(ClientFrame::Command {
                request_id: "spoof-create".to_owned(),
                command: CommandPayload::SessionCreate(SessionCreateParams {
                    workspace_path: "D:/repo".to_owned(),
                    harness_id: "codex".to_owned(),
                    title: None,
                    model: None,
                    permission_mode: None,
                    use_worktree: None,
                    base_branch: None,
                    new_branch: None,
                    session_options: std::collections::BTreeMap::new(),
                }),
            })
            .await;
        assert!(matches!(
            spoof_out_rx.recv().await,
            Some(ServerFrame::CommandResult {
                outcome: CommandOutcome::Err {
                    category: ContractErrorCategory::Unauthorized,
                    ..
                },
                ..
            })
        ));
        let _ = spoof_tx
            .send(ClientFrame::Subscribe {
                subscription_id: "spoof-sub".to_owned(),
                target: SubscriptionTarget::CursorStream {
                    stream_id: "s-1".to_owned(),
                    resume_cursor: None,
                },
            })
            .await;
        assert!(matches!(
            spoof_out_rx.recv().await,
            Some(ServerFrame::SubscriptionRejected {
                category: ContractErrorCategory::Unauthorized,
                ..
            })
        ));

        shutdown.cancel();
        app.shutdown_sessions().await;
    }

    #[tokio::test]
    async fn sess_003_enforces_5s_handshake_timeout_non_hello_and_bad_version() {
        assert_eq!(HANDSHAKE_TIMEOUT, Duration::from_secs(5));
        let (app, registry, _, _, _) = build_test_app(
            FakeMode::EmitAndFinish { count: 1 },
            super::fresh_session(),
            64,
            1024 * 1024,
        );
        let shutdown = CancellationToken::new();

        // 1. 静默超时（真实 5s 窗口）
        let (silent_tx, mut silent_rx) = open_in_process_channel(
            Arc::clone(&app),
            Arc::clone(&registry),
            shutdown.child_token(),
        );
        let start = Instant::now();
        let res = silent_rx.recv().await;
        let elapsed = start.elapsed();
        assert!(res.is_none(), "静默超时必须直接断开连接而不发 Welcome");
        assert!(
            elapsed >= Duration::from_millis(4800) && elapsed < Duration::from_secs(7),
            "握手超时计时异常：{elapsed:?}"
        );
        drop(silent_tx);

        // 2. 首帧非 Hello
        let (bad_first_tx, mut bad_first_rx) = open_in_process_channel(
            Arc::clone(&app),
            Arc::clone(&registry),
            shutdown.child_token(),
        );
        let _ = bad_first_tx
            .send(ClientFrame::Command {
                request_id: "r1".to_owned(),
                command: CommandPayload::HostStatus(auriga_protocol::EmptyCommandParams {}),
            })
            .await;
        assert!(matches!(
            bad_first_rx.recv().await,
            Some(ServerFrame::Goodbye {
                reason: DisconnectReason::Unauthorized
            })
        ));

        // 3. 协议主版本不兼容
        let (bad_ver_tx, mut bad_ver_rx) = open_in_process_channel(
            Arc::clone(&app),
            Arc::clone(&registry),
            shutdown.child_token(),
        );
        let _ = bad_ver_tx
            .send(ClientFrame::Hello {
                hello: HelloFrame {
                    protocol_version: PROTOCOL_VERSION + 1,
                    product_version: "0.1.0".to_owned(),
                    client_kind: auriga_protocol::ClientKind::LocalWorkbench,
                    features: vec![],
                },
                device_assertion: None,
            })
            .await;
        assert!(matches!(
            bad_ver_rx.recv().await,
            Some(ServerFrame::Goodbye {
                reason: DisconnectReason::ProtocolIncompatible
            })
        ));

        // 4. Unknown 客户端形态失败关闭
        let (unk_tx, mut unk_rx) = open_in_process_channel(
            Arc::clone(&app),
            Arc::clone(&registry),
            shutdown.child_token(),
        );
        let _ = unk_tx
            .send(ClientFrame::Hello {
                hello: HelloFrame::current(auriga_protocol::ClientKind::Unknown),
                device_assertion: None,
            })
            .await;
        assert!(matches!(
            unk_rx.recv().await,
            Some(ServerFrame::Goodbye {
                reason: DisconnectReason::Unauthorized
            })
        ));

        shutdown.cancel();
    }

    #[tokio::test]
    async fn sess_004_enforces_max_concurrent_subscriptions_and_in_flight_commands() {
        assert_eq!(MAX_CONCURRENT_SUBSCRIPTIONS_PER_CONN, 16);
        assert_eq!(MAX_IN_FLIGHT_COMMANDS_PER_CONN, 16);

        let release = Arc::new(Notify::new());
        let (app, registry, _, _, _) = build_test_app(
            FakeMode::HangPromptUntilRelease {
                release: Arc::clone(&release),
            },
            super::fresh_session(),
            64,
            1024 * 1024,
        );
        let shutdown = CancellationToken::new();
        let (tx, mut rx) = open_in_process_channel(
            Arc::clone(&app),
            Arc::clone(&registry),
            shutdown.child_token(),
        );
        let _ = tx
            .send(ClientFrame::Hello {
                hello: HelloFrame::current(auriga_protocol::ClientKind::LocalWorkbench),
                device_assertion: None,
            })
            .await;
        assert!(matches!(rx.recv().await, Some(ServerFrame::Welcome { .. })));

        // 先创建会话。
        let _ = tx
            .send(ClientFrame::Command {
                request_id: "create-1".to_owned(),
                command: CommandPayload::SessionCreate(SessionCreateParams {
                    workspace_path: "D:/repo".to_owned(),
                    harness_id: "codex".to_owned(),
                    title: None,
                    model: None,
                    permission_mode: None,
                    use_worktree: None,
                    base_branch: None,
                    new_branch: None,
                    session_options: std::collections::BTreeMap::new(),
                }),
            })
            .await;
        let session_id = match rx.recv().await {
            Some(ServerFrame::CommandResult {
                outcome:
                    CommandOutcome::Ok {
                        response: CommandResponse::SessionCreate(res),
                    },
                ..
            }) => res.session_id,
            other => unreachable!("期望 SessionCreate 成功，实际：{other:?}"),
        };

        // 并发订阅上限 16
        for i in 0..16 {
            let _ = tx
                .send(ClientFrame::Subscribe {
                    subscription_id: format!("sub-{i}"),
                    target: SubscriptionTarget::CursorStream {
                        stream_id: session_id.clone(),
                        resume_cursor: None,
                    },
                })
                .await;
        }
        let _ = tx
            .send(ClientFrame::Subscribe {
                subscription_id: "sub-16".to_owned(),
                target: SubscriptionTarget::CursorStream {
                    stream_id: session_id.clone(),
                    resume_cursor: None,
                },
            })
            .await;
        assert!(matches!(
            rx.recv().await,
            Some(ServerFrame::SubscriptionRejected {
                ref subscription_id,
                category: ContractErrorCategory::InvalidRequest,
                ..
            }) if subscription_id == "sub-16"
        ));
        let _ = tx
            .send(ClientFrame::Unsubscribe {
                subscription_id: "sub-0".to_owned(),
            })
            .await;
        assert!(matches!(
            rx.recv().await,
            Some(ServerFrame::SubscriptionClosed {
                reason: SubscriptionCloseReason::Unsubscribed,
                ..
            })
        ));
        let _ = tx
            .send(ClientFrame::Subscribe {
                subscription_id: "sub-16-retry".to_owned(),
                target: SubscriptionTarget::CursorStream {
                    stream_id: session_id.clone(),
                    resume_cursor: None,
                },
            })
            .await;

        // 在途命令上限 16
        for i in 0..16 {
            let _ = tx
                .send(ClientFrame::Command {
                    request_id: format!("p-{i}"),
                    command: CommandPayload::SessionPrompt(SessionPromptParams {
                        session_id: session_id.clone(),
                        text: format!("msg {i}"),
                        attachment_blob_ids: vec![],
                        effort: None,
                        turn_options: std::collections::BTreeMap::new(),
                    }),
                })
                .await;
        }
        tokio::time::sleep(Duration::from_millis(40)).await;
        let _ = tx
            .send(ClientFrame::Command {
                request_id: "p-overflow".to_owned(),
                command: CommandPayload::SessionPrompt(SessionPromptParams {
                    session_id: session_id.clone(),
                    text: "overflow".to_owned(),
                    attachment_blob_ids: vec![],
                    effort: None,
                    turn_options: std::collections::BTreeMap::new(),
                }),
            })
            .await;

        let mut got_overflow = false;
        while let Ok(Some(frame)) =
            tokio::time::timeout(Duration::from_millis(500), rx.recv()).await
        {
            if let ServerFrame::CommandResult {
                request_id,
                outcome:
                    CommandOutcome::Err {
                        category: ContractErrorCategory::InvalidRequest,
                        ..
                    },
            } = frame
                && request_id == "p-overflow"
            {
                got_overflow = true;
                break;
            }
        }
        assert!(got_overflow, "第 17 条并发在途命令必须返回 InvalidRequest");

        release.notify_waiters();
        shutdown.cancel();
        app.shutdown_sessions().await;
    }

    #[tokio::test]
    async fn sess_005_replay_ring_resume_lagged_and_generation_reset() {
        // 设定回放环上限为 10 帧，方便测试超环下界与非阻塞快照写入。
        let (app, registry, _, sink, store) = build_test_app(
            FakeMode::EmitAndFinish { count: 20 },
            super::fresh_session(),
            10,
            1024 * 1024,
        );
        sink.blocked.store(true, Ordering::Release);
        let shutdown = CancellationToken::new();
        let (tx, mut rx) = open_in_process_channel(
            Arc::clone(&app),
            Arc::clone(&registry),
            shutdown.child_token(),
        );
        let _ = tx
            .send(ClientFrame::Hello {
                hello: HelloFrame::current(auriga_protocol::ClientKind::LocalWorkbench),
                device_assertion: None,
            })
            .await;
        assert!(matches!(rx.recv().await, Some(ServerFrame::Welcome { .. })));

        let _ = tx
            .send(ClientFrame::Command {
                request_id: "c1".to_owned(),
                command: CommandPayload::SessionCreate(SessionCreateParams {
                    workspace_path: "D:/repo".to_owned(),
                    harness_id: "codex".to_owned(),
                    title: None,
                    model: None,
                    permission_mode: None,
                    use_worktree: None,
                    base_branch: None,
                    new_branch: None,
                    session_options: std::collections::BTreeMap::new(),
                }),
            })
            .await;
        let (sid, gen1) = match rx.recv().await {
            Some(ServerFrame::CommandResult {
                outcome:
                    CommandOutcome::Ok {
                        response: CommandResponse::SessionCreate(r),
                    },
                ..
            }) => (r.session_id, r.generation),
            other => unreachable!("{other:?}"),
        };

        let _ = tx
            .send(ClientFrame::Subscribe {
                subscription_id: "s-live".to_owned(),
                target: SubscriptionTarget::CursorStream {
                    stream_id: sid.clone(),
                    resume_cursor: None,
                },
            })
            .await;
        let _ = tx
            .send(ClientFrame::Command {
                request_id: "p1".to_owned(),
                command: CommandPayload::SessionPrompt(SessionPromptParams {
                    session_id: sid.clone(),
                    text: "run1".to_owned(),
                    attachment_blob_ids: vec![],
                    effort: None,
                    turn_options: std::collections::BTreeMap::new(),
                }),
            })
            .await;

        let mut seqs = Vec::new();
        let mut finished = false;
        while let Ok(Some(frame)) =
            tokio::time::timeout(Duration::from_millis(500), rx.recv()).await
        {
            if let ServerFrame::StreamDelta {
                frame,
                subscription_id,
            } = frame
            {
                assert_eq!(subscription_id, "s-live");
                seqs.push(frame.stamp.event_seq().get());
                if frame.delta.item_key.ends_with(":turn_end") {
                    finished = true;
                    break;
                }
            }
        }
        assert!(finished && seqs.len() >= 15, "必须收到完整回合");
        for pair in seqs.windows(2) {
            assert!(pair[1] > pair[0], "eventSeq 必须严格单调递增：{pair:?}");
        }
        assert!(sink.delta_calls.load(Ordering::Relaxed) >= 15);
        let stored_row = store
            .get_session(&sid)
            .ok()
            .flatten()
            .unwrap_or_else(|| unreachable!());
        assert_eq!(stored_row.native_session_id.as_deref(), Some("native-1"));

        // 完整回合最后五帧位于容量为十的环内，按实际直播序号逐帧比对。
        let cut = seqs.len() - 5;
        let seq_mid = seqs[cut - 1];
        let _ = tx
            .send(ClientFrame::Subscribe {
                subscription_id: "s-ring-ok".to_owned(),
                target: SubscriptionTarget::CursorStream {
                    stream_id: sid.clone(),
                    resume_cursor: Some(StreamResumeCursor {
                        generation: gen1,
                        last_event_seq: seq_mid,
                    }),
                },
            })
            .await;
        let mut resumed_seqs = Vec::new();
        while let Ok(Some(frame)) =
            tokio::time::timeout(Duration::from_millis(200), rx.recv()).await
        {
            match frame {
                ServerFrame::StreamLagged {
                    subscription_id, ..
                }
                | ServerFrame::SubscriptionClosed {
                    subscription_id, ..
                }
                | ServerFrame::StreamReset {
                    subscription_id, ..
                } if subscription_id == "s-ring-ok" => {
                    panic!("同代际环内续接绝不该发生溢出、关闭或重置");
                }
                ServerFrame::StreamDelta {
                    subscription_id,
                    frame,
                } if subscription_id == "s-ring-ok" => {
                    resumed_seqs.push(frame.stamp.event_seq().get());
                }
                _ => {}
            }
        }
        assert_eq!(resumed_seqs, seqs[cut..]);

        // 2. 过旧游标（超出 10 帧环下界）必须返回 StreamLagged + SubscriptionClosed(Lagged)。
        let _ = tx
            .send(ClientFrame::Subscribe {
                subscription_id: "s-too-old".to_owned(),
                target: SubscriptionTarget::CursorStream {
                    stream_id: sid.clone(),
                    resume_cursor: Some(StreamResumeCursor {
                        generation: gen1,
                        last_event_seq: 1,
                    }),
                },
            })
            .await;
        let mut got_lag = false;
        let mut got_close = false;
        while let Ok(Some(frame)) =
            tokio::time::timeout(Duration::from_millis(300), rx.recv()).await
        {
            match frame {
                ServerFrame::StreamLagged {
                    subscription_id, ..
                } if subscription_id == "s-too-old" => {
                    got_lag = true;
                }
                ServerFrame::SubscriptionClosed {
                    subscription_id,
                    reason: SubscriptionCloseReason::Lagged,
                } if subscription_id == "s-too-old" => {
                    got_close = true;
                    break;
                }
                _ => {}
            }
        }
        assert!(
            got_lag && got_close,
            "超下界必须下发 StreamLagged 与 Lagged 关闭"
        );

        // 3. 错误代际必须先下发 StreamReset。
        let _ = tx
            .send(ClientFrame::Subscribe {
                subscription_id: "s-wrong-gen".to_owned(),
                target: SubscriptionTarget::CursorStream {
                    stream_id: sid,
                    resume_cursor: Some(StreamResumeCursor {
                        generation: TimelineGeneration::new(0xDEAD, 99),
                        last_event_seq: 1,
                    }),
                },
            })
            .await;
        let mut got_reset = false;
        while let Ok(Some(frame)) =
            tokio::time::timeout(Duration::from_millis(300), rx.recv()).await
        {
            if let ServerFrame::StreamReset {
                subscription_id,
                generation,
            } = frame
                && subscription_id == "s-wrong-gen"
            {
                assert_eq!(generation, gen1);
                got_reset = true;
                break;
            }
        }
        assert!(got_reset, "跨代际游标必须下发 StreamReset");

        shutdown.cancel();
        app.shutdown_sessions().await;

        // 4. 干净冷重启（空回放环 + Clean last_event_seq=5）：低游标 last_event_seq=1 必须安全判定 Lagged 而不下溢。
        let clean_gen = TimelineGeneration::new(0xBEEF, 3);
        let (app_cold, reg_cold, _, _, store_cold) = build_test_app(
            FakeMode::EmitAndFinish { count: 1 },
            SnapshotRecoveryState {
                watermark: Some(crate::ports::snapshot::SnapshotWatermark::continuous(
                    clean_gen, 5,
                )),
                dirty: crate::ports::snapshot::SessionDirtyState::Clean,
            },
            16,
            1024 * 1024,
        );
        let _ = store_cold.register_workspace(crate::ports::control_store::WorkspaceRecord {
            workspace_id: "ws-cold".to_owned(),
            canonical_path: "D:/repo".to_owned(),
            display_name: "repo".to_owned(),
            created_at_ms: 1,
        });
        let _ = store_cold.create_session(crate::ports::control_store::SessionRecord {
            session_id: "sess-cold".to_owned(),
            workspace_id: "ws-cold".to_owned(),
            harness_id: "codex".to_owned(),
            native_session_id: None,
            title: None,
            archived: false,
            git_branch: None,
            is_worktree: false,
            worktree_path: None,
            worktree_cleaned: false,
            created_at_ms: 1,
            updated_at_ms: 1,
        });
        let shut_cold = CancellationToken::new();
        let (tc, mut rc) = open_in_process_channel(
            Arc::clone(&app_cold),
            Arc::clone(&reg_cold),
            shut_cold.child_token(),
        );
        let _ = tc
            .send(ClientFrame::Hello {
                hello: HelloFrame::current(auriga_protocol::ClientKind::LocalWorkbench),
                device_assertion: None,
            })
            .await;
        let _ = rc.recv().await;
        let _ = tc
            .send(ClientFrame::Subscribe {
                subscription_id: "s-cold-lag".to_owned(),
                target: SubscriptionTarget::CursorStream {
                    stream_id: "sess-cold".to_owned(),
                    resume_cursor: Some(StreamResumeCursor {
                        generation: clean_gen,
                        last_event_seq: 1,
                    }),
                },
            })
            .await;
        let mut cold_lag = false;
        let mut cold_closed = false;
        while let Ok(Some(frame)) =
            tokio::time::timeout(Duration::from_millis(300), rc.recv()).await
        {
            match frame {
                ServerFrame::StreamLagged {
                    subscription_id,
                    notice,
                } if subscription_id == "s-cold-lag" => {
                    assert_eq!(notice.generation, clean_gen);
                    assert_eq!(notice.watermark_event_seq, 5);
                    cold_lag = true;
                }
                ServerFrame::SubscriptionClosed {
                    subscription_id,
                    reason: SubscriptionCloseReason::Lagged,
                } if subscription_id == "s-cold-lag" => {
                    cold_closed = true;
                    break;
                }
                _ => {}
            }
        }
        assert!(
            cold_lag && cold_closed,
            "干净冷重启空环低游标必须触发 Lagged 闭环"
        );
        shut_cold.cancel();
        app_cold.shutdown_sessions().await;
    }

    #[tokio::test]
    async fn sess_006_slow_stream_lagged_cancel_and_goodbye_broadcast() {
        // 设定极小的流合并缓冲字节上限（128 B）与小出站缓冲验证慢连接触发 StreamLagged 而不拖垮健康连接。
        let (app, registry, _, sink, _) = build_test_app(
            FakeMode::StreamUntilCancel,
            super::fresh_session(),
            256,
            128,
        );
        let shutdown = CancellationToken::new();

        // 先启动健康连接 A 创建会话并订阅。
        let (tx_a, mut rx_a) = open_in_process_channel(
            Arc::clone(&app),
            Arc::clone(&registry),
            shutdown.child_token(),
        );
        let _ = tx_a
            .send(ClientFrame::Hello {
                hello: HelloFrame::current(auriga_protocol::ClientKind::LocalWorkbench),
                device_assertion: None,
            })
            .await;
        assert!(matches!(
            rx_a.recv().await,
            Some(ServerFrame::Welcome { .. })
        ));

        let _ = tx_a
            .send(ClientFrame::Command {
                request_id: "c1".to_owned(),
                command: CommandPayload::SessionCreate(SessionCreateParams {
                    workspace_path: "D:/repo".to_owned(),
                    harness_id: "codex".to_owned(),
                    title: None,
                    model: None,
                    permission_mode: None,
                    use_worktree: None,
                    base_branch: None,
                    new_branch: None,
                    session_options: std::collections::BTreeMap::new(),
                }),
            })
            .await;
        let sid = match rx_a.recv().await {
            Some(ServerFrame::CommandResult {
                outcome:
                    CommandOutcome::Ok {
                        response: CommandResponse::SessionCreate(r),
                    },
                ..
            }) => r.session_id,
            other => unreachable!("{other:?}"),
        };

        // 连接 B（极小出站通道容量 = 2 且停止消费）作为慢连接。
        let (tx_b_in, rx_b_in) = mpsc::channel(16);
        let (tx_b_out, mut rx_b_out) = mpsc::channel(2);
        let task_b = tokio::spawn(serve_connection(
            Arc::clone(&app),
            Arc::clone(&registry),
            IngressPeerAuth::Local(LocalPeerEvidence::InProcessChannel),
            rx_b_in,
            tx_b_out,
            shutdown.child_token(),
        ));
        let _ = tx_b_in
            .send(ClientFrame::Hello {
                hello: HelloFrame::current(auriga_protocol::ClientKind::LocalWorkbench),
                device_assertion: None,
            })
            .await;
        assert!(matches!(
            rx_b_out.recv().await,
            Some(ServerFrame::Welcome { .. })
        ));
        let _ = tx_b_in
            .send(ClientFrame::Subscribe {
                subscription_id: "sub-slow".to_owned(),
                target: SubscriptionTarget::CursorStream {
                    stream_id: sid.clone(),
                    resume_cursor: None,
                },
            })
            .await;

        // 同连接屏障，保证慢端挂接时尚未产生第一条增量。
        tx_b_in
            .send(ClientFrame::Command {
                request_id: "ready".into(),
                command: CommandPayload::HostStatus(auriga_protocol::EmptyCommandParams {}),
            })
            .await
            .unwrap();
        assert!(
            matches!(rx_b_out.recv().await,Some(ServerFrame::CommandResult{request_id,..}) if request_id=="ready")
        );
        let _ = tx_a
            .send(ClientFrame::Subscribe {
                subscription_id: "sub-fast".to_owned(),
                target: SubscriptionTarget::CursorStream {
                    stream_id: sid.clone(),
                    resume_cursor: None,
                },
            })
            .await;
        let _ = tx_a
            .send(ClientFrame::Command {
                request_id: "p1".to_owned(),
                command: CommandPayload::SessionPrompt(SessionPromptParams {
                    session_id: sid.clone(),
                    text: "stream".to_owned(),
                    attachment_blob_ids: vec![],
                    effort: None,
                    turn_options: std::collections::BTreeMap::new(),
                }),
            })
            .await;

        // 健康连接 A 快速消费至少 5 帧，期间不读取 B，让 B 通道饱和积压。
        let mut fast_frames = Vec::new();
        while let Ok(Some(frame)) =
            tokio::time::timeout(Duration::from_millis(600), rx_a.recv()).await
        {
            if let ServerFrame::StreamDelta { frame, .. } = frame {
                fast_frames.push(frame.stamp);
                if fast_frames.len() >= 5 {
                    break;
                }
            }
        }
        assert!(fast_frames.len() >= 5, "健康端 A 不得受慢连接 B 阻塞");

        // 通过 A 取消执行，随后停机广播 Goodbye。
        let _ = tx_a
            .send(ClientFrame::Command {
                request_id: "cancel-1".to_owned(),
                command: CommandPayload::SessionCancel(SessionCancelParams { session_id: sid }),
            })
            .await;

        let mut saw_cancel_ack = false;
        let mut saw_complete = false;
        while let Ok(Some(frame)) =
            tokio::time::timeout(Duration::from_millis(500), rx_a.recv()).await
        {
            match frame {
                ServerFrame::CommandResult {
                    request_id,
                    outcome: CommandOutcome::Ok { .. },
                } if request_id == "cancel-1" => saw_cancel_ack = true,
                ServerFrame::StreamDelta { frame, .. } if frame.delta.is_complete => {
                    saw_complete = true;
                }
                _ => {}
            }
            if saw_cancel_ack && saw_complete {
                break;
            }
        }
        assert!(saw_cancel_ack && saw_complete);
        assert!(sink.flush_calls.load(Ordering::Relaxed) >= 1);

        // 出站已有两帧。第 3、4 条各占 48 字节，第 5 条触发 128 字节预算。
        let check_slow = async {
            for stamp in &fast_frames[..2] {
                assert!(
                    matches!(rx_b_out.recv().await,Some(ServerFrame::StreamDelta {subscription_id,frame}) if subscription_id=="sub-slow" && frame.stamp==*stamp)
                );
            }
            assert!(
                matches!(rx_b_out.recv().await,Some(ServerFrame::StreamLagged{subscription_id,notice}) if subscription_id=="sub-slow" && notice.generation==fast_frames[4].generation() && notice.watermark_event_seq==fast_frames[4].event_seq().get())
            );
            assert!(
                matches!(rx_b_out.recv().await,Some(ServerFrame::SubscriptionClosed{subscription_id,reason:auriga_protocol::SubscriptionCloseReason::Lagged}) if subscription_id=="sub-slow")
            );
        };
        tokio::time::timeout(Duration::from_secs(2), check_slow)
            .await
            .unwrap();

        // B 已读完滞后通知并恢复可写。停机必须分别告别两条连接。
        assert_eq!(registry.active_count().await, 2);
        registry
            .broadcast_goodbye_and_drain(DisconnectReason::HostShutdown, Duration::from_millis(100))
            .await;
        let mut saw_goodbye = false;
        while let Ok(Some(frame)) =
            tokio::time::timeout(Duration::from_millis(200), rx_a.recv()).await
        {
            match frame {
                ServerFrame::Goodbye {
                    reason: DisconnectReason::HostShutdown,
                } => {
                    saw_goodbye = true;
                    break;
                }
                ServerFrame::StreamLagged { .. }
                | ServerFrame::SubscriptionClosed {
                    reason: SubscriptionCloseReason::Lagged,
                    ..
                } => panic!("健康连接 A 停机时误报滞后"),
                _ => {}
            }
        }
        assert!(saw_goodbye, "活跃连接必须收到停机 Goodbye 帧");
        let timeout = Duration::from_secs(1);
        assert!(
            matches!(
                tokio::time::timeout(timeout, rx_b_out.recv()).await,
                Ok(Some(ServerFrame::Goodbye {
                    reason: DisconnectReason::HostShutdown,
                }))
            ),
            "B 的滞后订阅关闭后，下一帧必须是停机 Goodbye"
        );
        for rx in [&mut rx_a, &mut rx_b_out] {
            assert!(matches!(
                tokio::time::timeout(timeout, rx.recv()).await,
                Ok(None)
            ));
        }
        tokio::time::timeout(timeout, task_b)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(registry.active_count().await, 0);

        shutdown.cancel();
        app.shutdown_sessions().await;
    }

    #[test]
    fn trust_gate_verified_desktop_peer_enforces_allowlist_and_audit_channel() {
        use super::{
            AccessScope, ClientKind, ContractErrorCategory, FixedJwsVerifier, HelloFrame, owner,
            trust,
        };
        let trusted_path = std::path::PathBuf::from(if cfg!(windows) {
            r"D:\Auriga\bin\auri-desktop.exe"
        } else {
            "/opt/auriga/bin/auri-desktop"
        });
        let untrusted_path = std::path::PathBuf::from(if cfg!(windows) {
            r"D:\Temp\rogue.exe"
        } else {
            "/tmp/rogue"
        });

        let gate_with_allowlist = trust::TrustGate::new(0xB1, owner(), Box::new(FixedJwsVerifier))
            .with_trusted_desktop_executables(vec![trusted_path.clone()]);
        let gate_empty_allowlist = trust::TrustGate::new(0xB2, owner(), Box::new(FixedJwsVerifier));

        let desktop_hello = HelloFrame::current(ClientKind::LocalWorkbench);
        let cli_hello = HelloFrame::current(ClientKind::LocalAdminCli);

        // 1. 进程内通道授 LocalOwner 且审计通道标识为 InProcess。
        let Ok(in_proc) = gate_with_allowlist
            .admit_local(&desktop_hello, &trust::LocalPeerEvidence::InProcessChannel)
        else {
            unreachable!("进程内桌面通道必须获准");
        };
        assert_eq!(in_proc.access_scope(), AccessScope::LocalOwner);
        assert_eq!(
            in_proc.audit_source(),
            (
                crate::ports::control_store::ApprovalSourceChannel::InProcess,
                "local:owner".to_owned()
            )
        );

        // 2. 受托路径 + LocalWorkbench + 同用户 -> 授 LocalOwner 且审计通道标识为 LocalOwnerIpc。
        let trusted_evidence = trust::LocalPeerEvidence::VerifiedDesktopPeer {
            user: owner(),
            peer_executable: trusted_path.clone(),
        };
        let Ok(ipc_owner) = gate_with_allowlist.admit_local(&desktop_hello, &trusted_evidence)
        else {
            unreachable!("受托桌面路径必须获得 LocalOwner");
        };
        assert_eq!(ipc_owner.access_scope(), AccessScope::LocalOwner);
        assert!(ipc_owner.write_token().is_some());
        assert_eq!(
            ipc_owner.audit_source(),
            (
                crate::ports::control_store::ApprovalSourceChannel::LocalOwnerIpc,
                "local:owner".to_owned()
            )
        );

        // Windows 上大小写差异（同规范化路径）仍精确匹配。
        #[cfg(windows)]
        {
            let upper_evidence = trust::LocalPeerEvidence::VerifiedDesktopPeer {
                user: owner(),
                peer_executable: std::path::PathBuf::from(r"d:\auriga\bin\AURI-DESKTOP.EXE"),
            };
            let Ok(upper_grant) = gate_with_allowlist.admit_local(&desktop_hello, &upper_evidence)
            else {
                unreachable!("Windows 盘符与大小写差异应通过规范比对");
            };
            assert_eq!(upper_grant.access_scope(), AccessScope::LocalOwner);
        }

        // 3. 受托路径自报 LocalAdminCli -> 降级为 LocalAdmin。
        let Ok(cli_downgraded) = gate_with_allowlist.admit_local(&cli_hello, &trusted_evidence)
        else {
            unreachable!("同用户受托路径自报 CLI 应降级为 LocalAdmin");
        };
        assert_eq!(cli_downgraded.access_scope(), AccessScope::LocalAdmin);
        assert!(cli_downgraded.read_token().is_none());
        assert!(cli_downgraded.write_token().is_none());

        // 4. 非受托路径或空白名单伪报 LocalWorkbench -> 自动降级为 LocalAdmin。
        let untrusted_evidence = trust::LocalPeerEvidence::VerifiedDesktopPeer {
            user: owner(),
            peer_executable: untrusted_path,
        };
        let Ok(untrusted_grant) =
            gate_with_allowlist.admit_local(&desktop_hello, &untrusted_evidence)
        else {
            unreachable!("同用户非受托程序应降级为 LocalAdmin");
        };
        assert_eq!(untrusted_grant.access_scope(), AccessScope::LocalAdmin);
        assert!(untrusted_grant.write_token().is_none());

        let Ok(empty_allowlist_grant) =
            gate_empty_allowlist.admit_local(&desktop_hello, &trusted_evidence)
        else {
            unreachable!("白名单为空时同用户外连应降级为 LocalAdmin");
        };
        assert_eq!(
            empty_allowlist_grant.access_scope(),
            AccessScope::LocalAdmin
        );
        assert!(empty_allowlist_grant.write_token().is_none());

        // 5. 异用户哪怕命中桌面路径也拒绝。
        let other_evidence = trust::LocalPeerEvidence::VerifiedDesktopPeer {
            user: trust::OsUserId::new("S-1-5-21-other").unwrap_or_else(|| unreachable!()),
            peer_executable: trusted_path,
        };
        assert_eq!(
            gate_with_allowlist
                .admit_local(&desktop_hello, &other_evidence)
                .err(),
            Some(ContractErrorCategory::Unauthorized)
        );
    }

    #[tokio::test]
    async fn async_host_doctor_awaits_probe_without_blocking() {
        let store = Arc::new(InMemoryControlStore::default());
        let trust = Arc::new(TrustGate::new(
            0xC1,
            super::owner(),
            Box::new(super::FixedJwsVerifier),
        ));
        let mut cfg = AppConfig::new("async-doctor");
        let probe_failed = Arc::new(AtomicBool::new(false));
        let probe_failed_for_callback = Arc::clone(&probe_failed);
        cfg.doctor_probe = Arc::new(move || {
            let probe_failed = Arc::clone(&probe_failed_for_callback);
            Box::pin(async move {
                tokio::time::sleep(Duration::from_millis(15)).await;
                if probe_failed.load(Ordering::Relaxed) {
                    return Err(ContractErrorCategory::InternalUnavailable);
                }
                Ok(auriga_protocol::HostDoctorSummary {
                    os: "test-os".to_owned(),
                    arch: "x86_64".to_owned(),
                    data_dir_ok: true,
                    path_entries_count: 17,
                    keyring_available: false,
                    key_protection: auriga_protocol::KeyProtectionLevel::Unknown,
                    key_degraded: false,
                    identity_fingerprint: None,
                    trust_tampered_count: 0,
                    harnesses: Vec::new(),
                    effective_log_level: auriga_protocol::HostLogLevel::Info,
                    log_level_elevated: false,
                })
            })
        });
        let app = Arc::new(ControlPlaneApp::new(
            cfg,
            trust,
            store,
            Arc::new(StaticRecovery(super::fresh_session())),
            Arc::new(BlockingGateSnapshotSink::new(Arc::new(AtomicBool::new(
                false,
            )))),
            Arc::new(FakeHarnessPort::new(FakeMode::EmitAndFinish { count: 0 })),
        ));
        let grant = app
            .trust()
            .admit_local(
                &HelloFrame::current(auriga_protocol::ClientKind::LocalAdminCli),
                &LocalPeerEvidence::OsPeerCredential(super::owner()),
            )
            .unwrap_or_else(|e| unreachable!("管理员准入失败：{e:?}"));
        let outcome = app
            .execute_idempotent_command(
                &grant,
                "doc-req-1",
                CommandPayload::HostDoctor(auriga_protocol::EmptyCommandParams {}),
            )
            .await;
        match outcome {
            CommandOutcome::Ok {
                response: CommandResponse::HostDoctor(summary),
            } => {
                assert_eq!(summary.os, "test-os");
                assert_eq!(summary.path_entries_count, 17);
                assert_eq!(
                    summary.effective_log_level,
                    auriga_protocol::HostLogLevel::Info
                );
                assert!(!summary.log_level_elevated);
            }
            other => panic!("预期 HostDoctor 成功，实际为：{other:?}"),
        }
        probe_failed.store(true, Ordering::Relaxed);
        let outcome = app
            .execute_idempotent_command(
                &grant,
                "doc-req-2",
                CommandPayload::HostDoctor(auriga_protocol::EmptyCommandParams {}),
            )
            .await;
        assert!(matches!(
            outcome,
            CommandOutcome::Err {
                category: ContractErrorCategory::InternalUnavailable,
                ..
            }
        ));
    }

    #[tokio::test]
    async fn host_status_watch_and_doctor_reflect_elevated_log_level_config() {
        let store = Arc::new(InMemoryControlStore::default());
        let trust = Arc::new(TrustGate::new(
            0xC2,
            super::owner(),
            Box::new(super::FixedJwsVerifier),
        ));
        let mut cfg = AppConfig::new("elevated-log-node");
        cfg.effective_log_level = auriga_protocol::HostLogLevel::Debug;
        cfg.log_level_elevated = true;
        let app = Arc::new(ControlPlaneApp::new(
            cfg,
            trust,
            store,
            Arc::new(StaticRecovery(super::fresh_session())),
            Arc::new(BlockingGateSnapshotSink::new(Arc::new(AtomicBool::new(
                false,
            )))),
            Arc::new(FakeHarnessPort::new(FakeMode::EmitAndFinish { count: 0 })),
        ));
        let grant = app
            .trust()
            .admit_local(
                &HelloFrame::current(auriga_protocol::ClientKind::LocalAdminCli),
                &LocalPeerEvidence::OsPeerCredential(super::owner()),
            )
            .unwrap_or_else(|e| unreachable!("管理员准入失败：{e:?}"));

        let status = app
            .host_status(grant.admin_token().expect("admin token"))
            .await
            .expect("host_status");
        assert_eq!(
            status.effective_log_level,
            auriga_protocol::HostLogLevel::Debug
        );
        assert!(status.log_level_elevated);

        let watch = app
            .read_watch_snapshot(&grant, auriga_protocol::WatchTopic::HostStatus)
            .await
            .expect("watch host_status");
        match watch {
            auriga_protocol::WatchState::HostStatus(snap) => {
                assert_eq!(
                    snap.effective_log_level,
                    auriga_protocol::HostLogLevel::Debug
                );
                assert!(snap.log_level_elevated);
            }
            other => panic!("预期 WatchState::HostStatus，实际：{other:?}"),
        }

        let doctor = app
            .host_doctor(grant.admin_token().expect("admin token"))
            .await
            .expect("host_doctor");
        assert_eq!(
            doctor.effective_log_level,
            auriga_protocol::HostLogLevel::Debug
        );
        assert!(doctor.log_level_elevated);
    }

    #[tokio::test]
    async fn harness_config_commands_enforce_scope_and_redact_remote_paths() {
        use crate::ports::harness::{
            ExternalPreviewResult, ExternalSessionPage, HarnessLaunchSpec, HarnessPort,
            OpenedHarnessSession,
        };
        use auriga_protocol::{
            DriverTrackWire, HarnessCapabilities, HarnessConfigUpdateParams,
            HarnessPermissionModeWire, HarnessRuntimeConfigItem,
        };

        struct ConfigMockPort {
            inner: FakeHarnessPort,
        }

        impl ConfigMockPort {
            fn new() -> Self {
                Self {
                    inner: FakeHarnessPort::new(FakeMode::EmitAndFinish { count: 1 }),
                }
            }

            fn items() -> Vec<HarnessRuntimeConfigItem> {
                vec![
                    HarnessRuntimeConfigItem {
                        harness_id: "codex".to_owned(),
                        enabled: true,
                        custom_program: Some("C:/secret/host/codex.exe".to_owned()),
                        detected_program: Some("/usr/local/bin/codex".to_owned()),
                        default_permission_mode: Some("supervised".to_owned()),
                        capabilities: HarnessCapabilities {
                            driver_track: DriverTrackWire::Native,
                            supports_effort: true,
                            supported_efforts: vec!["low".to_owned(), "high".to_owned()],
                            supports_steer: true,
                            supports_fork: true,
                            supports_revert: true,
                            supports_review: true,
                            supports_structured_diff: true,
                            supports_usage_telemetry: true,
                            models: vec!["gpt-5.3-codex".to_owned(), "o3".to_owned()],
                            default_model: Some("gpt-5.3-codex".to_owned()),
                            permission_modes: vec![HarnessPermissionModeWire {
                                id: "supervised".to_owned(),
                                label: "受控".to_owned(),
                                description: Some("受控审批".to_owned()),
                                dangerous: false,
                            }],
                            default_permission_mode: Some("supervised".to_owned()),
                            ..HarnessCapabilities::default()
                        },
                        display_name: Some("Codex".to_owned()),
                        custom_args: vec!["--secret-arg-SENTINEL".to_owned()],
                        source: Some(auriga_protocol::HarnessIntegrationSource::BuiltinPlugin),
                        removable: false,
                    },
                    HarnessRuntimeConfigItem {
                        harness_id: "agy".to_owned(),
                        enabled: false,
                        custom_program: None,
                        detected_program: Some("/usr/local/bin/agy".to_owned()),
                        default_permission_mode: None,
                        capabilities: HarnessCapabilities::default(),
                        display_name: None,
                        custom_args: Vec::new(),
                        source: None,
                        removable: false,
                    },
                ]
            }
        }

        impl HarnessPort for ConfigMockPort {
            fn start_session(
                &self,
                spec: HarnessLaunchSpec,
            ) -> crate::ports::harness::BoxFuture<
                '_,
                Result<OpenedHarnessSession, ContractErrorCategory>,
            > {
                self.inner.start_session(spec)
            }

            fn resume_session(
                &self,
                spec: HarnessLaunchSpec,
                native_session_id: String,
            ) -> crate::ports::harness::BoxFuture<
                '_,
                Result<OpenedHarnessSession, ContractErrorCategory>,
            > {
                self.inner.resume_session(spec, native_session_id)
            }

            fn list_external_sessions(
                &self,
                _spec: HarnessLaunchSpec,
                _cursor: Option<String>,
            ) -> crate::ports::harness::BoxFuture<
                '_,
                Result<ExternalSessionPage, ContractErrorCategory>,
            > {
                Box::pin(async {
                    Ok(ExternalSessionPage {
                        sessions: Vec::new(),
                        next_cursor: None,
                    })
                })
            }

            fn preview_external_session(
                &self,
                _spec: HarnessLaunchSpec,
                _native_session_id: String,
            ) -> crate::ports::harness::BoxFuture<
                '_,
                Result<ExternalPreviewResult, ContractErrorCategory>,
            > {
                Box::pin(async { Ok(ExternalPreviewResult::default()) })
            }

            fn list_harness_configs(
                &self,
            ) -> crate::ports::harness::BoxFuture<
                '_,
                Result<Vec<HarnessRuntimeConfigItem>, ContractErrorCategory>,
            > {
                let items = Self::items();
                Box::pin(async move { Ok(items) })
            }

            fn update_harness_config(
                &self,
                params: HarnessConfigUpdateParams,
            ) -> crate::ports::harness::BoxFuture<
                '_,
                Result<HarnessRuntimeConfigItem, ContractErrorCategory>,
            > {
                let mut item = Self::items()
                    .into_iter()
                    .find(|x| x.harness_id == params.harness_id)
                    .unwrap_or_else(|| Self::items().remove(0));
                item.harness_id = params.harness_id;
                item.enabled = params.enabled;
                item.custom_program = params.custom_program;
                item.default_permission_mode = params.default_permission_mode;
                Box::pin(async move { Ok(item) })
            }
        }

        let store = Arc::new(InMemoryControlStore::default());
        let trust = Arc::new(TrustGate::new(
            0xD1,
            super::owner(),
            Box::new(super::FixedJwsVerifier),
        ));
        let mock_port = Arc::new(ConfigMockPort::new());
        let app = Arc::new(ControlPlaneApp::new(
            AppConfig::new("cp-harness-config"),
            Arc::clone(&trust),
            Arc::clone(&store) as Arc<dyn crate::ports::control_store::ControlStore>,
            Arc::new(StaticRecovery(super::fresh_session())),
            Arc::new(BlockingGateSnapshotSink::new(Arc::new(AtomicBool::new(
                false,
            )))),
            Arc::clone(&mock_port) as Arc<dyn HarnessPort>,
        ));

        let owner_grant = trust
            .admit_local(
                &HelloFrame::current(auriga_protocol::ClientKind::LocalWorkbench),
                &LocalPeerEvidence::InProcessChannel,
            )
            .unwrap_or_else(|e| unreachable!("{e:?}"));
        let admin_grant = trust
            .admit_local(
                &HelloFrame::current(auriga_protocol::ClientKind::LocalAdminCli),
                &LocalPeerEvidence::OsPeerCredential(super::owner()),
            )
            .unwrap_or_else(|e| unreachable!("{e:?}"));

        trust
            .approve_pairing(
                owner_grant.admin_token().unwrap_or_else(|| unreachable!()),
                crate::domain::trust::PairedDevice {
                    device_id: "dev-remote-1".to_owned(),
                    kind: crate::domain::trust::PairedDeviceKind::Client,
                    public_key: vec![1, 2, 3],
                },
            )
            .unwrap_or_else(|e| unreachable!("{e:?}"));
        trust
            .approve_pairing(
                owner_grant.admin_token().unwrap_or_else(|| unreachable!()),
                crate::domain::trust::PairedDevice {
                    device_id: "dev-notifier-1".to_owned(),
                    kind: crate::domain::trust::PairedDeviceKind::Notifier {
                        notifier_scope_id: 7,
                    },
                    public_key: vec![4, 5, 6],
                },
            )
            .unwrap_or_else(|e| unreachable!("{e:?}"));
        let remote_grant = trust
            .admit_remote(
                &HelloFrame::current(auriga_protocol::ClientKind::RemoteSessionClient),
                &super::assertion("dev-remote-1", "valid-jws"),
            )
            .unwrap_or_else(|e| unreachable!("{e:?}"));
        let notifier_grant = trust
            .admit_remote(
                &HelloFrame::current(auriga_protocol::ClientKind::RemoteNotifierRelay),
                &super::assertion("dev-notifier-1", "valid-jws"),
            )
            .unwrap_or_else(|e| unreachable!("{e:?}"));

        let expected_full = ConfigMockPort::items();

        // 1. LocalOwner 与 LocalAdmin 查询 harness_config_list 均获得完整路径与能力配置。
        for (tag, grant) in [("own", &owner_grant), ("adm", &admin_grant)] {
            let out = app
                .execute_idempotent_command(
                    grant,
                    &format!("{tag}-list"),
                    CommandPayload::HarnessConfigList(auriga_protocol::EmptyCommandParams {}),
                )
                .await;
            let CommandOutcome::Ok {
                response: CommandResponse::HarnessConfigList(res),
            } = out
            else {
                panic!("expected HarnessConfigList Ok for {tag}, got {out:?}");
            };
            assert_eq!(res.harnesses, expected_full);
        }

        // 2. RemoteClient 查询 harness_config_list 返回脱敏 { harnessId, enabled, capabilities }，零本地物理路径暴露。
        let remote_list_out = app
            .execute_idempotent_command(
                &remote_grant,
                "rem-list",
                CommandPayload::HarnessConfigList(auriga_protocol::EmptyCommandParams {}),
            )
            .await;
        let CommandOutcome::Ok {
            response: CommandResponse::HarnessConfigList(remote_res),
        } = remote_list_out
        else {
            panic!("expected HarnessConfigList Ok for RemoteClient, got {remote_list_out:?}");
        };
        assert_eq!(remote_res.harnesses.len(), expected_full.len());
        for (redacted, full) in remote_res.harnesses.iter().zip(expected_full.iter()) {
            assert_eq!(redacted.harness_id, full.harness_id);
            assert_eq!(redacted.enabled, full.enabled);
            assert_eq!(
                redacted.default_permission_mode,
                full.default_permission_mode
            );
            assert_eq!(redacted.capabilities, full.capabilities);
            assert_eq!(redacted.custom_program, None);
            assert_eq!(redacted.detected_program, None);
            assert!(redacted.custom_args.is_empty());
        }
        let remote_json =
            serde_json::to_string(&remote_res).unwrap_or_else(|e| unreachable!("{e}"));
        assert!(!remote_json.contains("C:/secret/host/codex.exe"));
        assert!(!remote_json.contains("/usr/local/bin/codex"));
        assert!(!remote_json.contains("/usr/local/bin/agy"));
        assert!(!remote_json.contains("--secret-arg-SENTINEL"));
        assert!(!remote_json.contains("customProgram"));
        assert!(!remote_json.contains("detectedProgram"));
        assert!(!remote_json.contains("customArgs"));

        // 3. RemoteNotifier 查询 harness_config_list 严格返回 Unauthorized。
        let notifier_list_out = app
            .execute_idempotent_command(
                &notifier_grant,
                "not-list",
                CommandPayload::HarnessConfigList(auriga_protocol::EmptyCommandParams {}),
            )
            .await;
        assert!(matches!(
            notifier_list_out,
            CommandOutcome::Err {
                category: ContractErrorCategory::Unauthorized,
                ..
            }
        ));

        // 4. harness_config_update 仍仅限本机管理/所有者授权（RemoteClient 与 RemoteNotifier 均拒绝）。
        let update_cmd = CommandPayload::HarnessConfigUpdate(HarnessConfigUpdateParams {
            harness_id: "agy".to_owned(),
            enabled: true,
            custom_program: None,
            default_permission_mode: None,
            display_name: None,
            custom_args: None,
            source: None,
        });
        for (tag, grant) in [("rem", &remote_grant), ("not", &notifier_grant)] {
            let out = app
                .execute_idempotent_command(grant, &format!("{tag}-upd"), update_cmd.clone())
                .await;
            assert!(matches!(
                out,
                CommandOutcome::Err {
                    category: ContractErrorCategory::Unauthorized,
                    ..
                }
            ));
        }
        let admin_upd = app
            .execute_idempotent_command(&admin_grant, "adm-upd", update_cmd)
            .await;
        assert!(matches!(admin_upd, CommandOutcome::Ok { .. }));

        // 5. PROT-043 & PROT-044: harness_reload_env 与 harness_config_remove 仅限 LocalAdminToken、
        //    归类 Ephemeral、空白 harnessId 返回 InvalidRequest、占位阶段返回 CapabilityUnsupported。
        let reload_all_cmd =
            CommandPayload::HarnessReloadEnv(auriga_protocol::HarnessReloadEnvParams {
                harness_id: None,
            });
        let reload_blank_cmd =
            CommandPayload::HarnessReloadEnv(auriga_protocol::HarnessReloadEnvParams {
                harness_id: Some("   ".to_owned()),
            });
        let remove_cmd =
            CommandPayload::HarnessConfigRemove(auriga_protocol::HarnessConfigRemoveParams {
                harness_id: "custom-acp".to_owned(),
            });
        let remove_blank_cmd =
            CommandPayload::HarnessConfigRemove(auriga_protocol::HarnessConfigRemoveParams {
                harness_id: "   ".to_owned(),
            });
        assert_eq!(
            crate::domain::ops::command_durability(&reload_all_cmd),
            crate::domain::ops::CommandDurability::Ephemeral
        );
        assert_eq!(
            crate::domain::ops::command_durability(&remove_cmd),
            crate::domain::ops::CommandDurability::Ephemeral
        );

        for (tag, grant) in [("rem", &remote_grant), ("not", &notifier_grant)] {
            for (op_tag, cmd) in [
                ("reload", reload_all_cmd.clone()),
                ("remove", remove_cmd.clone()),
            ] {
                let out = app
                    .execute_idempotent_command(grant, &format!("{tag}-{op_tag}"), cmd)
                    .await;
                assert!(matches!(
                    out,
                    CommandOutcome::Err {
                        category: ContractErrorCategory::Unauthorized,
                        ..
                    }
                ));
            }
        }
        for (tag, grant) in [("own", &owner_grant), ("adm", &admin_grant)] {
            let reload_ok_placeholder = app
                .execute_idempotent_command(grant, &format!("{tag}-reload"), reload_all_cmd.clone())
                .await;
            assert!(matches!(
                reload_ok_placeholder,
                CommandOutcome::Err {
                    category: ContractErrorCategory::CapabilityUnsupported,
                    ..
                }
            ));
            let reload_blank = app
                .execute_idempotent_command(
                    grant,
                    &format!("{tag}-reload-blank"),
                    reload_blank_cmd.clone(),
                )
                .await;
            assert!(matches!(
                reload_blank,
                CommandOutcome::Err {
                    category: ContractErrorCategory::InvalidRequest,
                    ..
                }
            ));
            let remove_ok_placeholder = app
                .execute_idempotent_command(grant, &format!("{tag}-remove"), remove_cmd.clone())
                .await;
            assert!(matches!(
                remove_ok_placeholder,
                CommandOutcome::Err {
                    category: ContractErrorCategory::CapabilityUnsupported,
                    ..
                }
            ));
            let remove_blank = app
                .execute_idempotent_command(
                    grant,
                    &format!("{tag}-remove-blank"),
                    remove_blank_cmd.clone(),
                )
                .await;
            assert!(matches!(
                remove_blank,
                CommandOutcome::Err {
                    category: ContractErrorCategory::InvalidRequest,
                    ..
                }
            ));
        }

        app.shutdown_sessions().await;
    }

    #[test]
    fn push_target_record_debug_redacts_sensitive_fields() {
        let rec = crate::ports::control_store::PushTargetRecord {
            client_device_id: "phone-1".to_owned(),
            notifier_device_id: "notifier-1".to_owned(),
            push_target_id: "pt_0123456789abcdef0123456789abcdef".to_owned(),
            hpke_public_key_b64: "BSECRET_HPKE_PUBKEY_BASE64_VALUE".to_owned(),
            auth_generation: 3,
            record_signature: "SECRET_ES256_RECORD_SIGNATURE".to_owned(),
            updated_at_ms: 1_760_000_000_000,
        };
        let debug_str = format!("{rec:?}");
        assert!(debug_str.contains("phone-1"));
        assert!(debug_str.contains("notifier-1"));
        assert!(debug_str.contains("[REDACTED]"));
        assert!(!debug_str.contains("pt_0123456789abcdef0123456789abcdef"));
        assert!(!debug_str.contains("BSECRET_HPKE_PUBKEY_BASE64_VALUE"));
        assert!(!debug_str.contains("SECRET_ES256_RECORD_SIGNATURE"));
    }

    #[tokio::test]
    async fn queued_prompt_dispatch_failure_clears_remaining_queue_and_syncs_attention() {
        use crate::domain::session_hub::{SessionHub, SessionResourcePolicy};
        use crate::ports::harness::{
            HarnessLaunchSpec, HarnessPort, HarnessSessionHandle, HarnessStreamEvent,
            OpenedHarnessSession,
        };
        use std::sync::atomic::{AtomicUsize, Ordering};
        use tokio::sync::Notify;

        struct QueueFailSession {
            prompt_count: Arc<AtomicUsize>,
            release_first: Arc<Notify>,
            tx: mpsc::Sender<HarnessStreamEvent>,
        }

        impl HarnessSessionHandle for QueueFailSession {
            fn prompt(
                &self,
                _text: &str,
                _attachment_blob_ids: &[String],
            ) -> crate::ports::harness::BoxFuture<'_, Result<(), ContractErrorCategory>>
            {
                let n = self.prompt_count.fetch_add(1, Ordering::SeqCst) + 1;
                if n == 1 {
                    let release = Arc::clone(&self.release_first);
                    let tx = self.tx.clone();
                    tokio::spawn(async move {
                        release.notified().await;
                        let _ = tx
                            .send(HarnessStreamEvent::TurnFinished {
                                stop_reason: "end_turn".to_owned(),
                            })
                            .await;
                    });
                    Box::pin(async { Ok(()) })
                } else {
                    Box::pin(async { Err(ContractErrorCategory::InternalUnavailable) })
                }
            }

            fn cancel(
                &self,
            ) -> crate::ports::harness::BoxFuture<'_, Result<(), ContractErrorCategory>>
            {
                Box::pin(async { Ok(()) })
            }

            fn shutdown(
                &self,
            ) -> crate::ports::harness::BoxFuture<'_, Result<(), ContractErrorCategory>>
            {
                Box::pin(async { Ok(()) })
            }
        }

        struct QueueFailPort {
            release_first: Arc<Notify>,
        }

        impl HarnessPort for QueueFailPort {
            fn start_session(
                &self,
                _spec: HarnessLaunchSpec,
            ) -> crate::ports::harness::BoxFuture<
                '_,
                Result<OpenedHarnessSession, ContractErrorCategory>,
            > {
                let release_first = Arc::clone(&self.release_first);
                Box::pin(async move {
                    let (tx, rx) = mpsc::channel(32);
                    let handle = Arc::new(QueueFailSession {
                        prompt_count: Arc::new(AtomicUsize::new(0)),
                        release_first,
                        tx,
                    });
                    Ok(OpenedHarnessSession {
                        native_session_id: Some("nat-qfail".to_owned()),
                        handle,
                        events: rx,

                        session_capabilities: None,

                        initial_model: None,

                        initial_permission_mode: None,
                        initial_session_options: std::collections::BTreeMap::new(),
                    })
                })
            }

            fn resume_session(
                &self,
                spec: HarnessLaunchSpec,
                _native_session_id: String,
            ) -> crate::ports::harness::BoxFuture<
                '_,
                Result<OpenedHarnessSession, ContractErrorCategory>,
            > {
                self.start_session(spec)
            }
        }

        let release_first = Arc::new(Notify::new());
        let hub = Arc::new(SessionHub::new(
            0xF00D,
            SessionResourcePolicy::standard(),
            64,
            Arc::new(InMemoryControlStore::default()),
            Arc::new(StaticRecovery(super::fresh_session())),
            Arc::new(BlockingGateSnapshotSink::new(Arc::new(AtomicBool::new(
                false,
            )))),
            Arc::new(QueueFailPort {
                release_first: Arc::clone(&release_first),
            }),
        ));
        let mut watch_rx = hub.subscribe_watch_revisions();
        let ws = env!("CARGO_MANIFEST_DIR").to_owned();
        let created = hub
            .create_session(ws, "codex".to_owned(), Some("qfail".to_owned()))
            .await
            .unwrap_or_else(|e| unreachable!("create_session 失败：{e:?}"));

        // 入队 1 条执行中 + 2 条等待排队提示词。
        for label in ["turn-1", "queued-2-will-fail", "queued-3-must-clear"] {
            hub.prompt_session(
                &created.session_id,
                label.to_owned(),
                Vec::new(),
                "owner".to_owned(),
            )
            .await
            .unwrap_or_else(|e| unreachable!("prompt `{label}` 入队失败：{e:?}"));
        }
        let mid = hub.live_summaries();
        let mid_summary = mid
            .get(&created.session_id)
            .unwrap_or_else(|| unreachable!("缺少实时摘要"));
        assert_eq!(mid_summary.queued_inputs, 2);
        let rev_before = *watch_rx.borrow_and_update();

        // 放行第一回合结束，触发出队派发第二条失败。
        release_first.notify_one();
        let deadline = tokio::time::Instant::now() + Duration::from_secs(2);
        loop {
            let attn = hub.attention_tracker().subscribe_with_snapshot().0;
            if attn.plaintext.failed_run_count == 1
                && hub
                    .live_summaries()
                    .get(&created.session_id)
                    .is_some_and(|s| !s.is_running && s.queued_inputs == 0)
            {
                break;
            }
            assert!(
                tokio::time::Instant::now() < deadline,
                "排队派发失败后超时未清零 queued_inputs 或同步 failed_run_count"
            );
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        assert!(
            *watch_rx.borrow() > rev_before,
            "排队派发失败后必须推进 Watch 修订广播"
        );
        hub.shutdown_all().await;
    }

    #[tokio::test]
    async fn sess_020_control_plane_queue_drain_paths_and_turn_indices() {
        use crate::domain::session_hub::{SessionHub, SessionStreamEvent};
        use crate::ports::blob::{BlobLeasePort, InMemoryBlobLeasePort};
        use crate::ports::harness::{
            HarnessLaunchSpec, HarnessPort, HarnessSessionHandle, HarnessStreamEvent,
            OpenedHarnessSession,
        };
        use auriga_protocol::{
            ClientKind, CommandOutcome, CommandPayload, CommandResponse, ContractErrorCategory,
            DeltaMergeMode, SessionCancelParams, SessionCreateParams, SessionDeleteHardParams,
            SessionPromptParams, TimelineItemKind, UserPromptStatus,
        };
        use std::sync::Mutex;
        use std::sync::atomic::{AtomicUsize, Ordering};
        use tokio::sync::{Mutex as TokioMutex, Notify};

        #[derive(Clone, Copy)]
        enum Mode {
            HoldUntilGate,
            FailPromptOnceThenOk,
            FailStreamImmediately,
            DropStreamOnSecondPrompt,
        }

        struct ScriptedHandle {
            mode: Arc<Mutex<Mode>>,
            prompt_seq: Arc<AtomicUsize>,
            tx: Arc<TokioMutex<Option<mpsc::Sender<HarnessStreamEvent>>>>,
            tx_out: Arc<TokioMutex<Option<mpsc::Sender<HarnessStreamEvent>>>>,
            gate: Arc<Notify>,
        }

        impl HarnessSessionHandle for ScriptedHandle {
            fn prompt(
                &self,
                _text: &str,
                _attachment_blob_ids: &[String],
            ) -> crate::ports::harness::BoxFuture<'_, Result<(), ContractErrorCategory>>
            {
                let n = self.prompt_seq.fetch_add(1, Ordering::SeqCst) + 1;
                let mode = *self
                    .mode
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner);
                let tx_slot = Arc::clone(&self.tx);
                let tx_out_slot = Arc::clone(&self.tx_out);
                let gate = Arc::clone(&self.gate);
                Box::pin(async move {
                    match mode {
                        Mode::FailPromptOnceThenOk if n == 2 => {
                            Err(ContractErrorCategory::InternalUnavailable)
                        }
                        Mode::FailStreamImmediately => {
                            if n == 1 {
                                let tx = tx_slot.lock().await.clone();
                                if let Some(tx) = tx {
                                    let _ = tx_out_slot.lock().await.take();
                                    tokio::spawn(async move {
                                        gate.notified().await;
                                        let _ = tx
                                            .send(HarnessStreamEvent::Failed {
                                                category:
                                                    ContractErrorCategory::InternalUnavailable,
                                                message: "boom".to_owned(),
                                            })
                                            .await;
                                    });
                                }
                            }
                            Ok(())
                        }
                        Mode::DropStreamOnSecondPrompt if n == 1 => {
                            let tx_slot = Arc::clone(&tx_slot);
                            let tx_out_slot = Arc::clone(&tx_out_slot);
                            tokio::spawn(async move {
                                gate.notified().await;
                                let _ = tx_out_slot.lock().await.take();
                                let _ = tx_slot.lock().await.take();
                            });
                            Ok(())
                        }
                        _ => {
                            let tx = tx_slot.lock().await.clone();
                            if let Some(tx) = tx {
                                let _ = tx
                                    .send(HarnessStreamEvent::Delta {
                                        background: false,
                                        display: None,
                                        item_key: format!("tool_{n}"),
                                        subagent_session_id: None,
                                        kind: TimelineItemKind::ToolCall,
                                        is_complete: true,
                                        merge_mode: DeltaMergeMode::Replace,
                                        text_delta: Some(format!("tool-{n}")),
                                    })
                                    .await;
                            }
                            Ok(())
                        }
                    }
                })
            }

            fn cancel(
                &self,
            ) -> crate::ports::harness::BoxFuture<'_, Result<(), ContractErrorCategory>>
            {
                let tx_slot = Arc::clone(&self.tx);
                let _tx_out_slot = Arc::clone(&self.tx_out);
                let gate = Arc::clone(&self.gate);
                Box::pin(async move {
                    // 延迟回传 TurnFinished，模拟 cancel 返回后旧回合才落尾。
                    tokio::spawn(async move {
                        gate.notified().await;
                        if let Some(tx) = tx_slot.lock().await.as_ref() {
                            let _ = tx
                                .send(HarnessStreamEvent::TurnFinished {
                                    stop_reason: "cancelled".to_owned(),
                                })
                                .await;
                        }
                    });
                    Ok(())
                })
            }

            fn shutdown(
                &self,
            ) -> crate::ports::harness::BoxFuture<'_, Result<(), ContractErrorCategory>>
            {
                Box::pin(async { Ok(()) })
            }
        }

        struct ScriptedPort {
            mode: Arc<Mutex<Mode>>,
            gate: Arc<Notify>,
            tx_out: Arc<TokioMutex<Option<mpsc::Sender<HarnessStreamEvent>>>>,
        }

        impl HarnessPort for ScriptedPort {
            fn start_session(
                &self,
                spec: HarnessLaunchSpec,
            ) -> crate::ports::harness::BoxFuture<
                '_,
                Result<OpenedHarnessSession, ContractErrorCategory>,
            > {
                let mode = Arc::clone(&self.mode);
                let gate = Arc::clone(&self.gate);
                let tx_out = Arc::clone(&self.tx_out);
                let native_id = spec
                    .root_session_id
                    .map_or_else(|| "nat-sess020".to_owned(), |id| format!("nat-{id}"));
                Box::pin(async move {
                    let (tx, rx) = mpsc::channel(32);
                    let tx_arc = Arc::new(TokioMutex::new(Some(tx.clone())));
                    *tx_out.lock().await = Some(tx);
                    let handle = Arc::new(ScriptedHandle {
                        mode,
                        prompt_seq: Arc::new(AtomicUsize::new(0)),
                        tx: tx_arc,
                        tx_out: Arc::clone(&tx_out),
                        gate,
                    });
                    Ok(OpenedHarnessSession {
                        native_session_id: Some(native_id),
                        handle,
                        events: rx,

                        session_capabilities: None,

                        initial_model: None,

                        initial_permission_mode: None,
                        initial_session_options: std::collections::BTreeMap::new(),
                    })
                })
            }

            fn resume_session(
                &self,
                spec: HarnessLaunchSpec,
                _native_session_id: String,
            ) -> crate::ports::harness::BoxFuture<
                '_,
                Result<OpenedHarnessSession, ContractErrorCategory>,
            > {
                self.start_session(spec)
            }
        }

        async fn create_session(
            app: &ControlPlaneApp,
            grant: &crate::domain::trust::ConnectionGrant,
            req_id: &str,
        ) -> String {
            match app
                .execute_idempotent_command(
                    grant,
                    req_id,
                    CommandPayload::SessionCreate(SessionCreateParams {
                        workspace_path: env!("CARGO_MANIFEST_DIR").to_owned(),
                        harness_id: "mock".to_owned(),
                        title: None,
                        model: None,
                        permission_mode: None,
                        use_worktree: None,
                        base_branch: None,
                        new_branch: None,
                        session_options: std::collections::BTreeMap::new(),
                    }),
                )
                .await
            {
                CommandOutcome::Ok {
                    response: CommandResponse::SessionCreate(res),
                } => res.session_id,
                other => unreachable!("{other:?}"),
            }
        }

        let mode = Arc::new(Mutex::new(Mode::HoldUntilGate));
        let gate = Arc::new(Notify::new());
        let tx_out = Arc::new(TokioMutex::new(None));
        let port = Arc::new(ScriptedPort {
            mode: Arc::clone(&mode),
            gate: Arc::clone(&gate),
            tx_out: Arc::clone(&tx_out),
        });
        let store = Arc::new(InMemoryControlStore::default());
        let trust = Arc::new(TrustGate::new(
            0x2020,
            super::owner(),
            Box::new(super::FixedJwsVerifier),
        ));
        let blob_port = Arc::new(InMemoryBlobLeasePort::new());
        let app = Arc::new(ControlPlaneApp::with_blob_lease(
            AppConfig::new("cp-sess020"),
            Arc::clone(&trust),
            Arc::clone(&store) as Arc<dyn crate::ports::control_store::ControlStore>,
            Arc::new(StaticRecovery(super::fresh_session())),
            Arc::new(BlockingGateSnapshotSink::new(Arc::new(AtomicBool::new(
                false,
            )))),
            Arc::clone(&port) as Arc<dyn HarnessPort>,
            Arc::clone(&blob_port) as Arc<dyn BlobLeasePort>,
        ));
        let grant = trust
            .admit_local(
                &HelloFrame::current(ClientKind::LocalWorkbench),
                &LocalPeerEvidence::InProcessChannel,
            )
            .unwrap_or_else(|e| unreachable!("{e:?}"));
        let read_tok = grant.read_token().unwrap_or_else(|| unreachable!());

        // 1. 正常排队零提前发射 + cancel 立即 FIFO 留痕 + 迟到 TurnFinished 后新轮次不撞号。
        let s1 = create_session(&app, &grant, "s020-c1").await;
        let mut sub1 = app
            .subscribe_cursor_stream(read_tok, s1.clone(), None)
            .await
            .unwrap_or_else(|e| unreachable!("{e:?}"));
        let _ = app
            .execute_idempotent_command(
                &grant,
                "s020-p1",
                CommandPayload::SessionPrompt(SessionPromptParams {
                    session_id: s1.clone(),
                    text: "active-0".to_owned(),
                    attachment_blob_ids: Vec::new(),
                    effort: None,
                    turn_options: std::collections::BTreeMap::new(),
                }),
            )
            .await;
        for (req, txt) in [("s020-q1", "queued-Q1"), ("s020-q2", "queued-Q2")] {
            let out = app
                .execute_idempotent_command(
                    &grant,
                    req,
                    CommandPayload::SessionPrompt(SessionPromptParams {
                        session_id: s1.clone(),
                        text: txt.to_owned(),
                        attachment_blob_ids: Vec::new(),
                        effort: None,
                        turn_options: std::collections::BTreeMap::new(),
                    }),
                )
                .await;
            assert!(matches!(out, CommandOutcome::Ok { .. }));
        }
        // 排队等待期绝不能提前发射 Q1 / Q2。
        let mut pre_cancel_deltas = Vec::new();
        while let Ok(Some(ev)) =
            tokio::time::timeout(Duration::from_millis(60), sub1.events.recv()).await
        {
            if let SessionStreamEvent::Delta(frame) = ev {
                pre_cancel_deltas.push(frame.delta);
            }
        }
        assert!(
            !pre_cancel_deltas
                .iter()
                .any(|d| matches!(d.text_delta.as_deref(), Some("queued-Q1" | "queued-Q2"))),
            "正常排队等待期不得提前写入时间线"
        );

        let cancel_out = app
            .execute_idempotent_command(
                &grant,
                "s020-cancel",
                CommandPayload::SessionCancel(SessionCancelParams {
                    session_id: s1.clone(),
                }),
            )
            .await;
        assert!(matches!(cancel_out, CommandOutcome::Ok { .. }));

        let mut cancelled_deltas = Vec::new();
        while let Ok(Some(ev)) =
            tokio::time::timeout(Duration::from_millis(80), sub1.events.recv()).await
        {
            if let SessionStreamEvent::Delta(frame) = ev
                && frame.delta.kind == TimelineItemKind::UserPrompt
            {
                cancelled_deltas.push(frame.delta);
            }
        }
        assert_eq!(cancelled_deltas.len(), 2);
        assert_eq!(cancelled_deltas[0].text_delta.as_deref(), Some("queued-Q1"));
        assert_eq!(
            cancelled_deltas[0].prompt_status,
            Some(UserPromptStatus::CancelledQueued)
        );
        assert_eq!(cancelled_deltas[0].turn_index, 1);
        assert!(cancelled_deltas[0].is_complete);
        assert_eq!(cancelled_deltas[1].text_delta.as_deref(), Some("queued-Q2"));
        assert_eq!(
            cancelled_deltas[1].prompt_status,
            Some(UserPromptStatus::CancelledQueued)
        );
        assert_eq!(cancelled_deltas[1].turn_index, 2);

        // 放行旧回合 TurnFinished 到达，随后提交 P3 必须从 turn_index = 3 开始不撞车。
        gate.notify_one();
        tokio::time::sleep(Duration::from_millis(40)).await;
        let _ = app
            .execute_idempotent_command(
                &grant,
                "s020-p3",
                CommandPayload::SessionPrompt(SessionPromptParams {
                    session_id: s1.clone(),
                    text: "next-P3".to_owned(),
                    attachment_blob_ids: Vec::new(),
                    effort: None,
                    turn_options: std::collections::BTreeMap::new(),
                }),
            )
            .await;
        let mut p3_turn = None;
        while let Ok(Some(ev)) =
            tokio::time::timeout(Duration::from_millis(80), sub1.events.recv()).await
        {
            if let SessionStreamEvent::Delta(frame) = ev
                && frame.delta.kind == TimelineItemKind::UserPrompt
                && frame.delta.text_delta.as_deref() == Some("next-P3")
            {
                assert_eq!(frame.delta.prompt_status, None);
                p3_turn = Some(frame.delta.turn_index);
            }
        }
        assert_eq!(
            p3_turn,
            Some(3),
            "取消留痕占用 turn 1/2 后新回合必须为 turn 3"
        );
        // 硬删除 s1 应直接清掉而不是补发。
        let _ = app
            .execute_idempotent_command(
                &grant,
                "s020-del1",
                CommandPayload::SessionDeleteHard(SessionDeleteHardParams {
                    session_id: s1,
                    cleanup_worktree: false,
                }),
            )
            .await;

        // 2. 前序回合 Failed + 下行意外断开合成 Failed 均按 FIFO 留痕。
        for (idx, test_mode) in [Mode::FailStreamImmediately, Mode::DropStreamOnSecondPrompt]
            .into_iter()
            .enumerate()
        {
            *mode
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner) = test_mode;
            let sid = create_session(&app, &grant, &format!("s020-fail-{idx}")).await;
            let mut sub = app
                .subscribe_cursor_stream(read_tok, sid.clone(), None)
                .await
                .unwrap_or_else(|e| unreachable!("{e:?}"));
            let lead_out = app
                .execute_idempotent_command(
                    &grant,
                    &format!("s020-fp0-{idx}"),
                    CommandPayload::SessionPrompt(SessionPromptParams {
                        session_id: sid.clone(),
                        text: "lead".to_owned(),
                        attachment_blob_ids: Vec::new(),
                        effort: None,
                        turn_options: std::collections::BTreeMap::new(),
                    }),
                )
                .await;
            assert!(
                matches!(lead_out, CommandOutcome::Ok { .. }),
                "lead_out={lead_out:?}"
            );
            for q in ["FQ1", "FQ2"] {
                let queued_out = app
                    .execute_idempotent_command(
                        &grant,
                        &format!("s020-fq-{idx}-{q}"),
                        CommandPayload::SessionPrompt(SessionPromptParams {
                            session_id: sid.clone(),
                            text: q.to_owned(),
                            attachment_blob_ids: Vec::new(),
                            effort: None,
                            turn_options: std::collections::BTreeMap::new(),
                        }),
                    )
                    .await;
                assert!(
                    matches!(queued_out, CommandOutcome::Ok { .. }),
                    "queued_out={queued_out:?}"
                );
            }
            gate.notify_one();
            let mut seen = Vec::new();
            let mut non_delta = Vec::new();
            let deadline = tokio::time::Instant::now() + Duration::from_secs(2);
            while tokio::time::Instant::now() < deadline {
                match tokio::time::timeout(Duration::from_millis(80), sub.events.recv()).await {
                    Ok(Some(SessionStreamEvent::Delta(frame))) => {
                        seen.push(frame.delta);
                        if seen
                            .iter()
                            .filter(|d| d.prompt_status == Some(UserPromptStatus::CancelledQueued))
                            .count()
                            == 2
                        {
                            break;
                        }
                    }
                    Ok(Some(other)) => non_delta.push(format!("{other:?}")),
                    Ok(None) => {
                        non_delta.push("ChannelClosed".to_owned());
                        break;
                    }
                    Err(_) => {}
                }
            }
            let cancelled: Vec<_> = seen
                .iter()
                .filter(|d| d.prompt_status == Some(UserPromptStatus::CancelledQueued))
                .collect();
            assert_eq!(
                cancelled.len(),
                2,
                "idx={idx} 未观测到两条 CancelledQueued，seen={seen:?}, non_delta={non_delta:?}"
            );
            assert_eq!(cancelled[0].text_delta.as_deref(), Some("FQ1"));
            assert_eq!(cancelled[1].text_delta.as_deref(), Some("FQ2"));
            assert!(
                seen.iter().any(|d| d.item_key.ends_with(":error")),
                "前序失败事件应先落盘"
            );
        }

        // 3. 出队派发失败 AfterUserPrompt（handle.prompt 报错）分支。
        {
            *mode
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner) = Mode::FailPromptOnceThenOk;
            let sid = create_session(&app, &grant, "s020-after-emit").await;
            let mut sub = app
                .subscribe_cursor_stream(read_tok, sid.clone(), None)
                .await
                .unwrap_or_else(|e| unreachable!("{e:?}"));
            let _ = app
                .execute_idempotent_command(
                    &grant,
                    "ae-p0",
                    CommandPayload::SessionPrompt(SessionPromptParams {
                        session_id: sid.clone(),
                        text: "lead-ae".to_owned(),
                        attachment_blob_ids: Vec::new(),
                        effort: None,
                        turn_options: std::collections::BTreeMap::new(),
                    }),
                )
                .await;
            for q in ["AE-Q1", "AE-Q2"] {
                let _ = app
                    .execute_idempotent_command(
                        &grant,
                        q,
                        CommandPayload::SessionPrompt(SessionPromptParams {
                            session_id: sid.clone(),
                            text: q.to_owned(),
                            attachment_blob_ids: Vec::new(),
                            effort: None,
                            turn_options: std::collections::BTreeMap::new(),
                        }),
                    )
                    .await;
            }
            if let Some(tx) = tx_out.lock().await.as_ref() {
                let _ = tx
                    .send(HarnessStreamEvent::TurnFinished {
                        stop_reason: "end_turn".to_owned(),
                    })
                    .await;
            }
            let mut frames = Vec::new();
            let deadline = tokio::time::Instant::now() + Duration::from_secs(2);
            while tokio::time::Instant::now() < deadline {
                if let Ok(Some(ev)) =
                    tokio::time::timeout(Duration::from_millis(80), sub.events.recv()).await
                    && let SessionStreamEvent::Delta(frame) = ev
                {
                    frames.push(frame.delta);
                    if frames
                        .iter()
                        .any(|d| d.prompt_status == Some(UserPromptStatus::CancelledQueued))
                    {
                        break;
                    }
                }
            }
            let ae_q1 = frames
                .iter()
                .find(|d| d.text_delta.as_deref() == Some("AE-Q1"))
                .expect("已发射 AE-Q1");
            assert_eq!(
                ae_q1.prompt_status, None,
                "已出队发射的 AE-Q1 不应标为 CancelledQueued"
            );
            let ae_q2 = frames
                .iter()
                .find(|d| d.text_delta.as_deref() == Some("AE-Q2"))
                .expect("剩余 AE-Q2 应落盘");
            assert_eq!(ae_q2.prompt_status, Some(UserPromptStatus::CancelledQueued));
        }

        // 4. 宿主停机 shutdown_all() 时将排队项定序落入增量与快照端口。
        *mode
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = Mode::HoldUntilGate;
        let s_sd = create_session(&app, &grant, "s020-shutdown").await;
        let mut sub_sd = app
            .subscribe_cursor_stream(read_tok, s_sd.clone(), None)
            .await
            .unwrap_or_else(|e| unreachable!("{e:?}"));
        let _ = app
            .execute_idempotent_command(
                &grant,
                "sd-p0",
                CommandPayload::SessionPrompt(SessionPromptParams {
                    session_id: s_sd.clone(),
                    text: "lead-sd".to_owned(),
                    attachment_blob_ids: Vec::new(),
                    effort: None,
                    turn_options: std::collections::BTreeMap::new(),
                }),
            )
            .await;
        let _ = app
            .execute_idempotent_command(
                &grant,
                "sd-q1",
                CommandPayload::SessionPrompt(SessionPromptParams {
                    session_id: s_sd,
                    text: "SD-Q1".to_owned(),
                    attachment_blob_ids: Vec::new(),
                    effort: None,
                    turn_options: std::collections::BTreeMap::new(),
                }),
            )
            .await;
        app.shutdown_sessions().await;
        let mut saw_sd_q1 = false;
        while let Ok(Some(ev)) =
            tokio::time::timeout(Duration::from_millis(100), sub_sd.events.recv()).await
        {
            if let SessionStreamEvent::Delta(frame) = ev
                && frame.delta.text_delta.as_deref() == Some("SD-Q1")
                && frame.delta.prompt_status == Some(UserPromptStatus::CancelledQueued)
            {
                saw_sd_q1 = true;
            }
        }
        assert!(
            saw_sd_q1,
            "shutdown_all 必须将排队项以 CancelledQueued 排空落盘"
        );
        let _ = SessionHub::workspace_id_for_canonical("d:/tmp");
    }

    #[tokio::test]
    async fn sess_021_control_plane_actor_blob_claim_and_negative_paths() {
        use crate::domain::session_hub::SessionResourcePolicy;
        use crate::ports::blob::{BlobLeasePort, InMemoryBlobLeasePort, StagedBlobInfo};
        use crate::ports::harness::{
            HarnessLaunchSpec, HarnessPort, HarnessSessionHandle, HarnessStreamEvent,
            OpenedHarnessSession,
        };
        use auriga_protocol::{
            ClientKind, CommandOutcome, CommandPayload, CommandResponse, ContractErrorCategory,
            SessionCreateParams, SessionPromptParams,
        };
        use std::sync::atomic::{AtomicUsize, Ordering};
        use tokio::sync::Mutex as TokioMutex;

        struct CountingBlobPort {
            inner: InMemoryBlobLeasePort,
            claim_calls: AtomicUsize,
        }
        impl BlobLeasePort for CountingBlobPort {
            fn for_lease_group(
                self: Arc<Self>,
                _: &crate::ports::blob::LeaseOwner,
            ) -> Result<Arc<dyn BlobLeasePort>, ContractErrorCategory> {
                Ok(self)
            }

            fn stage_ephemeral_blob(
                &self,
                blob_id: &str,
                owner_client_id: &str,
                media_type: &str,
                bytes: &[u8],
                expires_at_ms: i64,
            ) -> Result<StagedBlobInfo, ContractErrorCategory> {
                self.inner.stage_ephemeral_blob(
                    blob_id,
                    owner_client_id,
                    media_type,
                    bytes,
                    expires_at_ms,
                )
            }

            fn claim_for_session(
                &self,
                blob_ids: &[String],
                root_session_id: &str,
                owner_client_id: &str,
                now_ms: i64,
            ) -> Result<Vec<StagedBlobInfo>, ContractErrorCategory> {
                self.claim_calls.fetch_add(1, Ordering::SeqCst);
                self.inner
                    .claim_for_session(blob_ids, root_session_id, owner_client_id, now_ms)
            }

            fn claim_for_input(
                &self,
                blob_ids: &[String],
                root_session_id: &str,
                owner_client_id: &str,
                permit: crate::ports::blob::InputClaim,
            ) -> Result<Vec<StagedBlobInfo>, ContractErrorCategory> {
                self.claim_calls.fetch_add(1, Ordering::SeqCst);
                self.inner
                    .claim_for_input(blob_ids, root_session_id, owner_client_id, permit)
            }

            fn release_ephemeral(
                &self,
                blob_id: &str,
                owner_client_id: &str,
            ) -> Result<(), ContractErrorCategory> {
                self.inner.release_ephemeral(blob_id, owner_client_id)
            }

            fn release_owner_leases(
                &self,
                owner_client_id: &str,
            ) -> Result<usize, ContractErrorCategory> {
                self.inner.release_owner_leases(owner_client_id)
            }

            fn purge_expired(&self, now_ms: i64) -> Result<usize, ContractErrorCategory> {
                self.inner.purge_expired(now_ms)
            }

            fn put_session_readonly_blob(
                &self,
                blob_id: &str,
                root_session_id: &str,
                media_type: &str,
                bytes: &[u8],
            ) -> Result<StagedBlobInfo, ContractErrorCategory> {
                self.inner
                    .put_session_readonly_blob(blob_id, root_session_id, media_type, bytes)
            }
        }

        struct HoldHandle {
            _tx: mpsc::Sender<HarnessStreamEvent>,
        }
        impl HarnessSessionHandle for HoldHandle {
            fn prompt(
                &self,
                _text: &str,
                _attachment_blob_ids: &[String],
            ) -> crate::ports::harness::BoxFuture<'_, Result<(), ContractErrorCategory>>
            {
                Box::pin(async { Ok(()) })
            }
            fn cancel(
                &self,
            ) -> crate::ports::harness::BoxFuture<'_, Result<(), ContractErrorCategory>>
            {
                Box::pin(async { Ok(()) })
            }
            fn shutdown(
                &self,
            ) -> crate::ports::harness::BoxFuture<'_, Result<(), ContractErrorCategory>>
            {
                Box::pin(async { Ok(()) })
            }
        }

        struct FaultHarnessPort {
            fail_start: AtomicBool,
            fail_resume: AtomicBool,
            last_tx: Arc<TokioMutex<Option<mpsc::Sender<HarnessStreamEvent>>>>,
        }
        impl HarnessPort for FaultHarnessPort {
            fn start_session(
                &self,
                _spec: HarnessLaunchSpec,
            ) -> crate::ports::harness::BoxFuture<
                '_,
                Result<OpenedHarnessSession, ContractErrorCategory>,
            > {
                let fail = self.fail_start.load(Ordering::SeqCst);
                let last_tx = Arc::clone(&self.last_tx);
                Box::pin(async move {
                    if fail {
                        return Err(ContractErrorCategory::InternalUnavailable);
                    }
                    let (tx, rx) = mpsc::channel(16);
                    *last_tx.lock().await = Some(tx.clone());
                    Ok(OpenedHarnessSession {
                        native_session_id: Some("nat-21".to_owned()),
                        handle: Arc::new(HoldHandle { _tx: tx }),
                        events: rx,

                        session_capabilities: None,

                        initial_model: None,

                        initial_permission_mode: None,
                        initial_session_options: std::collections::BTreeMap::new(),
                    })
                })
            }
            fn resume_session(
                &self,
                spec: HarnessLaunchSpec,
                _native_session_id: String,
            ) -> crate::ports::harness::BoxFuture<
                '_,
                Result<OpenedHarnessSession, ContractErrorCategory>,
            > {
                if self.fail_resume.load(Ordering::SeqCst) {
                    return Box::pin(async { Err(ContractErrorCategory::CapabilityUnsupported) });
                }
                self.start_session(spec)
            }
        }

        let store = Arc::new(InMemoryControlStore::default());
        let trust = Arc::new(TrustGate::new(
            0x2121,
            super::owner(),
            Box::new(super::FixedJwsVerifier),
        ));
        let blob_port = Arc::new(CountingBlobPort {
            inner: InMemoryBlobLeasePort::new(),
            claim_calls: AtomicUsize::new(0),
        });
        let last_tx = Arc::new(TokioMutex::new(None));
        let harness_port = Arc::new(FaultHarnessPort {
            fail_start: AtomicBool::new(false),
            fail_resume: AtomicBool::new(false),
            last_tx: Arc::clone(&last_tx),
        });
        let mut cfg = AppConfig::new("cp-sess021");
        cfg.policy = SessionResourcePolicy {
            idle_reclaim_seconds: 3600,
            max_queued_inputs_per_session: 1,
        };
        let app = Arc::new(ControlPlaneApp::with_blob_lease(
            cfg,
            Arc::clone(&trust),
            Arc::clone(&store) as Arc<dyn crate::ports::control_store::ControlStore>,
            Arc::new(StaticRecovery(super::fresh_session())),
            Arc::new(BlockingGateSnapshotSink::new(Arc::new(AtomicBool::new(
                false,
            )))),
            Arc::clone(&harness_port) as Arc<dyn HarnessPort>,
            Arc::clone(&blob_port) as Arc<dyn BlobLeasePort>,
        ));
        let grant = trust
            .admit_local(
                &HelloFrame::current(ClientKind::LocalWorkbench),
                &LocalPeerEvidence::InProcessChannel,
            )
            .unwrap_or_else(|e| unreachable!("{e:?}"));

        for id in [
            "0210000000000001",
            "0210000000000002",
            "0210000000000003",
            "0210000000000004",
            "0210000000000005",
            "0210000000000006",
        ] {
            blob_port
                .stage_ephemeral_blob(id, grant.client_id(), "text/plain", b"data", i64::MAX / 2)
                .unwrap_or_else(|e| unreachable!("{e:?}"));
        }

        let sid_fail_start = match app
            .execute_idempotent_command(
                &grant,
                "c21-fail-start",
                CommandPayload::SessionCreate(SessionCreateParams {
                    workspace_path: env!("CARGO_MANIFEST_DIR").to_owned(),
                    harness_id: "mock".to_owned(),
                    title: None,
                    model: None,
                    permission_mode: None,
                    use_worktree: None,
                    base_branch: None,
                    new_branch: None,
                    session_options: std::collections::BTreeMap::new(),
                }),
            )
            .await
        {
            CommandOutcome::Ok {
                response: CommandResponse::SessionCreate(res),
            } => res.session_id,
            other => unreachable!("{other:?}"),
        };

        // 1. 空提示词与 start_session 失败时绝不认领。
        let empty_out = app
            .execute_idempotent_command(
                &grant,
                "p21-empty",
                CommandPayload::SessionPrompt(SessionPromptParams {
                    session_id: sid_fail_start.clone(),
                    text: "   ".to_owned(),
                    attachment_blob_ids: vec!["0210000000000001".to_owned()],
                    effort: None,
                    turn_options: std::collections::BTreeMap::new(),
                }),
            )
            .await;
        assert!(matches!(
            empty_out,
            CommandOutcome::Err {
                category: ContractErrorCategory::InvalidRequest,
                ..
            }
        ));

        harness_port.fail_start.store(true, Ordering::SeqCst);
        let start_fail_out = app
            .execute_idempotent_command(
                &grant,
                "p21-start-fail",
                CommandPayload::SessionPrompt(SessionPromptParams {
                    session_id: sid_fail_start,
                    text: "hi".to_owned(),
                    attachment_blob_ids: vec!["0210000000000003".to_owned()],
                    effort: None,
                    turn_options: std::collections::BTreeMap::new(),
                }),
            )
            .await;
        assert!(matches!(
            start_fail_out,
            CommandOutcome::Err {
                category: ContractErrorCategory::InternalUnavailable,
                ..
            }
        ));
        harness_port.fail_start.store(false, Ordering::SeqCst);
        assert_eq!(blob_port.claim_calls.load(Ordering::SeqCst), 0);

        // 2. 外部会话 resume 失败时绝不认领且自动登记记录被回滚。
        harness_port.fail_resume.store(true, Ordering::SeqCst);
        let ext_fail = app
            .execute_idempotent_command(
                &grant,
                "ext21-fail",
                CommandPayload::ExternalSessionPrompt(
                    auriga_protocol::ExternalSessionPromptParams {
                        workspace_path: env!("CARGO_MANIFEST_DIR").to_owned(),
                        harness_id: "mock".to_owned(),
                        native_session_id: "ext-nat-21".to_owned(),
                        title: None,
                        text: Some("resume-fail".to_owned()),
                        attachment_blob_ids: vec!["0210000000000004".to_owned()],
                        effort: None,
                        turn_options: std::collections::BTreeMap::new(),
                    },
                ),
            )
            .await;
        assert!(matches!(
            ext_fail,
            CommandOutcome::Err {
                category: ContractErrorCategory::CapabilityUnsupported,
                ..
            }
        ));
        harness_port.fail_resume.store(false, Ordering::SeqCst);
        assert_eq!(blob_port.claim_calls.load(Ordering::SeqCst), 0);
        assert!(
            store
                .list_sessions(true)
                .unwrap_or_default()
                .iter()
                .all(|s| s.native_session_id.as_deref() != Some("ext-nat-21")),
            "外部会话唤醒失败后自动登记必须回滚"
        );

        // 3. 队满拒收零认领 + 入队认领 1 次出队跳过二次认领并成功完结。
        let sid_ok = match app
            .execute_idempotent_command(
                &grant,
                "c21-ok",
                CommandPayload::SessionCreate(SessionCreateParams {
                    workspace_path: env!("CARGO_MANIFEST_DIR").to_owned(),
                    harness_id: "mock".to_owned(),
                    title: None,
                    model: None,
                    permission_mode: None,
                    use_worktree: None,
                    base_branch: None,
                    new_branch: None,
                    session_options: std::collections::BTreeMap::new(),
                }),
            )
            .await
        {
            CommandOutcome::Ok {
                response: CommandResponse::SessionCreate(res),
            } => res.session_id,
            other => unreachable!("{other:?}"),
        };
        let _ = app
            .execute_idempotent_command(
                &grant,
                "p21-active",
                CommandPayload::SessionPrompt(SessionPromptParams {
                    session_id: sid_ok.clone(),
                    text: "active".to_owned(),
                    attachment_blob_ids: Vec::new(),
                    effort: None,
                    turn_options: std::collections::BTreeMap::new(),
                }),
            )
            .await;
        let q1 = app
            .execute_idempotent_command(
                &grant,
                "p21-q1",
                CommandPayload::SessionPrompt(SessionPromptParams {
                    session_id: sid_ok.clone(),
                    text: "q1".to_owned(),
                    attachment_blob_ids: vec!["0210000000000005".to_owned()],
                    effort: None,
                    turn_options: std::collections::BTreeMap::new(),
                }),
            )
            .await;
        assert!(matches!(q1, CommandOutcome::Ok { .. }));
        assert_eq!(blob_port.claim_calls.load(Ordering::SeqCst), 1);

        let q_full = app
            .execute_idempotent_command(
                &grant,
                "p21-qfull",
                CommandPayload::SessionPrompt(SessionPromptParams {
                    session_id: sid_ok.clone(),
                    text: "qfull".to_owned(),
                    attachment_blob_ids: vec!["0210000000000006".to_owned()],
                    effort: None,
                    turn_options: std::collections::BTreeMap::new(),
                }),
            )
            .await;
        assert!(matches!(
            q_full,
            CommandOutcome::Err {
                category: ContractErrorCategory::InvalidRequest,
                ..
            }
        ));
        assert_eq!(
            blob_port.claim_calls.load(Ordering::SeqCst),
            1,
            "队满拒绝绝对不得触发 claim_for_session"
        );
        for un_claimed in [
            "0210000000000001",
            "0210000000000002",
            "0210000000000003",
            "0210000000000004",
            "0210000000000006",
        ] {
            assert!(
                blob_port
                    .inner
                    .get_blob(un_claimed)
                    .is_some_and(|b| b.is_ephemeral),
                "失败路径 Blob {un_claimed} 必须维持临时态"
            );
        }

        // 放行首轮完结，出队派发 q1（含已转正附件 0210000000000005）不得再次调用 claim_for_session 且应成功。
        if let Some(tx) = last_tx.lock().await.as_ref() {
            let _ = tx
                .send(HarnessStreamEvent::TurnFinished {
                    stop_reason: "end_turn".to_owned(),
                })
                .await;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
        assert_eq!(
            blob_port.claim_calls.load(Ordering::SeqCst),
            1,
            "出队派发已入队提示词必须跳过二次认领"
        );
        app.shutdown_sessions().await;
    }

    #[test]
    fn external_preview_budget_enforces_utf8_truncation_escape_explosion_and_item_cap() {
        use crate::ports::harness::{
            ExternalPreviewBudget, ExternalPreviewEntry, MAX_EXTERNAL_PREVIEW_ITEM_TEXT_BYTES,
            MAX_EXTERNAL_PREVIEW_ITEMS,
        };
        use auriga_protocol::{
            CommandOutcome, CommandResponse, ExternalPreviewItem, ExternalSessionPreviewResult,
            MAX_CONTROL_FRAME_BYTES, ServerFrame, TimelineItemKind, codec::encode_frame_bytes,
        };

        // 1. 多字节 UTF-8（中文 + 4 字节 Emoji）跨 4 KiB 截断边界安全且结果 <= 4 KiB。
        let mixed_utf8 = "汉🚀a".repeat(900);
        assert!(mixed_utf8.len() > MAX_EXTERNAL_PREVIEW_ITEM_TEXT_BYTES);
        let mut budget_utf8 = ExternalPreviewBudget::new();
        assert!(budget_utf8.push(ExternalPreviewEntry {
            kind: TimelineItemKind::AssistantMessage,
            text: mixed_utf8,
            is_complete: true,
            subagent_session_id: None,
        }));
        let res_utf8 = budget_utf8.finish();
        assert!(res_utf8.truncated);
        assert_eq!(res_utf8.items.len(), 1);
        assert!(res_utf8.items[0].text.len() <= MAX_EXTERNAL_PREVIEW_ITEM_TEXT_BYTES);
        assert!(res_utf8.items[0].text.ends_with("…[已截断]"));

        // 2. 高转义膨胀率文本（每字符 1 字节在 JSON 序列化为 `\u0000` 膨胀 6 倍）不得击穿 256 KiB 控制帧。
        let escaping_text = "\u{0000}".repeat(MAX_EXTERNAL_PREVIEW_ITEM_TEXT_BYTES);
        let mut budget_escape = ExternalPreviewBudget::new();
        for _ in 0..32 {
            let _ = budget_escape.push(ExternalPreviewEntry {
                kind: TimelineItemKind::ToolCall,
                text: escaping_text.clone(),
                is_complete: true,
                subagent_session_id: None,
            });
        }
        let res_escape = budget_escape.finish();
        assert!(res_escape.truncated);
        assert!(res_escape.items.len() < 32);
        let wire_escape = ServerFrame::CommandResult {
            request_id: "req-escape".to_owned(),
            outcome: CommandOutcome::Ok {
                response: CommandResponse::ExternalSessionPreview(ExternalSessionPreviewResult {
                    native_session_id: "nat-escape".to_owned(),
                    items: res_escape
                        .items
                        .into_iter()
                        .map(|i| ExternalPreviewItem {
                            kind: i.kind,
                            text: i.text,
                            is_complete: i.is_complete,
                            subagent_session_id: i.subagent_session_id,
                        })
                        .collect(),
                    truncated: res_escape.truncated,
                }),
            },
        };
        let encoded_escape = encode_frame_bytes(&wire_escape).unwrap_or_else(|e| panic!("{e}"));
        assert!(encoded_escape.len() < MAX_CONTROL_FRAME_BYTES);

        // 3. 短消息恰好达到 512 条上限时不截断，第 513 条触发截断且 should_drop_remaining 为 true。
        let mut budget_cap = ExternalPreviewBudget::new();
        for idx in 0..MAX_EXTERNAL_PREVIEW_ITEMS {
            assert!(budget_cap.push(ExternalPreviewEntry {
                kind: TimelineItemKind::UserPrompt,
                text: format!("m{idx}"),
                is_complete: true,
                subagent_session_id: None,
            }));
        }
        assert!(!budget_cap.is_truncated());
        assert!(!budget_cap.should_drop_remaining());
        assert!(!budget_cap.push(ExternalPreviewEntry {
            kind: TimelineItemKind::UserPrompt,
            text: "overflow".to_owned(),
            is_complete: true,
            subagent_session_id: None,
        }));
        assert!(budget_cap.should_drop_remaining());
        let res_cap = budget_cap.finish();
        assert!(res_cap.truncated);
        assert_eq!(res_cap.items.len(), MAX_EXTERNAL_PREVIEW_ITEMS);
    }

    #[tokio::test]
    async fn control_plane_external_session_preview_enforces_frame_budget_fallback() {
        use crate::ports::harness::{
            BoxFuture, ExternalPreviewEntry, ExternalPreviewResult, HarnessLaunchSpec, HarnessPort,
            OpenedHarnessSession,
        };
        use auriga_protocol::{
            ClientFrame, ClientKind, CommandOutcome, CommandPayload, CommandResponse,
            ExternalSessionPreviewParams, MAX_CONTROL_FRAME_BYTES, ServerFrame, TimelineItemKind,
            codec::encode_frame_bytes,
        };

        struct OversizedPreviewPort;

        impl HarnessPort for OversizedPreviewPort {
            fn start_session(
                &self,
                _spec: HarnessLaunchSpec,
            ) -> BoxFuture<'_, Result<OpenedHarnessSession, ContractErrorCategory>> {
                Box::pin(async { Err(ContractErrorCategory::CapabilityUnsupported) })
            }

            fn resume_session(
                &self,
                _spec: HarnessLaunchSpec,
                _native_session_id: String,
            ) -> BoxFuture<'_, Result<OpenedHarnessSession, ContractErrorCategory>> {
                Box::pin(async { Err(ContractErrorCategory::CapabilityUnsupported) })
            }

            fn preview_external_session(
                &self,
                _spec: HarnessLaunchSpec,
                _native_session_id: String,
            ) -> BoxFuture<'_, Result<ExternalPreviewResult, ContractErrorCategory>> {
                // 故意模拟一个未遵守预算的驱动桩返回 > 512 KiB 文本，验证控制面出口兜底。
                let items = (0..80)
                    .map(|idx| ExternalPreviewEntry {
                        kind: TimelineItemKind::AssistantMessage,
                        text: format!("chunk-{idx}-{}", "x".repeat(8 * 1024)),
                        is_complete: true,
                        subagent_session_id: None,
                    })
                    .collect();
                Box::pin(async move {
                    Ok(ExternalPreviewResult {
                        items,
                        truncated: false,
                    })
                })
            }
        }

        let trust = Arc::new(TrustGate::new(
            0xE1,
            super::owner(),
            Box::new(super::FixedJwsVerifier),
        ));
        let app = Arc::new(ControlPlaneApp::new(
            AppConfig::new("cp-preview-guard"),
            Arc::clone(&trust),
            Arc::new(InMemoryControlStore::default()),
            Arc::new(StaticRecovery(super::fresh_session())),
            Arc::new(BlockingGateSnapshotSink::new(Arc::new(AtomicBool::new(
                false,
            )))),
            Arc::new(OversizedPreviewPort),
        ));

        let grant = trust
            .admit_local(
                &HelloFrame::current(ClientKind::LocalWorkbench),
                &LocalPeerEvidence::InProcessChannel,
            )
            .unwrap_or_else(|e| unreachable!("{e:?}"));
        let cmd = ClientFrame::Command {
            request_id: "req-cp-preview-oversized".to_owned(),
            command: CommandPayload::ExternalSessionPreview(ExternalSessionPreviewParams {
                workspace_path: env!("CARGO_MANIFEST_DIR").to_owned(),
                harness_id: "codex".to_owned(),
                native_session_id: "nat-oversized".to_owned(),
            }),
        };
        let ClientFrame::Command {
            request_id,
            command,
        } = cmd
        else {
            unreachable!()
        };
        let outcome = app
            .execute_idempotent_command(&grant, &request_id, command)
            .await;
        let CommandOutcome::Ok {
            response: CommandResponse::ExternalSessionPreview(preview),
        } = &outcome
        else {
            panic!("预期返回裁剪后的 ExternalSessionPreview：{outcome:?}");
        };
        assert!(preview.truncated);
        assert!(!preview.items.is_empty());
        assert!(preview.items.len() < 80);
        let frame = ServerFrame::CommandResult {
            request_id,
            outcome,
        };
        let encoded = encode_frame_bytes(&frame).unwrap_or_else(|e| panic!("{e}"));
        assert!(encoded.len() < MAX_CONTROL_FRAME_BYTES);
    }
}

mod superset_control_tests {
    use std::collections::{BTreeMap, HashMap};
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
    use std::sync::{Arc, Mutex};

    use auriga_protocol::{
        AccessScope, ClientKind, CommandOutcome, CommandPayload, ContractErrorCategory,
        DeviceAssertion, DriverTrackWire, FileDiffChangeKind, HarnessCapabilities, HelloFrame,
        ReviewTargetWire, SessionCreateParams, SessionForkParams, SessionListParams,
        SessionPromptParams, SessionRevertParams, SessionReviewParams, SessionSteerParams,
        TimelineDelta, TimelineEventStamp, TimelineGeneration, TimelineItemKind,
        TokenUsageBreakdownWire, TurnUsagePayload,
    };
    use tokio::sync::{Notify, mpsc};

    use crate::app::{AppConfig, ControlPlaneApp};
    use crate::domain::session_hub::SessionStreamEvent;
    use crate::domain::trust::{
        ConnectionGrant, DeviceSignatureVerifier, LocalPeerEvidence, OsUserId, PairedDevice,
        PairedDeviceKind, TrustGate,
    };
    use crate::ports::blob::{BlobLeasePort, StagedBlobInfo};
    use crate::ports::control_store::{ControlStore, InMemoryControlStore};
    use crate::ports::harness::{
        BoxFuture, HarnessFileDiffItem, HarnessLaunchSpec, HarnessPort, HarnessSessionHandle,
        HarnessStreamEvent, OpenedHarnessSession,
    };
    use crate::ports::snapshot::{
        RevertSnapshotResult, SnapshotReadSource, SnapshotRecoverySource, SnapshotRecoveryState,
        SnapshotWriteSink,
    };

    struct StaticRec(SnapshotRecoveryState);
    impl SnapshotRecoverySource for StaticRec {
        fn recovery_state(&self, _root_session_id: &str) -> SnapshotRecoveryState {
            self.0
        }
    }

    #[derive(Default)]
    struct MemSnapshotState {
        deltas: Vec<(String, TimelineEventStamp, TimelineDelta)>,
        anchors: HashMap<(String, TimelineGeneration), BTreeMap<u32, String>>,
    }

    struct MemSnapshotPort {
        state: Mutex<MemSnapshotState>,
        fail_next_revert: AtomicBool,
    }

    impl MemSnapshotPort {
        fn new() -> Self {
            Self {
                state: Mutex::new(MemSnapshotState::default()),
                fail_next_revert: AtomicBool::new(false),
            }
        }
    }

    impl SnapshotWriteSink for MemSnapshotPort {
        fn mark_session_active(&self, _root_session_id: &str) {}

        fn append_delta(
            &self,
            root_session_id: &str,
            stamp: TimelineEventStamp,
            _merge_mode: auriga_protocol::DeltaMergeMode,
            delta: TimelineDelta,
        ) {
            if let Ok(mut g) = self.state.lock() {
                g.deltas.push((root_session_id.to_owned(), stamp, delta));
            }
        }

        fn flush_session_clean(&self, _root_session_id: &str) {}

        fn record_turn_anchor(
            &self,
            root_session_id: &str,
            generation: TimelineGeneration,
            turn_index: u32,
            native_turn_id: &str,
        ) {
            if let Ok(mut g) = self.state.lock() {
                g.anchors
                    .entry((root_session_id.to_owned(), generation))
                    .or_default()
                    .insert(turn_index, native_turn_id.to_owned());
            }
        }

        fn revert_session_turns(
            &self,
            root_session_id: &str,
            new_generation: TimelineGeneration,
            before_turn_index: u32,
        ) -> Result<RevertSnapshotResult, ContractErrorCategory> {
            if self.fail_next_revert.swap(false, Ordering::AcqRel) {
                return Err(ContractErrorCategory::InternalUnavailable);
            }
            let mut g = self
                .state
                .lock()
                .map_err(|_| ContractErrorCategory::InternalUnavailable)?;
            g.deltas
                .retain(|(sid, _, d)| sid != root_session_id || d.turn_index < before_turn_index);
            let mut preserved = Vec::new();
            let keys: Vec<(String, TimelineGeneration)> = g
                .anchors
                .keys()
                .filter(|(sid, _)| sid == root_session_id)
                .cloned()
                .collect();
            for key in keys {
                if let Some(map) = g.anchors.remove(&key) {
                    for (t, nt) in map {
                        if t < before_turn_index {
                            preserved.push((t, nt));
                        }
                    }
                }
            }
            let new_map: BTreeMap<u32, String> = preserved.iter().cloned().collect();
            g.anchors
                .insert((root_session_id.to_owned(), new_generation), new_map);
            Ok(RevertSnapshotResult {
                last_event_seq: 0,
                preserved_anchors: preserved,
            })
        }
    }

    impl SnapshotReadSource for MemSnapshotPort {
        fn query_history_page(
            &self,
            root_session_id: &str,
            _generation: Option<TimelineGeneration>,
            _subagent_session_id: Option<&str>,
            _direction: auriga_protocol::TurnPageDirectionWire,
            _cursor_turn: Option<u32>,
            _turns_per_page: u16,
        ) -> Result<auriga_protocol::SessionHistoryPageResult, ContractErrorCategory> {
            Ok(auriga_protocol::SessionHistoryPageResult {
                boundary_seq: None,
                recovery_id: None,
                required_scopes: None,
                first_turn: None,
                last_turn: None,
                first_turn_complete: None,
                last_turn_complete: None,
                next_continuation: None,
                session_id: root_session_id.to_owned(),
                subagent_session_id: None,
                generation: Some(TimelineGeneration::new(1, 1)),
                persisted_watermark_seq: 0,
                items: Vec::new(),
                next_cursor_turn: None,
                has_write_gap: false,
            })
        }

        fn list_subagents(
            &self,
            root_session_id: &str,
            _generation: Option<TimelineGeneration>,
            _parent_session_id: Option<&str>,
        ) -> Result<auriga_protocol::SessionSubagentsListResult, ContractErrorCategory> {
            Ok(auriga_protocol::SessionSubagentsListResult {
                session_id: root_session_id.to_owned(),
                generation: Some(TimelineGeneration::new(1, 1)),
                subagents: Vec::new(),
            })
        }

        fn list_turn_anchors(
            &self,
            root_session_id: &str,
            generation: TimelineGeneration,
        ) -> Result<Vec<(u32, String)>, ContractErrorCategory> {
            let g = self
                .state
                .lock()
                .map_err(|_| ContractErrorCategory::InternalUnavailable)?;
            Ok(g.anchors
                .get(&(root_session_id.to_owned(), generation))
                .map(|m| m.iter().map(|(k, v)| (*k, v.clone())).collect())
                .unwrap_or_default())
        }
    }

    type SteerClaim = (Vec<String>, String, String);

    #[derive(Default)]
    struct MemBlobPort {
        readonly_blobs: Mutex<HashMap<String, Vec<u8>>>,
        claims: Mutex<Vec<SteerClaim>>,
    }

    impl BlobLeasePort for MemBlobPort {
        fn for_lease_group(
            self: Arc<Self>,
            _: &crate::ports::blob::LeaseOwner,
        ) -> Result<Arc<dyn BlobLeasePort>, ContractErrorCategory> {
            Ok(self)
        }

        fn stage_ephemeral_blob(
            &self,
            _blob_id: &str,
            _owner_client_id: &str,
            _media_type: &str,
            _bytes: &[u8],
            _expires_at_ms: i64,
        ) -> Result<StagedBlobInfo, ContractErrorCategory> {
            Err(ContractErrorCategory::CapabilityUnsupported)
        }

        fn claim_for_session(
            &self,
            blob_ids: &[String],
            root_session_id: &str,
            owner_client_id: &str,
            _now_ms: i64,
        ) -> Result<Vec<StagedBlobInfo>, ContractErrorCategory> {
            self.claims.lock().unwrap().push((
                blob_ids.to_vec(),
                root_session_id.to_owned(),
                owner_client_id.to_owned(),
            ));
            Ok(Vec::new())
        }

        fn claim_for_input(
            &self,
            blob_ids: &[String],
            root_session_id: &str,
            owner_client_id: &str,
            permit: crate::ports::blob::InputClaim,
        ) -> Result<Vec<StagedBlobInfo>, ContractErrorCategory> {
            let mut claims = self.claims.lock().unwrap();
            if !permit.try_commit() {
                return Err(ContractErrorCategory::InternalUnavailable);
            }
            claims.push((
                blob_ids.to_vec(),
                root_session_id.to_owned(),
                owner_client_id.to_owned(),
            ));
            Ok(Vec::new())
        }

        fn release_ephemeral(
            &self,
            _blob_id: &str,
            _owner_client_id: &str,
        ) -> Result<(), ContractErrorCategory> {
            Ok(())
        }

        fn release_owner_leases(
            &self,
            _owner_client_id: &str,
        ) -> Result<usize, ContractErrorCategory> {
            Ok(0)
        }

        fn purge_expired(&self, _now_ms: i64) -> Result<usize, ContractErrorCategory> {
            Ok(0)
        }

        fn put_session_readonly_blob(
            &self,
            blob_id: &str,
            root_session_id: &str,
            media_type: &str,
            bytes: &[u8],
        ) -> Result<StagedBlobInfo, ContractErrorCategory> {
            if let Ok(mut g) = self.readonly_blobs.lock() {
                g.insert(blob_id.to_owned(), bytes.to_vec());
            }
            Ok(StagedBlobInfo {
                blob_id: blob_id.to_owned(),
                owner_client_id: root_session_id.to_owned(),
                media_type: media_type.to_owned(),
                byte_len: u64::try_from(bytes.len()).unwrap_or(u64::MAX),
                sha256_hex: String::new(),
                is_ephemeral: false,
                expires_at_ms: None,
                root_session_id: Some(root_session_id.to_owned()),
            })
        }
    }

    struct SupersetFakeSession {
        events_tx: mpsc::Sender<HarnessStreamEvent>,
        last_effort: Arc<Mutex<Option<String>>>,
        steer_calls: Arc<AtomicUsize>,
        hot_revert_calls: Arc<AtomicUsize>,
        review_calls: Arc<AtomicUsize>,
        release_active_turn: Arc<Notify>,
        block_first_turn: Arc<AtomicBool>,
    }

    impl SupersetFakeSession {
        fn prompt_inner(
            &self,
            effort: Option<&str>,
        ) -> BoxFuture<'static, Result<(), ContractErrorCategory>> {
            if let Ok(mut g) = self.last_effort.lock() {
                *g = effort.map(str::to_owned);
            }
            let tx = self.events_tx.clone();
            let block = self.block_first_turn.swap(false, Ordering::AcqRel);
            let release = Arc::clone(&self.release_active_turn);
            Box::pin(async move {
                let _ = tx
                    .send(HarnessStreamEvent::TurnStarted {
                        native_turn_id: "native-turn-0".to_owned(),
                    })
                    .await;
                if block {
                    tokio::spawn(async move {
                        release.notified().await;
                        let _ = tx
                            .send(HarnessStreamEvent::TurnFinished {
                                stop_reason: "end_turn".to_owned(),
                            })
                            .await;
                    });
                } else {
                    let utf8_huge = "中".repeat(7000); // 21,000 bytes (> 16 KiB single file cap)
                    let second_huge = "代码补丁".repeat(12000); // > 64 KiB total frame cap
                    let _ = tx
                        .send(HarnessStreamEvent::FileDiff {
                            item_key: "diff:1".to_owned(),
                            item_id: "diff-1".to_owned(),
                            files: vec![
                                HarnessFileDiffItem {
                                    path: "src/a.rs".to_owned(),
                                    kind: FileDiffChangeKind::Update,
                                    move_path: Some("src/a_renamed.rs".to_owned()),
                                    diff: utf8_huge,
                                },
                                HarnessFileDiffItem {
                                    path: "src/b.rs".to_owned(),
                                    kind: FileDiffChangeKind::Add,
                                    move_path: None,
                                    diff: second_huge,
                                },
                            ],
                            is_complete: true,
                        })
                        .await;
                    let breakdown = TokenUsageBreakdownWire {
                        input_tokens: 120,
                        cached_input_tokens: 30,
                        cache_write_input_tokens: 15,
                        output_tokens: 40,
                        reasoning_output_tokens: 10,
                        total_tokens: 160,
                    };
                    let _ = tx
                        .send(HarnessStreamEvent::TurnUsage {
                            usage: TurnUsagePayload {
                                last: breakdown,
                                total: breakdown,
                                model_context_window: Some(200_000),
                            },
                        })
                        .await;
                    let _ = tx
                        .send(HarnessStreamEvent::TurnFinished {
                            stop_reason: "end_turn".to_owned(),
                        })
                        .await;
                }
                Ok(())
            })
        }
    }

    impl HarnessSessionHandle for SupersetFakeSession {
        fn prompt(
            &self,
            _text: &str,
            _attachment_blob_ids: &[String],
        ) -> BoxFuture<'_, Result<(), ContractErrorCategory>> {
            self.prompt_inner(None)
        }

        fn prompt_with_effort<'a>(
            &'a self,
            _text: &'a str,
            _attachment_blob_ids: &'a [String],
            effort: Option<&'a str>,
        ) -> BoxFuture<'a, Result<(), ContractErrorCategory>> {
            self.prompt_inner(effort)
        }

        fn steer<'a>(
            &'a self,
            _text: &'a str,
            _attachment_blob_ids: &'a [String],
            expected_native_turn_id: &'a str,
        ) -> BoxFuture<'a, Result<String, ContractErrorCategory>> {
            self.steer_calls.fetch_add(1, Ordering::Relaxed);
            let turn_id = expected_native_turn_id.to_owned();
            Box::pin(async move { Ok(turn_id) })
        }

        fn revert_thread<'a>(
            &'a self,
            _before_native_turn_id: &'a str,
        ) -> BoxFuture<'a, Result<(), ContractErrorCategory>> {
            self.hot_revert_calls.fetch_add(1, Ordering::Relaxed);
            Box::pin(async { Ok(()) })
        }

        fn start_review(
            &self,
            _target: ReviewTargetWire,
        ) -> BoxFuture<'_, Result<String, ContractErrorCategory>> {
            self.review_calls.fetch_add(1, Ordering::Relaxed);
            let hold = self.block_first_turn.swap(false, Ordering::AcqRel);
            let release = self.release_active_turn.clone();
            let tx = self.events_tx.clone();
            Box::pin(async move {
                let _ = tx
                    .send(HarnessStreamEvent::TurnStarted {
                        native_turn_id: "review-turn-1".to_owned(),
                    })
                    .await;
                if hold {
                    tokio::spawn(async move {
                        release.notified().await;
                        let _ = tx
                            .send(HarnessStreamEvent::TurnFinished {
                                stop_reason: "cancelled".to_owned(),
                            })
                            .await;
                    });
                } else {
                    let _ = tx
                        .send(HarnessStreamEvent::TurnFinished {
                            stop_reason: "end_turn".to_owned(),
                        })
                        .await;
                }
                Ok("review-turn-1".to_owned())
            })
        }

        fn cancel(&self) -> BoxFuture<'_, Result<(), ContractErrorCategory>> {
            self.release_active_turn.notify_one();
            Box::pin(async { Ok(()) })
        }

        fn shutdown(&self) -> BoxFuture<'_, Result<(), ContractErrorCategory>> {
            self.release_active_turn.notify_waiters();
            Box::pin(async { Ok(()) })
        }
    }

    struct SupersetFakeHarnessPort {
        caps: HarnessCapabilities,
        last_effort: Arc<Mutex<Option<String>>>,
        steer_calls: Arc<AtomicUsize>,
        hot_revert_calls: Arc<AtomicUsize>,
        cold_revert_calls: Arc<AtomicUsize>,
        review_calls: Arc<AtomicUsize>,
        fork_calls: Arc<AtomicUsize>,
        deny_fork: AtomicBool,
        cold_revert_unsupported: AtomicBool,
        block_first_turn: Arc<AtomicBool>,
        release_active_turn: Arc<Notify>,
    }

    impl SupersetFakeHarnessPort {
        fn native_codex() -> Self {
            Self {
                caps: HarnessCapabilities {
                    driver_track: DriverTrackWire::Native,
                    supports_effort: true,
                    supported_efforts: vec![
                        "low".to_owned(),
                        "medium".to_owned(),
                        "high".to_owned(),
                        "xhigh".to_owned(),
                    ],
                    supports_steer: true,
                    supports_fork: true,
                    supports_revert: true,
                    supports_review: true,
                    supports_structured_diff: true,
                    supports_usage_telemetry: true,
                    ..HarnessCapabilities::default()
                },
                last_effort: Arc::new(Mutex::new(None)),
                steer_calls: Arc::new(AtomicUsize::new(0)),
                hot_revert_calls: Arc::new(AtomicUsize::new(0)),
                cold_revert_calls: Arc::new(AtomicUsize::new(0)),
                review_calls: Arc::new(AtomicUsize::new(0)),
                fork_calls: Arc::new(AtomicUsize::new(0)),
                deny_fork: AtomicBool::new(false),
                cold_revert_unsupported: AtomicBool::new(false),
                block_first_turn: Arc::new(AtomicBool::new(false)),
                release_active_turn: Arc::new(Notify::new()),
            }
        }
    }

    impl HarnessPort for SupersetFakeHarnessPort {
        fn capabilities_for_binding(
            &self,
            _: HarnessLaunchSpec,
            _: Option<&str>,
        ) -> Option<HarnessCapabilities> {
            let mut caps = self.caps.clone();
            caps.supports_fork &= !self.deny_fork.load(Ordering::Relaxed);
            Some(caps)
        }
        fn start_session(
            &self,
            _spec: HarnessLaunchSpec,
        ) -> BoxFuture<'_, Result<OpenedHarnessSession, ContractErrorCategory>> {
            let (tx, rx) = mpsc::channel(64);
            let handle = Arc::new(SupersetFakeSession {
                events_tx: tx,
                last_effort: Arc::clone(&self.last_effort),
                steer_calls: Arc::clone(&self.steer_calls),
                hot_revert_calls: Arc::clone(&self.hot_revert_calls),
                review_calls: Arc::clone(&self.review_calls),
                release_active_turn: Arc::clone(&self.release_active_turn),
                block_first_turn: Arc::clone(&self.block_first_turn),
            });
            Box::pin(async move {
                Ok(OpenedHarnessSession {
                    native_session_id: Some("codex-thread:nat-root-1".to_owned()),
                    handle,
                    events: rx,

                    session_capabilities: None,

                    initial_model: None,

                    initial_permission_mode: None,
                    initial_session_options: std::collections::BTreeMap::new(),
                })
            })
        }

        fn resume_session(
            &self,
            _spec: HarnessLaunchSpec,
            native_session_id: String,
        ) -> BoxFuture<'_, Result<OpenedHarnessSession, ContractErrorCategory>> {
            let (tx, rx) = mpsc::channel(64);
            let handle = Arc::new(SupersetFakeSession {
                events_tx: tx,
                last_effort: Arc::clone(&self.last_effort),
                steer_calls: Arc::clone(&self.steer_calls),
                hot_revert_calls: Arc::clone(&self.hot_revert_calls),
                review_calls: Arc::clone(&self.review_calls),
                release_active_turn: Arc::clone(&self.release_active_turn),
                block_first_turn: Arc::clone(&self.block_first_turn),
            });
            Box::pin(async move {
                Ok(OpenedHarnessSession {
                    native_session_id: Some(native_session_id),
                    handle,
                    events: rx,

                    session_capabilities: None,

                    initial_model: None,

                    initial_permission_mode: None,
                    initial_session_options: std::collections::BTreeMap::new(),
                })
            })
        }

        fn capabilities(&self, _harness_id: &str) -> BoxFuture<'_, HarnessCapabilities> {
            let caps = self.caps.clone();
            Box::pin(async move { caps })
        }

        fn fork_thread(
            &self,
            _spec: HarnessLaunchSpec,
            _source_native_session_id: String,
        ) -> BoxFuture<'_, Result<String, ContractErrorCategory>> {
            let seq = self.fork_calls.fetch_add(1, Ordering::Relaxed) + 1;
            if self.deny_fork.load(Ordering::Relaxed) {
                return Box::pin(async { Err(ContractErrorCategory::CapabilityUnsupported) });
            }
            Box::pin(async move { Ok(format!("codex-thread:forked-{seq}")) })
        }

        fn revert_thread(
            &self,
            _spec: HarnessLaunchSpec,
            _native_session_id: String,
            _before_native_turn_id: String,
        ) -> BoxFuture<'_, Result<(), ContractErrorCategory>> {
            self.cold_revert_calls.fetch_add(1, Ordering::Relaxed);
            if self.cold_revert_unsupported.load(Ordering::Acquire) {
                return Box::pin(async { Err(ContractErrorCategory::CapabilityUnsupported) });
            }
            Box::pin(async { Ok(()) })
        }
    }

    struct AllowSig;
    impl DeviceSignatureVerifier for AllowSig {
        fn verify(&self, _pk: &[u8], _assertion: &DeviceAssertion) -> bool {
            true
        }
    }

    fn build_superset_app(
        block_first_turn: bool,
    ) -> (
        Arc<ControlPlaneApp>,
        Arc<SupersetFakeHarnessPort>,
        Arc<MemSnapshotPort>,
        Arc<MemBlobPort>,
        ConnectionGrant,
        ConnectionGrant,
    ) {
        let owner_id = OsUserId::new("owner-1000").unwrap_or_else(|| unreachable!());
        let trust = Arc::new(TrustGate::new(0xC0DE, owner_id.clone(), Box::new(AllowSig)));
        let store = Arc::new(InMemoryControlStore::new());
        let rec = Arc::new(StaticRec(super::fresh_session()));
        let snap = Arc::new(MemSnapshotPort::new());
        let blob = Arc::new(MemBlobPort::default());
        let harness = Arc::new(SupersetFakeHarnessPort::native_codex());
        harness
            .block_first_turn
            .store(block_first_turn, Ordering::Release);

        let mut cfg = AppConfig::new("node-superset");
        cfg.stream_coalescer_max_bytes = 64 * 1024;
        let app = Arc::new(
            ControlPlaneApp::with_blob_lease(
                cfg,
                Arc::clone(&trust),
                store,
                rec,
                snap.clone(),
                harness.clone(),
                blob.clone(),
            )
            .with_snapshot_reader(snap.clone()),
        );
        let owner_grant = trust
            .admit_local(
                &HelloFrame::current(ClientKind::LocalWorkbench),
                &LocalPeerEvidence::InProcessChannel,
            )
            .unwrap_or_else(|_| unreachable!());
        assert_eq!(owner_grant.access_scope(), AccessScope::LocalOwner);
        let ro_grant = trust
            .admit_local(
                &HelloFrame::current(ClientKind::LocalAdminCli),
                &LocalPeerEvidence::OsPeerCredential(owner_id),
            )
            .unwrap_or_else(|_| unreachable!());
        (app, harness, snap, blob, owner_grant, ro_grant)
    }

    #[tokio::test]
    async fn control_plane_diff_anti_bloat_df_cas_usage_and_effort() {
        let (app, harness, snap, blob, owner, _ro) = build_superset_app(false);
        let CommandOutcome::Ok {
            response: auriga_protocol::CommandResponse::SessionCreate(created),
        } = app
            .execute_idempotent_command(
                &owner,
                "sc-1",
                CommandPayload::SessionCreate(SessionCreateParams {
                    workspace_path: "D:/repo".to_owned(),
                    harness_id: "codex".to_owned(),
                    title: None,
                    model: None,
                    permission_mode: None,
                    use_worktree: None,
                    base_branch: None,
                    new_branch: None,
                    session_options: std::collections::BTreeMap::new(),
                }),
            )
            .await
        else {
            panic!("session_create must succeed");
        };
        let created = app
            .session_list(
                owner.read_token().unwrap(),
                auriga_protocol::SessionListParams::default(),
            )
            .await
            .unwrap()
            .sessions
            .into_iter()
            .find(|row| row.session_id == created.session_id)
            .unwrap();
        assert!(created.capabilities.supports_steer);
        assert!(created.capabilities.supports_fork);

        let sub = app
            .subscribe_cursor_stream(
                owner.read_token().unwrap_or_else(|| unreachable!()),
                created.session_id.clone(),
                None,
            )
            .await
            .expect("subscribe cursor stream");
        let mut rx = sub.events;

        let prompt_out = app
            .execute_idempotent_command(
                &owner,
                "sp-1",
                CommandPayload::SessionPrompt(SessionPromptParams {
                    session_id: created.session_id.clone(),
                    text: "refactor cleanly".to_owned(),
                    attachment_blob_ids: Vec::new(),
                    effort: Some("high".to_owned()),
                    turn_options: std::collections::BTreeMap::new(),
                }),
            )
            .await;
        assert!(matches!(prompt_out, CommandOutcome::Ok { .. }));
        assert_eq!(
            harness.last_effort.lock().ok().and_then(|g| g.clone()),
            Some("high".to_owned())
        );

        let mut saw_diff = false;
        let mut saw_usage = false;
        let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(2);
        while tokio::time::Instant::now() < deadline && (!saw_diff || !saw_usage) {
            if let Ok(Some(ev)) =
                tokio::time::timeout(std::time::Duration::from_millis(200), rx.recv()).await
                && let SessionStreamEvent::Delta(frame) = ev
            {
                if let Some(fd) = frame.delta.file_diff {
                    saw_diff = true;
                    assert_eq!(fd.files.len(), 2);
                    let f0 = &fd.files[0];
                    assert!(f0.truncated);
                    assert!(f0.preview.len() <= 16 * 1024);
                    assert!(std::str::from_utf8(f0.preview.as_bytes()).is_ok());
                    let bid0 = f0.diff_blob_id.as_deref().expect("df blob generated");
                    assert!(bid0.starts_with("df-") && bid0.len() == 35);
                    let total_preview: usize = fd.files.iter().map(|e| e.preview.len()).sum();
                    assert!(total_preview <= 64 * 1024);
                }
                if let Some(tu) = frame.delta.turn_usage {
                    saw_usage = true;
                    assert_eq!(tu.total.cache_write_input_tokens, 15);
                    assert_eq!(tu.model_context_window, Some(200_000));
                }
            }
        }
        assert!(
            saw_diff && saw_usage,
            "must observe both FileDiff and TurnUsage"
        );
        let cas_count = blob.readonly_blobs.lock().map_or(0, |g| g.len());
        assert_eq!(cas_count, 2, "both oversized diffs must offload to df- CAS");
        let recorded_deltas = snap.state.lock().map_or(0, |g| g.deltas.len());
        assert!(recorded_deltas >= 2);
        app.shutdown_sessions().await;
    }

    // 使用真实的命令授权、邮箱与执行体；计数端口记录完整的认领批次。
    async fn steer_target(app: &ControlPlaneApp, owner: &ConnectionGrant, active: bool) -> String {
        let CommandOutcome::Ok {
            response: auriga_protocol::CommandResponse::SessionCreate(created),
        } = app
            .execute_idempotent_command(
                owner,
                "make",
                CommandPayload::SessionCreate(SessionCreateParams {
                    workspace_path: env!("CARGO_MANIFEST_DIR").into(),
                    harness_id: "codex".into(),
                    title: None,
                    model: None,
                    permission_mode: None,
                    use_worktree: None,
                    base_branch: None,
                    new_branch: None,
                    session_options: BTreeMap::new(),
                }),
            )
            .await
        else {
            panic!("create")
        };
        let sid = created.session_id;
        if active {
            let reply = app
                .execute_idempotent_command(
                    owner,
                    "initial",
                    CommandPayload::SessionPrompt(SessionPromptParams {
                        session_id: sid.clone(),
                        text: "held".into(),
                        attachment_blob_ids: vec![],
                        effort: None,
                        turn_options: BTreeMap::new(),
                    }),
                )
                .await;
            assert!(matches!(reply, CommandOutcome::Ok { .. }));
            // 事件和邮箱独立到达，用不含附件的成功追加确认原生回合已开始。
            for n in 0.. {
                let reply = app
                    .execute_idempotent_command(
                        owner,
                        &format!("ready-{n}"),
                        CommandPayload::SessionSteer(SessionSteerParams {
                            session_id: sid.clone(),
                            text: "ready".into(),
                            attachment_blob_ids: vec![],
                        }),
                    )
                    .await;
                if matches!(reply, CommandOutcome::Ok { .. }) {
                    break;
                }
                assert!(matches!(
                    reply,
                    CommandOutcome::Err {
                        category: ContractErrorCategory::InvalidRequest,
                        ..
                    }
                ));
                tokio::task::yield_now().await;
            }
        }
        sid
    }

    fn steer_principal(
        app: &ControlPlaneApp,
        owner: &ConnectionGrant,
        notifier: bool,
    ) -> ConnectionGrant {
        let (device, kind, client) = if notifier {
            (
                "steer-notifier",
                PairedDeviceKind::Notifier {
                    notifier_scope_id: 91,
                },
                ClientKind::RemoteNotifierRelay,
            )
        } else {
            (
                "steer-client",
                PairedDeviceKind::Client,
                ClientKind::RemoteSessionClient,
            )
        };
        app.trust()
            .approve_pairing(
                owner.admin_token().unwrap(),
                PairedDevice {
                    device_id: device.into(),
                    kind,
                    public_key: vec![1, 2, 3],
                },
            )
            .unwrap();
        app.trust()
            .admit_remote(
                &HelloFrame::current(client),
                &DeviceAssertion {
                    device_id: device.into(),
                    compact_jws: "test-jws".into(),
                },
            )
            .unwrap()
    }

    async fn lost_steer(active: bool, skipped: u8, delivered: bool) {
        use ContractErrorCategory::{InternalUnavailable, InvalidRequest, Unauthorized};
        let (app, harness, _, blob, owner, admin) = build_superset_app(true);
        let remote = steer_principal(&app, &owner, false);
        let notifier = steer_principal(&app, &owner, true);
        let sid = steer_target(&app, &owner, active).await;
        let ids = vec![
            "blob-last-0000001".to_owned(),
            "blob-first-000001".to_owned(),
        ];
        let cmd = CommandPayload::SessionSteer(SessionSteerParams {
            session_id: sid.clone(),
            text: "  data\n".into(),
            attachment_blob_ids: ids.clone(),
        });
        for actor in [&notifier, &admin] {
            let result = app
                .execute_idempotent_command(actor, "forbidden", cmd.clone())
                .await;
            assert!(matches!(
                result,
                CommandOutcome::Err {
                    category: Unauthorized,
                    ..
                }
            ));
        }
        assert_ne!(owner.client_id(), remote.client_id());
        assert!(blob.claims.lock().unwrap().is_empty());
        let before = harness.steer_calls.load(Ordering::Relaxed);
        assert_eq!(before, usize::from(active));
        let request = app.execute_idempotent_command(&remote, "steer", cmd);
        let result = app
            .session_hub()
            .intercept_steer(&sid, skipped, delivered, request)
            .await;
        let expect_delivery = active && skipped == 1;
        assert_eq!(
            harness.steer_calls.load(Ordering::Relaxed),
            before + usize::from(expect_delivery)
        );
        if delivered || skipped == 2 {
            assert!(
                matches!(
                    result,
                    CommandOutcome::Err {
                        category: InternalUnavailable,
                        ..
                    }
                ),
                "lost reply or second close"
            );
        } else if active {
            assert!(
                matches!(result, CommandOutcome::Ok {response: auriga_protocol::CommandResponse::SessionSteer(ref reply)} if reply.turn_id == "native-turn-0" && reply.session_id == sid)
            );
        } else {
            assert!(matches!(
                result,
                CommandOutcome::Err {
                    category: InvalidRequest,
                    ..
                }
            ));
        }
        let claims = std::mem::take(&mut *blob.claims.lock().unwrap());
        if expect_delivery {
            assert_eq!(claims, [(ids, sid.clone(), remote.client_id().to_owned())]);
        } else {
            assert!(claims.is_empty());
        }
        assert_eq!(app.session_hub().live_summaries()[&sid].is_running, active);
        harness.release_active_turn.notify_one();
        app.shutdown_sessions().await;
    }

    #[tokio::test]
    async fn dbnd_007_dispatch_dropped_before_actor_can_retry_once() {
        for (active, attempts) in [(true, 1), (false, 1), (true, 2)] {
            tokio::time::timeout(
                std::time::Duration::from_secs(5),
                lost_steer(active, attempts, false),
            )
            .await
            .expect("unclaimed request");
        }
    }

    #[tokio::test]
    async fn dbnd_007_dispatch_lost_reply_after_delivery_never_retries() {
        tokio::time::timeout(std::time::Duration::from_secs(5), lost_steer(true, 1, true))
            .await
            .expect("delivered request");
    }

    #[tokio::test]
    #[allow(clippy::too_many_lines)]
    async fn control_plane_steer_fork_revert_review_and_rbac_boundaries() {
        let (app, harness, snap, _blob, owner, ro) = build_superset_app(true);
        let CommandOutcome::Ok {
            response: auriga_protocol::CommandResponse::SessionCreate(created),
        } = app
            .execute_idempotent_command(
                &owner,
                "sc-2",
                CommandPayload::SessionCreate(SessionCreateParams {
                    workspace_path: "D:/repo".to_owned(),
                    harness_id: "codex".to_owned(),
                    title: None,
                    model: None,
                    permission_mode: None,
                    use_worktree: None,
                    base_branch: None,
                    new_branch: None,
                    session_options: std::collections::BTreeMap::new(),
                }),
            )
            .await
        else {
            panic!("session_create must succeed");
        };

        // 1. 空闲阶段 steer 必须拒绝（InvalidRequest）。
        let idle_steer = app
            .execute_idempotent_command(
                &owner,
                "st-idle",
                CommandPayload::SessionSteer(SessionSteerParams {
                    session_id: created.session_id.clone(),
                    text: "steer idle".to_owned(),
                    attachment_blob_ids: Vec::new(),
                }),
            )
            .await;
        assert!(matches!(
            idle_steer,
            CommandOutcome::Err {
                category: ContractErrorCategory::InvalidRequest,
                ..
            }
        ));

        // 2. 启动阻塞回合，验证活跃期间并发 steer 穿透不阻塞且返回 turn_id。
        let p_out = app
            .execute_idempotent_command(
                &owner,
                "sp-run",
                CommandPayload::SessionPrompt(SessionPromptParams {
                    session_id: created.session_id.clone(),
                    text: "long running".to_owned(),
                    attachment_blob_ids: Vec::new(),
                    effort: None,
                    turn_options: std::collections::BTreeMap::new(),
                }),
            )
            .await;
        assert!(matches!(p_out, CommandOutcome::Ok { .. }));
        tokio::time::sleep(std::time::Duration::from_millis(30)).await;

        let active_steer = app
            .execute_idempotent_command(
                &owner,
                "st-act",
                CommandPayload::SessionSteer(SessionSteerParams {
                    session_id: created.session_id.clone(),
                    text: "focus security".to_owned(),
                    attachment_blob_ids: Vec::new(),
                }),
            )
            .await;
        assert!(matches!(
            active_steer,
            CommandOutcome::Ok {
                response: auriga_protocol::CommandResponse::SessionSteer(ref r)
            } if r.turn_id == "native-turn-0"
        ));
        assert_eq!(harness.steer_calls.load(Ordering::Relaxed), 1);

        // 释放活跃回合。
        harness.release_active_turn.notify_waiters();
        tokio::time::sleep(std::time::Duration::from_millis(30)).await;

        // 3. ReadOnly 凭据对 fork / revert / review / steer 均返回 Unauthorized。
        for (rid, cmd) in [
            (
                "ro-fork",
                CommandPayload::SessionFork(SessionForkParams {
                    session_id: created.session_id.clone(),
                    use_worktree: None,
                    base_branch: None,
                    new_branch: None,
                }),
            ),
            (
                "ro-rev",
                CommandPayload::SessionRevert(SessionRevertParams {
                    session_id: created.session_id.clone(),
                    before_turn_index: 0,
                }),
            ),
            (
                "ro-review",
                CommandPayload::SessionReview(SessionReviewParams {
                    session_id: created.session_id.clone(),
                    target: ReviewTargetWire::UncommittedChanges,
                }),
            ),
        ] {
            let denied = app.execute_idempotent_command(&ro, rid, cmd).await;
            assert!(matches!(
                denied,
                CommandOutcome::Err {
                    category: ContractErrorCategory::Unauthorized,
                    ..
                }
            ));
        }

        // 4. Owner 执行 fork 与 review。
        let forked = app
            .execute_idempotent_command(
                &owner,
                "ok-fork",
                CommandPayload::SessionFork(SessionForkParams {
                    session_id: created.session_id.clone(),
                    use_worktree: None,
                    base_branch: None,
                    new_branch: None,
                }),
            )
            .await;
        assert!(matches!(
            forked,
            CommandOutcome::Ok {
                response: auriga_protocol::CommandResponse::SessionFork(ref r)
            } if r.source_session_id == created.session_id && r.forked_session_id != created.session_id
        ));

        harness.deny_fork.store(true, Ordering::Relaxed);
        for request in ["unsupported-fork", "retry-fork"] {
            let result = app
                .execute_idempotent_command(
                    &owner,
                    request,
                    CommandPayload::SessionFork(SessionForkParams {
                        session_id: created.session_id.clone(),
                        use_worktree: None,
                        base_branch: None,
                        new_branch: None,
                    }),
                )
                .await;
            assert!(matches!(
                result,
                CommandOutcome::Err {
                    category: ContractErrorCategory::CapabilityUnsupported,
                    ..
                }
            ));
            let hub = app.session_hub();
            for caps in [
                hub.live_summaries()[&created.session_id]
                    .capabilities
                    .clone(),
                hub.session_configs()[&created.session_id]
                    .capabilities
                    .clone(),
            ] {
                let caps = caps.unwrap();
                assert!(!caps.supports_fork && caps.supports_review);
            }
        }
        assert_eq!(harness.fork_calls.load(Ordering::Relaxed), 2);

        let reviewed = app
            .execute_idempotent_command(
                &owner,
                "ok-review",
                CommandPayload::SessionReview(SessionReviewParams {
                    session_id: created.session_id.clone(),
                    target: ReviewTargetWire::UncommittedChanges,
                }),
            )
            .await;
        assert!(matches!(reviewed, CommandOutcome::Ok { .. }));
        assert_eq!(harness.review_calls.load(Ordering::Relaxed), 1);

        // 5. 热会话 revert（turn_index=0），验证新 generation、锚点裁剪与 filesystem_unchanged == true。
        let sub = app
            .subscribe_cursor_stream(
                owner.read_token().unwrap_or_else(|| unreachable!()),
                created.session_id.clone(),
                None,
            )
            .await
            .expect("subscribe stream before revert");
        let mut rx = sub.events;
        let rev_ok = app
            .execute_idempotent_command(
                &owner,
                "ok-revert",
                CommandPayload::SessionRevert(SessionRevertParams {
                    session_id: created.session_id.clone(),
                    before_turn_index: 0,
                }),
            )
            .await;
        let CommandOutcome::Ok {
            response: auriga_protocol::CommandResponse::SessionRevert(rev_res),
        } = rev_ok
        else {
            panic!("session_revert must succeed: {rev_ok:?}");
        };
        assert!(rev_res.filesystem_unchanged);
        assert_ne!(rev_res.generation, created.generation);
        let new_gen = rev_res.generation;
        assert!(
            snap.list_turn_anchors(&created.session_id, new_gen)
                .unwrap_or_default()
                .is_empty(),
            "revert to turn 0 must clear turn anchors"
        );
        // 旧订阅端在消费完前序增量后必须收到指向新代际的 Reset（或随 Actor 关闭终止）。
        let mut saw_reset = false;
        let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(2);
        while tokio::time::Instant::now() < deadline {
            match tokio::time::timeout(std::time::Duration::from_millis(200), rx.recv()).await {
                Ok(Some(SessionStreamEvent::Reset(g))) => {
                    assert_eq!(g, new_gen);
                    saw_reset = true;
                    break;
                }
                Ok(Some(_)) => {}
                Ok(None) | Err(_) => break,
            }
        }
        assert!(saw_reset, "热会话 revert 后订阅流必须收到 Reset(new_gen)");

        app.shutdown_sessions().await;
    }

    struct MinimalFallbackSession {
        prompts: AtomicUsize,
    }

    impl MinimalFallbackSession {
        fn new() -> Self {
            Self {
                prompts: AtomicUsize::new(0),
            }
        }
    }

    impl HarnessSessionHandle for MinimalFallbackSession {
        fn prompt(
            &self,
            _text: &str,
            _attachment_blob_ids: &[String],
        ) -> BoxFuture<'_, Result<(), ContractErrorCategory>> {
            self.prompts.fetch_add(1, Ordering::Relaxed);
            Box::pin(async { Ok(()) })
        }

        fn cancel(&self) -> BoxFuture<'_, Result<(), ContractErrorCategory>> {
            Box::pin(async { Ok(()) })
        }

        fn shutdown(&self) -> BoxFuture<'_, Result<(), ContractErrorCategory>> {
            Box::pin(async { Ok(()) })
        }
    }

    #[tokio::test]
    #[allow(clippy::too_many_lines)]
    async fn control_plane_busy_guards_revert_failures_remote_rbac_and_effort_default() {
        // 1. 直接验证 HarnessSessionHandle 默认实现：携带非空 effort 时必拒绝 CapabilityUnsupported，禁止静默丢弃。
        let fallback_handle = MinimalFallbackSession::new();
        assert_eq!(
            fallback_handle
                .prompt_with_effort("hello", &[], Some("high"))
                .await,
            Err(ContractErrorCategory::CapabilityUnsupported)
        );
        assert_eq!(fallback_handle.prompts.load(Ordering::Relaxed), 0);
        assert_eq!(
            fallback_handle.prompt_with_effort("hello", &[], None).await,
            Ok(())
        );
        assert_eq!(fallback_handle.prompts.load(Ordering::Relaxed), 1);
        assert_eq!(
            fallback_handle.steer("s", &[], "t-0").await,
            Err(ContractErrorCategory::CapabilityUnsupported)
        );
        assert_eq!(
            fallback_handle.revert_thread("t-0").await,
            Err(ContractErrorCategory::CapabilityUnsupported)
        );
        assert_eq!(
            fallback_handle
                .start_review(ReviewTargetWire::UncommittedChanges)
                .await,
            Err(ContractErrorCategory::CapabilityUnsupported)
        );

        // 2. 构建同时具备 LocalOwner、RemoteClient 与 RemoteNotifier 授权的 ControlPlaneApp。
        let owner_id = OsUserId::new("owner-1000").unwrap_or_else(|| unreachable!());
        let trust = Arc::new(TrustGate::new(0xC0DF, owner_id, Box::new(AllowSig)));
        let store = Arc::new(InMemoryControlStore::new());
        let rec = Arc::new(StaticRec(super::fresh_session()));
        let snap = Arc::new(MemSnapshotPort::new());
        let blob = Arc::new(MemBlobPort::default());
        let harness = Arc::new(SupersetFakeHarnessPort::native_codex());
        harness.block_first_turn.store(true, Ordering::Release);

        let mut cfg = AppConfig::new("node-superset-rbac");
        cfg.stream_coalescer_max_bytes = 64 * 1024;
        let app = Arc::new(
            ControlPlaneApp::with_blob_lease(
                cfg,
                Arc::clone(&trust),
                store.clone(),
                rec,
                snap.clone(),
                harness.clone(),
                blob,
            )
            .with_snapshot_reader(snap.clone()),
        );
        let owner = trust
            .admit_local(
                &HelloFrame::current(ClientKind::LocalWorkbench),
                &LocalPeerEvidence::InProcessChannel,
            )
            .unwrap_or_else(|_| unreachable!());
        let admin_token = owner.admin_token().unwrap_or_else(|| unreachable!());
        trust
            .approve_pairing(
                admin_token,
                PairedDevice {
                    device_id: "superset-client".to_owned(),
                    kind: PairedDeviceKind::Client,
                    public_key: vec![1, 2, 3],
                },
            )
            .expect("approve remote client");
        trust
            .approve_pairing(
                admin_token,
                PairedDevice {
                    device_id: "superset-notifier".to_owned(),
                    kind: PairedDeviceKind::Notifier {
                        notifier_scope_id: 0x7777,
                    },
                    public_key: vec![4, 5, 6],
                },
            )
            .expect("approve remote notifier");
        let remote_client = trust
            .admit_remote(
                &HelloFrame::current(ClientKind::RemoteSessionClient),
                &DeviceAssertion {
                    device_id: "superset-client".to_owned(),
                    compact_jws: "valid-jws".to_owned(),
                },
            )
            .expect("admit remote client");
        assert_eq!(remote_client.access_scope(), AccessScope::RemoteClient);
        let remote_notifier = trust
            .admit_remote(
                &HelloFrame::current(ClientKind::RemoteNotifierRelay),
                &DeviceAssertion {
                    device_id: "superset-notifier".to_owned(),
                    compact_jws: "valid-jws".to_owned(),
                },
            )
            .expect("admit remote notifier");
        assert_eq!(remote_notifier.access_scope(), AccessScope::RemoteNotifier);

        let CommandOutcome::Ok {
            response: auriga_protocol::CommandResponse::SessionCreate(created),
        } = app
            .execute_idempotent_command(
                &owner,
                "sc-rbac",
                CommandPayload::SessionCreate(SessionCreateParams {
                    workspace_path: "D:/repo".to_owned(),
                    harness_id: "codex".to_owned(),
                    title: None,
                    model: None,
                    permission_mode: None,
                    use_worktree: None,
                    base_branch: None,
                    new_branch: None,
                    session_options: std::collections::BTreeMap::new(),
                }),
            )
            .await
        else {
            panic!("session_create must succeed");
        };

        let sub = app
            .subscribe_cursor_stream(
                owner.read_token().unwrap_or_else(|| unreachable!()),
                created.session_id.clone(),
                None,
            )
            .await
            .expect("subscribe stream");
        let mut rx = sub.events;

        // 3. 启动活跃回合：RemoteClient 带 effort 放行，RemoteNotifier 带 effort 与 steer 均返回 Unauthorized。
        let notifier_prompt_denied = app
            .execute_idempotent_command(
                &remote_notifier,
                "rn-effort",
                CommandPayload::SessionPrompt(SessionPromptParams {
                    session_id: created.session_id.clone(),
                    text: "notifier prompt".to_owned(),
                    attachment_blob_ids: Vec::new(),
                    effort: Some("high".to_owned()),
                    turn_options: std::collections::BTreeMap::new(),
                }),
            )
            .await;
        assert!(matches!(
            notifier_prompt_denied,
            CommandOutcome::Err {
                category: ContractErrorCategory::Unauthorized,
                ..
            }
        ));

        let rc_prompt = app
            .execute_idempotent_command(
                &remote_client,
                "rc-effort",
                CommandPayload::SessionPrompt(SessionPromptParams {
                    session_id: created.session_id.clone(),
                    text: "remote active prompt".to_owned(),
                    attachment_blob_ids: Vec::new(),
                    effort: Some("medium".to_owned()),
                    turn_options: std::collections::BTreeMap::new(),
                }),
            )
            .await;
        assert!(matches!(rc_prompt, CommandOutcome::Ok { .. }));
        tokio::time::sleep(std::time::Duration::from_millis(30)).await;

        let notifier_steer_denied = app
            .execute_idempotent_command(
                &remote_notifier,
                "rn-steer",
                CommandPayload::SessionSteer(SessionSteerParams {
                    session_id: created.session_id.clone(),
                    text: "notifier steer".to_owned(),
                    attachment_blob_ids: Vec::new(),
                }),
            )
            .await;
        assert!(matches!(
            notifier_steer_denied,
            CommandOutcome::Err {
                category: ContractErrorCategory::Unauthorized,
                ..
            }
        ));
        assert_eq!(harness.steer_calls.load(Ordering::Relaxed), 0);

        let rc_steer_ok = app
            .execute_idempotent_command(
                &remote_client,
                "rc-steer",
                CommandPayload::SessionSteer(SessionSteerParams {
                    session_id: created.session_id.clone(),
                    text: "remote steer".to_owned(),
                    attachment_blob_ids: Vec::new(),
                }),
            )
            .await;
        assert!(matches!(rc_steer_ok, CommandOutcome::Ok { .. }));
        assert_eq!(harness.steer_calls.load(Ordering::Relaxed), 1);

        // 4. 活跃期间拒绝 revert / fork / review。
        for (cmd_id, busy_cmd) in [
            (
                "busy-revert",
                CommandPayload::SessionRevert(SessionRevertParams {
                    session_id: created.session_id.clone(),
                    before_turn_index: 0,
                }),
            ),
            (
                "busy-fork",
                CommandPayload::SessionFork(SessionForkParams {
                    session_id: created.session_id.clone(),
                    use_worktree: None,
                    base_branch: None,
                    new_branch: None,
                }),
            ),
            (
                "busy-review",
                CommandPayload::SessionReview(SessionReviewParams {
                    session_id: created.session_id.clone(),
                    target: ReviewTargetWire::UncommittedChanges,
                }),
            ),
        ] {
            let rejected = app
                .execute_idempotent_command(&owner, cmd_id, busy_cmd)
                .await;
            assert!(
                matches!(
                    rejected,
                    CommandOutcome::Err {
                        category: ContractErrorCategory::InvalidRequest,
                        ..
                    }
                ),
                "{cmd_id} must be rejected while turn active"
            );
        }
        assert_eq!(harness.hot_revert_calls.load(Ordering::Relaxed), 0);
        assert_eq!(harness.fork_calls.load(Ordering::Relaxed), 0);
        assert_eq!(harness.review_calls.load(Ordering::Relaxed), 0);

        let summary = async || {
            app.session_list(
                owner.read_token().expect("read"),
                SessionListParams {
                    include_archived: false,
                },
            )
            .await
            .expect("list")
            .sessions
            .into_iter()
            .find(|s| s.session_id == created.session_id)
            .expect("source")
        };
        let wait_idle = async || {
            tokio::time::timeout(std::time::Duration::from_secs(3), async {
                loop {
                    let state = summary().await;
                    if !state.is_running && state.queued_inputs == 0 {
                        break;
                    }
                    tokio::task::yield_now().await;
                }
            })
            .await
            .expect("session returns to idle");
        };
        harness.release_active_turn.notify_one();
        wait_idle().await;

        // 5. 越界 beforeTurnIndex 拒收。
        let oob_rev = app
            .execute_idempotent_command(
                &owner,
                "rev-oob",
                CommandPayload::SessionRevert(SessionRevertParams {
                    session_id: created.session_id.clone(),
                    before_turn_index: 99,
                }),
            )
            .await;
        assert!(matches!(
            oob_rev,
            CommandOutcome::Err {
                category: ContractErrorCategory::InvalidRequest,
                ..
            }
        ));

        // 6. 本地 revert_session_turns 返回失败时拒绝伪造新代际，原 generation 与历史保持不变。
        snap.fail_next_revert.store(true, Ordering::Release);
        let local_fail_rev = app
            .execute_idempotent_command(
                &owner,
                "rev-local-fail",
                CommandPayload::SessionRevert(SessionRevertParams {
                    session_id: created.session_id.clone(),
                    before_turn_index: 0,
                }),
            )
            .await;
        assert!(matches!(
            local_fail_rev,
            CommandOutcome::Err {
                category: ContractErrorCategory::InternalUnavailable,
                ..
            }
        ));
        let CommandOutcome::Ok {
            response: auriga_protocol::CommandResponse::SessionList(list_after_fail),
        } = app
            .execute_idempotent_command(
                &owner,
                "list-after-fail",
                CommandPayload::SessionList(SessionListParams {
                    include_archived: false,
                }),
            )
            .await
        else {
            panic!("session_list must succeed");
        };
        let summary_after_fail = list_after_fail
            .sessions
            .iter()
            .find(|s| s.session_id == created.session_id)
            .expect("session summary present");
        assert_eq!(summary_after_fail.generation, created.generation);

        let anchors_after_fail = snap
            .list_turn_anchors(&created.session_id, created.generation)
            .expect("list turn anchors");
        assert!(
            !anchors_after_fail.is_empty(),
            "revert 失败后原代际锚点必须完整保留"
        );
        let deltas_after_fail = snap.state.lock().map_or(0, |g| {
            g.deltas
                .iter()
                .filter(|(sid, _, _)| sid == &created.session_id)
                .count()
        });
        assert!(deltas_after_fail > 0, "revert 失败后原历史增量必须完整保留");

        // 7. SessionReview 携带 Custom instructions 时，控制面发射合成 UserPrompt 且绝不透传明文 instructions。
        let secret_instr = "CUSTOM_REVIEW_SECRET_INSTRUCTIONS_9981";
        let rev_custom = app
            .execute_idempotent_command(
                &owner,
                "rev-custom-secret",
                CommandPayload::SessionReview(SessionReviewParams {
                    session_id: created.session_id.clone(),
                    target: ReviewTargetWire::Custom {
                        instructions: secret_instr.to_owned(),
                    },
                }),
            )
            .await;
        assert!(matches!(rev_custom, CommandOutcome::Ok { .. }));
        let mut saw_synthetic_review_prompt = false;
        let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(2);
        while tokio::time::Instant::now() < deadline {
            if let Ok(Some(ev)) =
                tokio::time::timeout(std::time::Duration::from_millis(150), rx.recv()).await
                && let SessionStreamEvent::Delta(frame) = ev
                && frame.delta.kind == TimelineItemKind::UserPrompt
                && let Some(txt) = frame.delta.text_delta.as_deref()
                && txt.starts_with("[代码审查]")
            {
                assert!(
                    !txt.contains(secret_instr),
                    "合成 UserPrompt 绝不能包含 Custom.instructions 明文: {txt}"
                );
                saw_synthetic_review_prompt = true;
                break;
            }
        }
        assert!(
            saw_synthetic_review_prompt,
            "SessionReview 必须发射脱敏合成 UserPrompt"
        );

        wait_idle().await;
        let fork = || {
            CommandPayload::SessionFork(SessionForkParams {
                session_id: created.session_id.clone(),
                use_worktree: None,
                base_branch: None,
                new_branch: None,
            })
        };
        let review = || {
            CommandPayload::SessionReview(SessionReviewParams {
                session_id: created.session_id.clone(),
                target: ReviewTargetWire::UncommittedChanges,
            })
        };
        let source_snapshot = || {
            let state = snap.state.lock().expect("snapshot");
            (
                state
                    .deltas
                    .iter()
                    .filter(|(sid, _, _)| sid == &created.session_id)
                    .cloned()
                    .collect::<Vec<_>>(),
                state
                    .anchors
                    .get(&(created.session_id.clone(), created.generation))
                    .cloned(),
            )
        };
        let before = source_snapshot();
        assert!(!before.0.is_empty());
        let source = store.get_session(&created.session_id).unwrap().unwrap();
        let CommandOutcome::Ok {
            response: auriga_protocol::CommandResponse::SessionFork(child),
        } = app
            .execute_idempotent_command(&remote_client, "remote-fork", fork())
            .await
        else {
            panic!("remote fork")
        };
        let derived = store
            .get_session(&child.forked_session_id)
            .unwrap()
            .unwrap();
        assert_eq!(child.source_session_id, created.session_id);
        assert_ne!(child.forked_session_id, created.session_id);
        assert_ne!(child.generation, created.generation);
        assert!(source.native_session_id.is_some() && derived.native_session_id.is_some());
        assert_ne!(source.native_session_id, derived.native_session_id);
        assert_eq!(
            store.get_session(&created.session_id).unwrap().unwrap(),
            source
        );
        assert_eq!(summary().await.generation, created.generation);
        assert_eq!(source_snapshot(), before);

        // 保持审查在途，再排入一条输入，拒绝派生和第二次审查。
        harness.block_first_turn.store(true, Ordering::Release);
        assert!(matches!(
            app.execute_idempotent_command(&remote_client, "remote-review", review())
                .await,
            CommandOutcome::Ok { .. }
        ));
        assert!(summary().await.is_running);
        assert!(matches!(
            app.execute_idempotent_command(
                &owner,
                "queue-during-review",
                CommandPayload::SessionPrompt(SessionPromptParams {
                    session_id: created.session_id.clone(),
                    text: "queued".to_owned(),
                    attachment_blob_ids: vec![],
                    effort: None,
                    turn_options: BTreeMap::new()
                })
            )
            .await,
            CommandOutcome::Ok { .. }
        ));
        assert_eq!(summary().await.queued_inputs, 1);
        for (key, cmd) in [("queued-fork", fork()), ("queued-review", review())] {
            assert!(matches!(
                app.execute_idempotent_command(&remote_client, key, cmd)
                    .await,
                CommandOutcome::Err {
                    category: ContractErrorCategory::InvalidRequest,
                    ..
                }
            ));
        }
        assert_eq!(harness.review_calls.load(Ordering::Relaxed), 2);
        assert_eq!(harness.fork_calls.load(Ordering::Relaxed), 1);
        assert!(matches!(
            app.execute_idempotent_command(
                &owner,
                "cancel-review",
                CommandPayload::SessionCancel(auriga_protocol::SessionCancelParams {
                    session_id: created.session_id.clone()
                })
            )
            .await,
            CommandOutcome::Ok { .. }
        ));
        wait_idle().await;
        app.shutdown_sessions().await;
    }
}

mod c01_contract_stubs_tests {
    use std::sync::Arc;

    use auriga_protocol::{
        ClientKind, CommandOutcome, CommandPayload, CommandResponse, ContractErrorCategory,
        DeltaMergeMode, HarnessRuntimeConfigItem, HelloFrame, PairingRequestDecideParams,
        RemotePeerRole, SessionArchiveParams, SessionConfigUpdateParams, SessionCreateParams,
        SessionDeleteHardParams, SessionForkParams, SessionRenameParams, TimelineDelta,
        TimelineEventStamp,
    };

    use crate::app::{AppConfig, ControlPlaneApp};
    use crate::domain::ops::{CommandDurability, command_durability};
    use crate::domain::trust::{LocalPeerEvidence, PairedDevice, PairedDeviceKind, TrustGate};
    use crate::ports::control_store::InMemoryControlStore;
    use crate::ports::harness::{
        BoxFuture, HarnessLaunchSpec, HarnessPort, HarnessSessionHandle, OpenedHarnessSession,
    };
    use crate::ports::snapshot::{
        SnapshotRecoverySource, SnapshotRecoveryState, SnapshotWriteSink,
    };

    struct DefaultStubHarnessPort;

    impl HarnessPort for DefaultStubHarnessPort {
        fn start_session(
            &self,
            _spec: HarnessLaunchSpec,
        ) -> BoxFuture<'_, Result<OpenedHarnessSession, ContractErrorCategory>> {
            Box::pin(async { Err(ContractErrorCategory::CapabilityUnsupported) })
        }

        fn resume_session(
            &self,
            _spec: HarnessLaunchSpec,
            _native_session_id: String,
        ) -> BoxFuture<'_, Result<OpenedHarnessSession, ContractErrorCategory>> {
            Box::pin(async { Err(ContractErrorCategory::CapabilityUnsupported) })
        }

        fn list_harness_configs(
            &self,
        ) -> BoxFuture<'_, Result<Vec<HarnessRuntimeConfigItem>, ContractErrorCategory>> {
            Box::pin(async { Ok(Vec::new()) })
        }
    }

    struct DummySessionHandle;

    impl HarnessSessionHandle for DummySessionHandle {
        fn prompt(
            &self,
            _text: &str,
            _attachment_blob_ids: &[String],
        ) -> BoxFuture<'_, Result<(), ContractErrorCategory>> {
            Box::pin(async { Ok(()) })
        }

        fn cancel(&self) -> BoxFuture<'_, Result<(), ContractErrorCategory>> {
            Box::pin(async { Ok(()) })
        }

        fn shutdown(&self) -> BoxFuture<'_, Result<(), ContractErrorCategory>> {
            Box::pin(async { Ok(()) })
        }
    }

    struct StubRecovery(SnapshotRecoveryState);

    impl SnapshotRecoverySource for StubRecovery {
        fn recovery_state(&self, _root_session_id: &str) -> SnapshotRecoveryState {
            self.0
        }
    }

    struct StubSnapshotSink;

    impl SnapshotWriteSink for StubSnapshotSink {
        fn mark_session_active(&self, _root_session_id: &str) {}

        fn append_delta(
            &self,
            _root_session_id: &str,
            _stamp: TimelineEventStamp,
            _merge_mode: DeltaMergeMode,
            _delta: TimelineDelta,
        ) {
        }

        fn flush_session_clean(&self, _root_session_id: &str) {}
    }

    #[tokio::test]
    #[allow(clippy::too_many_lines)]
    async fn prot_030_031_032_c01_control_plane_stubs_durability_and_guards() {
        // 1. 静态持久级别归类核查。
        assert_eq!(
            command_durability(&CommandPayload::SessionRename(SessionRenameParams {
                session_id: "s1".to_owned(),
                title: Some("T".to_owned()),
            })),
            CommandDurability::Persistent
        );
        assert_eq!(
            command_durability(&CommandPayload::SessionConfigUpdate(
                SessionConfigUpdateParams {
                    session_id: "s1".to_owned(),
                    model: Some("gpt-5.4".to_owned()),
                    permission_mode: None,
                    session_options: std::collections::BTreeMap::new(),
                }
            )),
            CommandDurability::Persistent
        );

        // 2. HarnessSessionHandle::set_session_config 默认返回 CapabilityUnsupported。
        let dummy_handle = DummySessionHandle;
        assert_eq!(
            dummy_handle
                .set_session_config(&crate::ports::harness::SessionOptionPatch {
                    model: Some("gpt-5.4".to_owned()),
                    permission_mode: Some("workspace-write".to_owned()),
                    session_options: std::collections::BTreeMap::new(),
                })
                .await,
            Err(crate::ports::harness::SessionConfigApplyError::unsupported())
        );

        // 3. 建立四类连接角色。
        let store = Arc::new(InMemoryControlStore::default());
        let trust = Arc::new(TrustGate::new(
            0xC1,
            super::owner(),
            Box::new(super::FixedJwsVerifier),
        ));
        let app = Arc::new(ControlPlaneApp::new(
            AppConfig::new("cp-c01-stubs"),
            Arc::clone(&trust),
            Arc::clone(&store) as Arc<dyn crate::ports::control_store::ControlStore>,
            Arc::new(StubRecovery(super::fresh_session())),
            Arc::new(StubSnapshotSink),
            Arc::new(DefaultStubHarnessPort),
        ));

        let owner_grant = trust
            .admit_local(
                &HelloFrame::current(ClientKind::LocalWorkbench),
                &LocalPeerEvidence::InProcessChannel,
            )
            .unwrap_or_else(|e| unreachable!("{e:?}"));
        let admin_grant = trust
            .admit_local(
                &HelloFrame::current(ClientKind::LocalAdminCli),
                &LocalPeerEvidence::OsPeerCredential(super::owner()),
            )
            .unwrap_or_else(|e| unreachable!("{e:?}"));
        let owner_admin_tok = owner_grant.admin_token().unwrap_or_else(|| unreachable!());
        trust
            .approve_pairing(
                owner_admin_tok,
                PairedDevice {
                    device_id: "dev-client".to_owned(),
                    kind: PairedDeviceKind::Client,
                    public_key: vec![1, 2, 3],
                },
            )
            .unwrap_or_else(|e| unreachable!("{e:?}"));
        trust
            .approve_pairing(
                owner_admin_tok,
                PairedDevice {
                    device_id: "dev-notifier".to_owned(),
                    kind: PairedDeviceKind::Notifier {
                        notifier_scope_id: 1,
                    },
                    public_key: vec![4, 5, 6],
                },
            )
            .unwrap_or_else(|e| unreachable!("{e:?}"));
        let remote_grant = trust
            .admit_remote(
                &HelloFrame::current(ClientKind::RemoteSessionClient),
                &super::assertion("dev-client", "valid-jws"),
            )
            .unwrap_or_else(|e| unreachable!("{e:?}"));
        let notifier_grant = trust
            .admit_remote(
                &HelloFrame::current(ClientKind::RemoteNotifierRelay),
                &super::assertion("dev-notifier", "valid-jws"),
            )
            .unwrap_or_else(|e| unreachable!("{e:?}"));

        // 4. session_rename（B-01 已实装）与 session_config_update（B-03 已实装）权限矩阵及缺失会话校验。
        let rename_cmd = CommandPayload::SessionRename(SessionRenameParams {
            session_id: "s-any".to_owned(),
            title: Some("新名称".to_owned()),
        });
        let cfg_upd_cmd = CommandPayload::SessionConfigUpdate(SessionConfigUpdateParams {
            session_id: "s-any".to_owned(),
            model: Some("gpt-5.4".to_owned()),
            permission_mode: Some("workspace-write".to_owned()),
            session_options: std::collections::BTreeMap::new(),
        });
        for (idx, cmd, expected_authorized_err) in [
            (0, rename_cmd, ContractErrorCategory::InvalidRequest),
            (1, cfg_upd_cmd, ContractErrorCategory::InvalidRequest),
        ] {
            for (tag, g) in [("adm", &admin_grant), ("not", &notifier_grant)] {
                assert!(matches!(
                    app.execute_idempotent_command(g, &format!("unauth-{tag}-{idx}"), cmd.clone())
                        .await,
                    CommandOutcome::Err {
                        category: ContractErrorCategory::Unauthorized,
                        ..
                    }
                ));
            }
            for (tag, g) in [("own", &owner_grant), ("rem", &remote_grant)] {
                assert!(matches!(
                    app.execute_idempotent_command(g, &format!("unsup-{tag}-{idx}"), cmd.clone())
                        .await,
                    CommandOutcome::Err {
                        category,
                        ..
                    } if category == expected_authorized_err
                ));
            }
        }

        // 5. harness_config_list 默认返回成功结果。
        let list_res = app
            .execute_idempotent_command(
                &admin_grant,
                "hcfg-list-defaults",
                CommandPayload::HarnessConfigList(auriga_protocol::EmptyCommandParams {}),
            )
            .await;
        assert!(
            matches!(
                list_res,
                CommandOutcome::Ok {
                    response: CommandResponse::HarnessConfigList(_)
                }
            ),
            "expected HarnessConfigList Ok, got {list_res:?}"
        );

        // 6. 对照：use_worktree: Some(false) 且无其余新能力参数时正常放行创建会话。
        let ok_create = app
            .execute_idempotent_command(
                &owner_grant,
                "create-wt-false",
                CommandPayload::SessionCreate(SessionCreateParams {
                    workspace_path: "D:/repo-c01".to_owned(),
                    harness_id: "codex".to_owned(),
                    title: None,
                    model: None,
                    permission_mode: None,
                    use_worktree: Some(false),
                    base_branch: None,
                    new_branch: None,
                    session_options: std::collections::BTreeMap::new(),
                }),
            )
            .await;
        let real_sid = match ok_create {
            CommandOutcome::Ok {
                response: CommandResponse::SessionCreate(created),
            } => created.session_id,
            other => panic!("expected SessionCreate Ok, got {other:?}"),
        };

        // 7. session_create 权限矩阵、空白/非法字符拦截及默认未声明能力窄端口兜底拒绝；fork/archive/delete_hard 未实现 Worktree 守卫。
        for (idx, bad_create) in [
            SessionCreateParams {
                workspace_path: "D:/repo-c01".to_owned(),
                harness_id: "codex".to_owned(),
                title: None,
                model: None,
                permission_mode: Some("workspace-write".to_owned()),
                use_worktree: None,
                base_branch: None,
                new_branch: None,
                session_options: std::collections::BTreeMap::new(),
            },
            SessionCreateParams {
                workspace_path: "D:/repo-c01".to_owned(),
                harness_id: "codex".to_owned(),
                title: None,
                model: None,
                permission_mode: None,
                use_worktree: Some(true),
                base_branch: Some("main".to_owned()),
                new_branch: Some("feat/wt".to_owned()),
                session_options: std::collections::BTreeMap::new(),
            },
        ]
        .into_iter()
        .enumerate()
        {
            for (tag, g) in [("adm", &admin_grant), ("not", &notifier_grant)] {
                assert!(matches!(
                    app.execute_idempotent_command(
                        g,
                        &format!("create-unauth-{tag}-{idx}"),
                        CommandPayload::SessionCreate(bad_create.clone()),
                    )
                    .await,
                    CommandOutcome::Err {
                        category: ContractErrorCategory::Unauthorized,
                        ..
                    }
                ));
            }
            assert!(matches!(
                app.execute_idempotent_command(
                    &owner_grant,
                    &format!("create-guard-{idx}"),
                    CommandPayload::SessionCreate(bad_create),
                )
                .await,
                CommandOutcome::Err {
                    category: ContractErrorCategory::CapabilityUnsupported,
                    ..
                }
            ));
        }
        assert!(matches!(
            app.execute_idempotent_command(
                &owner_grant,
                "create-blank-model",
                CommandPayload::SessionCreate(SessionCreateParams {
                    workspace_path: "D:/repo-c01".to_owned(),
                    harness_id: "codex".to_owned(),
                    title: None,
                    model: Some("   ".to_owned()),
                    permission_mode: None,
                    use_worktree: None,
                    base_branch: None,
                    new_branch: None,
                    session_options: std::collections::BTreeMap::new(),
                }),
            )
            .await,
            CommandOutcome::Err {
                category: ContractErrorCategory::InvalidRequest,
                ..
            }
        ));

        // 不存在 session_id 与存在 real_sid 下，fork/archive/delete_hard 的未实现 Worktree 参数均前置拒收。
        for sid in [real_sid.as_str(), "missing-session-id"] {
            assert!(matches!(
                app.execute_idempotent_command(
                    &owner_grant,
                    &format!("fork-guard-{sid}"),
                    CommandPayload::SessionFork(SessionForkParams {
                        session_id: sid.to_owned(),
                        use_worktree: Some(true),
                        base_branch: None,
                        new_branch: None,
                    }),
                )
                .await,
                CommandOutcome::Err {
                    category: ContractErrorCategory::CapabilityUnsupported,
                    ..
                }
            ));
            assert!(matches!(
                app.execute_idempotent_command(
                    &owner_grant,
                    &format!("arch-guard-{sid}"),
                    CommandPayload::SessionArchive(SessionArchiveParams {
                        session_id: sid.to_owned(),
                        archived: true,
                        cleanup_worktree: true,
                    }),
                )
                .await,
                CommandOutcome::Err {
                    category: ContractErrorCategory::CapabilityUnsupported,
                    ..
                }
            ));
            assert!(matches!(
                app.execute_idempotent_command(
                    &owner_grant,
                    &format!("del-guard-{sid}"),
                    CommandPayload::SessionDeleteHard(SessionDeleteHardParams {
                        session_id: sid.to_owned(),
                        cleanup_worktree: true,
                    }),
                )
                .await,
                CommandOutcome::Err {
                    category: ContractErrorCategory::CapabilityUnsupported,
                    ..
                }
            ));
        }

        // 删除守卫未残留，cleanup_worktree: false 时仍可正常硬删除 real_sid。
        let ok_del = app
            .execute_idempotent_command(
                &owner_grant,
                "del-ok-after-guard",
                CommandPayload::SessionDeleteHard(SessionDeleteHardParams {
                    session_id: real_sid,
                    cleanup_worktree: false,
                }),
            )
            .await;
        assert!(matches!(ok_del, CommandOutcome::Ok { .. }));

        // 8. pairing_request_decide 的 granted_role 入口前置失败关闭与非法参数校验（含不存在 request_id 与 approve: false）。
        for (idx, approve) in [true, false].into_iter().enumerate() {
            assert!(matches!(
                app.execute_idempotent_command(
                    &owner_grant,
                    &format!("pair-unknown-{idx}"),
                    CommandPayload::PairingRequestDecide(PairingRequestDecideParams {
                        request_id: "nonexistent_preq".to_owned(),
                        approve,
                        granted_role: Some(RemotePeerRole::Unknown),
                    }),
                )
                .await,
                CommandOutcome::Err {
                    category: ContractErrorCategory::InvalidRequest,
                    ..
                }
            ));
            for (rtag, role) in [
                ("cli", RemotePeerRole::Client),
                ("not", RemotePeerRole::Notifier),
            ] {
                assert!(matches!(
                    app.execute_idempotent_command(
                        &owner_grant,
                        &format!("pair-role-{rtag}-{idx}"),
                        CommandPayload::PairingRequestDecide(PairingRequestDecideParams {
                            request_id: "nonexistent_preq".to_owned(),
                            approve,
                            granted_role: Some(role),
                        }),
                    )
                    .await,
                    CommandOutcome::Err {
                        category: ContractErrorCategory::InvalidRequest,
                        ..
                    }
                ));
            }
        }

        app.shutdown_sessions().await;
    }

    #[tokio::test]
    #[allow(clippy::too_many_lines)]
    async fn prot_034_035_c02_control_plane_stubs_durability_and_auth() {
        use auriga_protocol::{
            ElicitationDecisionInput, ElicitationQuestionAnswerWire, ElicitationRespondParams,
            WorkspaceFilesListParams, WorkspaceReadFileParams,
        };

        let cmd_elicit = CommandPayload::ElicitationRespond(ElicitationRespondParams {
            session_id: "sess-c02".to_owned(),
            elicitation_id: "el-1".to_owned(),
            decision: ElicitationDecisionInput::Submit {
                answers: vec![ElicitationQuestionAnswerWire {
                    question_id: "q-1".to_owned(),
                    selected_option_ids: vec!["opt-1".to_owned()],
                }],
                custom_note: Some("补充说明".to_owned()),
            },
        });
        let cmd_files = CommandPayload::WorkspaceFilesList(WorkspaceFilesListParams {
            session_id: "sess-c02".to_owned(),
            changed_only: true,
            path_prefix: Some("crates/".to_owned()),
        });
        let cmd_read = CommandPayload::WorkspaceReadFile(WorkspaceReadFileParams {
            session_id: "sess-c02".to_owned(),
            path: "crates/contract/src/lib.rs".to_owned(),
            include_base: true,
        });
        assert_eq!(
            command_durability(&cmd_elicit),
            CommandDurability::Persistent
        );
        assert_eq!(command_durability(&cmd_files), CommandDurability::Ephemeral);
        assert_eq!(command_durability(&cmd_read), CommandDurability::Ephemeral);

        let store = Arc::new(InMemoryControlStore::default());
        {
            use crate::ports::control_store::ControlStore;
            store
                .register_workspace(crate::ports::control_store::WorkspaceRecord {
                    workspace_id: "ws-c02".to_owned(),
                    canonical_path: "/tmp/ws-c02".to_owned(),
                    display_name: "ws-c02".to_owned(),
                    created_at_ms: 1_700_000_000_000,
                })
                .unwrap_or_else(|e| unreachable!("{e:?}"));
            store
                .create_session(crate::ports::control_store::SessionRecord {
                    session_id: "sess-c02".to_owned(),
                    workspace_id: "ws-c02".to_owned(),
                    harness_id: "codex".to_owned(),
                    native_session_id: None,
                    title: None,
                    archived: false,
                    git_branch: None,
                    is_worktree: false,
                    worktree_path: None,
                    worktree_cleaned: false,
                    created_at_ms: 1_700_000_000_000,
                    updated_at_ms: 1_700_000_000_000,
                })
                .unwrap_or_else(|e| unreachable!("{e:?}"));
        }
        let trust = Arc::new(TrustGate::new(
            0xC2,
            super::owner(),
            Box::new(super::FixedJwsVerifier),
        ));
        let app = Arc::new(ControlPlaneApp::new(
            AppConfig::new("cp-c02-stubs"),
            Arc::clone(&trust),
            Arc::clone(&store) as Arc<dyn crate::ports::control_store::ControlStore>,
            Arc::new(StubRecovery(super::fresh_session())),
            Arc::new(StubSnapshotSink),
            Arc::new(DefaultStubHarnessPort),
        ));

        let owner_grant = trust
            .admit_local(
                &HelloFrame::current(ClientKind::LocalWorkbench),
                &LocalPeerEvidence::InProcessChannel,
            )
            .unwrap_or_else(|e| unreachable!("{e:?}"));
        let admin_grant = trust
            .admit_local(
                &HelloFrame::current(ClientKind::LocalAdminCli),
                &LocalPeerEvidence::OsPeerCredential(super::owner()),
            )
            .unwrap_or_else(|e| unreachable!("{e:?}"));
        let owner_admin_tok = owner_grant.admin_token().unwrap_or_else(|| unreachable!());
        trust
            .approve_pairing(
                owner_admin_tok,
                PairedDevice {
                    device_id: "dev-client-c02".to_owned(),
                    kind: PairedDeviceKind::Client,
                    public_key: vec![1, 2, 3],
                },
            )
            .unwrap_or_else(|e| unreachable!("{e:?}"));
        trust
            .approve_pairing(
                owner_admin_tok,
                PairedDevice {
                    device_id: "dev-notifier-c02".to_owned(),
                    kind: PairedDeviceKind::Notifier {
                        notifier_scope_id: 2,
                    },
                    public_key: vec![4, 5, 6],
                },
            )
            .unwrap_or_else(|e| unreachable!("{e:?}"));
        let remote_client_grant = trust
            .admit_remote(
                &HelloFrame::current(ClientKind::RemoteSessionClient),
                &super::assertion("dev-client-c02", "valid-jws"),
            )
            .unwrap_or_else(|e| unreachable!("{e:?}"));
        let remote_notifier_grant = trust
            .admit_remote(
                &HelloFrame::current(ClientKind::RemoteNotifierRelay),
                &super::assertion("dev-notifier-c02", "valid-jws"),
            )
            .unwrap_or_else(|e| unreachable!("{e:?}"));

        for (tag, grant) in [
            ("owner", &owner_grant),
            ("remote-client", &remote_client_grant),
        ] {
            let elicit_outcome = app
                .execute_idempotent_command(grant, &format!("req-{tag}-elicit"), cmd_elicit.clone())
                .await;
            assert!(
                matches!(
                    elicit_outcome,
                    CommandOutcome::Err {
                        category: ContractErrorCategory::InvalidRequest,
                        ..
                    }
                ),
                "{tag} 对无待决提问调用 elicit 必须返回 InvalidRequest，实际：{elicit_outcome:?}"
            );
            for (name, cmd) in [("files", cmd_files.clone()), ("read", cmd_read.clone())] {
                let outcome = app
                    .execute_idempotent_command(grant, &format!("req-{tag}-{name}"), cmd)
                    .await;
                assert!(
                    matches!(
                        outcome,
                        CommandOutcome::Err {
                            category: ContractErrorCategory::CapabilityUnsupported,
                            ..
                        }
                    ),
                    "{tag} 调用 {name} 占位必须返回 CapabilityUnsupported，实际：{outcome:?}"
                );
            }
        }

        for (tag, grant) in [
            ("admin", &admin_grant),
            ("remote-notifier", &remote_notifier_grant),
        ] {
            for (name, cmd) in [
                ("elicit", cmd_elicit.clone()),
                ("files", cmd_files.clone()),
                ("read", cmd_read.clone()),
            ] {
                let outcome = app
                    .execute_idempotent_command(grant, &format!("req-{tag}-{name}"), cmd)
                    .await;
                assert!(
                    matches!(
                        outcome,
                        CommandOutcome::Err {
                            category: ContractErrorCategory::Unauthorized,
                            ..
                        }
                    ),
                    "{tag} 调用 {name} 必须返回 Unauthorized，实际：{outcome:?}"
                );
            }
        }

        for (name, cmd) in [("files", cmd_files.clone()), ("read", cmd_read.clone())] {
            let missing_cmd = match cmd {
                CommandPayload::WorkspaceFilesList(mut p) => {
                    p.session_id = "sess-missing-c02".to_owned();
                    CommandPayload::WorkspaceFilesList(p)
                }
                CommandPayload::WorkspaceReadFile(mut p) => {
                    p.session_id = "sess-missing-c02".to_owned();
                    CommandPayload::WorkspaceReadFile(p)
                }
                other => other,
            };
            let outcome = app
                .execute_idempotent_command(
                    &owner_grant,
                    &format!("req-missing-{name}"),
                    missing_cmd,
                )
                .await;
            assert!(
                matches!(
                    outcome,
                    CommandOutcome::Err {
                        category: ContractErrorCategory::InvalidRequest,
                        ..
                    }
                ),
                "不存在会话调用 {name} 必须返回 InvalidRequest，实际：{outcome:?}"
            );
        }

        app.shutdown_sessions().await;
    }
}

mod b01_session_rename_tests {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};

    use auriga_protocol::{
        ClientKind, CommandOutcome, CommandPayload, CommandResponse, ContractErrorCategory,
        DeltaMergeMode, HarnessCapabilities, HarnessRuntimeConfigItem, HelloFrame,
        SessionArchiveParams, SessionCreateParams, SessionRenameParams, TimelineDelta,
        TimelineEventStamp,
    };

    use crate::app::{AppConfig, ControlPlaneApp};
    use crate::domain::ops::{
        CommandDurability, MAX_SESSION_TITLE_BYTES, MAX_SESSION_TITLE_CHARS, command_durability,
        normalize_session_title,
    };
    use crate::domain::trust::{LocalPeerEvidence, PairedDevice, PairedDeviceKind, TrustGate};
    use crate::ports::control_store::{ControlStore, InMemoryControlStore};
    use crate::ports::harness::{BoxFuture, HarnessLaunchSpec, HarnessPort, OpenedHarnessSession};
    use crate::ports::snapshot::{
        SnapshotRecoverySource, SnapshotRecoveryState, SnapshotWriteSink,
    };

    struct CountingZeroProcessHarnessPort {
        start_calls: Arc<AtomicUsize>,
        resume_calls: Arc<AtomicUsize>,
    }

    impl HarnessPort for CountingZeroProcessHarnessPort {
        fn start_session(
            &self,
            _spec: HarnessLaunchSpec,
        ) -> BoxFuture<'_, Result<OpenedHarnessSession, ContractErrorCategory>> {
            self.start_calls.fetch_add(1, Ordering::SeqCst);
            Box::pin(async { Err(ContractErrorCategory::CapabilityUnsupported) })
        }

        fn resume_session(
            &self,
            _spec: HarnessLaunchSpec,
            _native_session_id: String,
        ) -> BoxFuture<'_, Result<OpenedHarnessSession, ContractErrorCategory>> {
            self.resume_calls.fetch_add(1, Ordering::SeqCst);
            Box::pin(async { Err(ContractErrorCategory::CapabilityUnsupported) })
        }

        fn capabilities(&self, harness_id: &str) -> BoxFuture<'_, HarnessCapabilities> {
            let is_codex = harness_id == "codex";
            Box::pin(async move {
                HarnessCapabilities {
                    supports_fork: is_codex,
                    ..HarnessCapabilities::default()
                }
            })
        }

        fn list_harness_configs(
            &self,
        ) -> BoxFuture<'_, Result<Vec<HarnessRuntimeConfigItem>, ContractErrorCategory>> {
            Box::pin(async { Ok(Vec::new()) })
        }
    }

    struct StubRecovery(SnapshotRecoveryState);

    impl SnapshotRecoverySource for StubRecovery {
        fn recovery_state(&self, _root_session_id: &str) -> SnapshotRecoveryState {
            self.0
        }
    }

    struct StubSnapshotSink;

    impl SnapshotWriteSink for StubSnapshotSink {
        fn mark_session_active(&self, _root_session_id: &str) {}

        fn append_delta(
            &self,
            _root_session_id: &str,
            _stamp: TimelineEventStamp,
            _merge_mode: DeltaMergeMode,
            _delta: TimelineDelta,
        ) {
        }

        fn flush_session_clean(&self, _root_session_id: &str) {}
    }

    #[test]
    fn sess_025_normalize_session_title_boundaries() {
        assert_eq!(MAX_SESSION_TITLE_CHARS, 200);
        assert_eq!(MAX_SESSION_TITLE_BYTES, 1024);

        // 1. None / 空串 / 纯空白（含制表符与全角空白）归一化为 None。
        assert_eq!(normalize_session_title(None), Ok(None));
        assert_eq!(normalize_session_title(Some(String::new())), Ok(None));
        assert_eq!(
            normalize_session_title(Some("  \t\u{3000} ".to_owned())),
            Ok(None)
        );

        // 2. 合法标题裁剪首尾空白并保留内部空白与多字节字符。
        assert_eq!(
            normalize_session_title(Some("  \u{3000}中文标题 Alpha \t ".to_owned())),
            Ok(Some("中文标题 Alpha".to_owned()))
        );

        // 3. 恰好 200 个 4 字节 UTF-8 字符（800 字节 <= 1024）成功。
        let exactly_200_mb = "🚀".repeat(MAX_SESSION_TITLE_CHARS);
        assert_eq!(exactly_200_mb.chars().count(), 200);
        assert_eq!(exactly_200_mb.len(), 800);
        assert_eq!(
            normalize_session_title(Some(format!("  {exactly_200_mb}  "))),
            Ok(Some(exactly_200_mb))
        );

        // 4. 201 个多字节字符（804 字节）被字符数上限拒收。
        let over_200_mb = "🚀".repeat(MAX_SESSION_TITLE_CHARS + 1);
        assert_eq!(
            normalize_session_title(Some(over_200_mb)),
            Err(ContractErrorCategory::InvalidRequest)
        );

        // 5. 超出 1024 UTF-8 字节的超大负载被快速拦截拒收。
        let over_1024_bytes = "a".repeat(MAX_SESSION_TITLE_BYTES + 1);
        assert_eq!(
            normalize_session_title(Some(over_1024_bytes)),
            Err(ContractErrorCategory::InvalidRequest)
        );

        // 6. 控制字符（\n / \r / \0 / \x1b）拒收。
        for bad in ["line1\nline2", "ret\rchar", "nul\0byte", "esc\x1b[31m"] {
            assert_eq!(
                normalize_session_title(Some(bad.to_owned())),
                Err(ContractErrorCategory::InvalidRequest)
            );
        }
    }

    #[tokio::test]
    #[allow(clippy::too_many_lines)]
    async fn sess_025_session_rename_auth_guards_redaction_and_zero_process() {
        let store = Arc::new(InMemoryControlStore::default());
        let trust = Arc::new(TrustGate::new(
            0xB1,
            super::owner(),
            Box::new(super::FixedJwsVerifier),
        ));
        let start_calls = Arc::new(AtomicUsize::new(0));
        let resume_calls = Arc::new(AtomicUsize::new(0));
        let harness_port = Arc::new(CountingZeroProcessHarnessPort {
            start_calls: Arc::clone(&start_calls),
            resume_calls: Arc::clone(&resume_calls),
        });
        let app = Arc::new(ControlPlaneApp::new(
            AppConfig::new("cp-b01-sess025"),
            Arc::clone(&trust),
            Arc::clone(&store) as Arc<dyn ControlStore>,
            Arc::new(StubRecovery(super::fresh_session())),
            Arc::new(StubSnapshotSink),
            harness_port,
        ));

        let owner_grant = trust
            .admit_local(
                &HelloFrame::current(ClientKind::LocalWorkbench),
                &LocalPeerEvidence::InProcessChannel,
            )
            .unwrap_or_else(|e| unreachable!("{e:?}"));
        let admin_grant = trust
            .admit_local(
                &HelloFrame::current(ClientKind::LocalAdminCli),
                &LocalPeerEvidence::OsPeerCredential(super::owner()),
            )
            .unwrap_or_else(|e| unreachable!("{e:?}"));
        let owner_admin_tok = owner_grant.admin_token().unwrap_or_else(|| unreachable!());
        trust
            .approve_pairing(
                owner_admin_tok,
                PairedDevice {
                    device_id: "dev-b01-client".to_owned(),
                    kind: PairedDeviceKind::Client,
                    public_key: vec![1, 2, 3],
                },
            )
            .unwrap_or_else(|e| unreachable!("{e:?}"));
        trust
            .approve_pairing(
                owner_admin_tok,
                PairedDevice {
                    device_id: "dev-b01-notifier".to_owned(),
                    kind: PairedDeviceKind::Notifier {
                        notifier_scope_id: 1,
                    },
                    public_key: vec![4, 5, 6],
                },
            )
            .unwrap_or_else(|e| unreachable!("{e:?}"));
        let remote_grant = trust
            .admit_remote(
                &HelloFrame::current(ClientKind::RemoteSessionClient),
                &super::assertion("dev-b01-client", "valid-jws"),
            )
            .unwrap_or_else(|e| unreachable!("{e:?}"));
        let notifier_grant = trust
            .admit_remote(
                &HelloFrame::current(ClientKind::RemoteNotifierRelay),
                &super::assertion("dev-b01-notifier", "valid-jws"),
            )
            .unwrap_or_else(|e| unreachable!("{e:?}"));

        // 创建活跃会话与冷会话（卸载释放内存 Actor）。
        let hot_sid = match app
            .execute_idempotent_command(
                &owner_grant,
                "b01-create-hot",
                CommandPayload::SessionCreate(SessionCreateParams {
                    workspace_path: "D:/ws/b01-hot".to_owned(),
                    harness_id: "codex".to_owned(),
                    title: Some("初始热标题".to_owned()),
                    model: None,
                    permission_mode: None,
                    use_worktree: None,
                    base_branch: None,
                    new_branch: None,
                    session_options: std::collections::BTreeMap::new(),
                }),
            )
            .await
        {
            CommandOutcome::Ok {
                response: CommandResponse::SessionCreate(created),
            } => created.session_id,
            other => panic!("expected hot create Ok, got {other:?}"),
        };

        let cold_sid = match app
            .execute_idempotent_command(
                &owner_grant,
                "b01-create-cold",
                CommandPayload::SessionCreate(SessionCreateParams {
                    workspace_path: "D:/ws/b01-cold".to_owned(),
                    harness_id: "pi".to_owned(),
                    title: Some("初始冷标题".to_owned()),
                    model: None,
                    permission_mode: None,
                    use_worktree: None,
                    base_branch: None,
                    new_branch: None,
                    session_options: std::collections::BTreeMap::new(),
                }),
            )
            .await
        {
            CommandOutcome::Ok {
                response: CommandResponse::SessionCreate(created),
            } => created.session_id,
            other => panic!("expected cold create Ok, got {other:?}"),
        };
        app.unload_session(&cold_sid).await;

        assert_eq!(
            command_durability(&CommandPayload::SessionRename(SessionRenameParams {
                session_id: hot_sid.clone(),
                title: Some("持久".to_owned()),
            })),
            CommandDurability::Persistent
        );

        // 1. LocalOwner 成功重命名热会话（带首尾空白多字节标题）。
        let sentinel_title = "  中文标题_SENTINEL_B01 \t ";
        let rename_params = SessionRenameParams {
            session_id: hot_sid.clone(),
            title: Some(sentinel_title.to_owned()),
        };
        assert!(!format!("{rename_params:?}").contains("中文标题_SENTINEL_B01"));
        match app
            .execute_idempotent_command(
                &owner_grant,
                "b01-rename-hot-1",
                CommandPayload::SessionRename(rename_params),
            )
            .await
        {
            CommandOutcome::Ok {
                response: CommandResponse::SessionRename(summary),
            } => {
                let summary = app
                    .session_list(
                        owner_grant.read_token().unwrap(),
                        auriga_protocol::SessionListParams {
                            include_archived: true,
                        },
                    )
                    .await
                    .unwrap()
                    .sessions
                    .into_iter()
                    .find(|row| row.session_id == summary.session_id)
                    .unwrap();
                assert_eq!(summary.session_id, hot_sid);
                assert_eq!(summary.title.as_deref(), Some("中文标题_SENTINEL_B01"));
                assert!(summary.capabilities.supports_fork);
                assert!(!summary.archived);
                let dbg = format!("{summary:?}");
                assert!(!dbg.contains("中文标题_SENTINEL_B01"));
                assert!(!dbg.contains("b01-hot"));
            }
            other => panic!("expected rename hot Ok, got {other:?}"),
        }

        // 2. RemoteClient 成功将冷态会话重命名为合法多字节边界，再用纯空白与 None 清空恢复默认。
        let boundary_200 = "界".repeat(MAX_SESSION_TITLE_CHARS);
        match app
            .execute_idempotent_command(
                &remote_grant,
                "b01-rename-cold-200",
                CommandPayload::SessionRename(SessionRenameParams {
                    session_id: cold_sid.clone(),
                    title: Some(boundary_200.clone()),
                }),
            )
            .await
        {
            CommandOutcome::Ok {
                response: CommandResponse::SessionRename(summary),
            } => {
                let summary = app
                    .session_list(
                        owner_grant.read_token().unwrap(),
                        auriga_protocol::SessionListParams {
                            include_archived: true,
                        },
                    )
                    .await
                    .unwrap()
                    .sessions
                    .into_iter()
                    .find(|row| row.session_id == summary.session_id)
                    .unwrap();
                assert_eq!(summary.title.as_deref(), Some(boundary_200.as_str()));
                assert!(!summary.is_running);
            }
            other => panic!("expected rename cold 200 Ok, got {other:?}"),
        }
        match app
            .execute_idempotent_command(
                &remote_grant,
                "b01-rename-cold-blank",
                CommandPayload::SessionRename(SessionRenameParams {
                    session_id: cold_sid.clone(),
                    title: Some("  \t\u{3000} ".to_owned()),
                }),
            )
            .await
        {
            CommandOutcome::Ok {
                response: CommandResponse::SessionRename(summary),
            } => {
                let summary = app
                    .session_list(
                        owner_grant.read_token().unwrap(),
                        auriga_protocol::SessionListParams {
                            include_archived: true,
                        },
                    )
                    .await
                    .unwrap()
                    .sessions
                    .into_iter()
                    .find(|row| row.session_id == summary.session_id)
                    .unwrap();
                assert_eq!(summary.title, None);
            }
            other => panic!("expected blank reset Ok, got {other:?}"),
        }
        match app
            .execute_idempotent_command(
                &owner_grant,
                "b01-rename-hot-null",
                CommandPayload::SessionRename(SessionRenameParams {
                    session_id: hot_sid.clone(),
                    title: None,
                }),
            )
            .await
        {
            CommandOutcome::Ok {
                response: CommandResponse::SessionRename(summary),
            } => {
                let summary = app
                    .session_list(
                        owner_grant.read_token().unwrap(),
                        auriga_protocol::SessionListParams {
                            include_archived: true,
                        },
                    )
                    .await
                    .unwrap()
                    .sessions
                    .into_iter()
                    .find(|row| row.session_id == summary.session_id)
                    .unwrap();
                assert_eq!(summary.title, None);
            }
            other => panic!("expected null reset Ok, got {other:?}"),
        }

        // 3. 越权端（LocalAdmin / RemoteNotifier）拦截且原标题不改。
        match app
            .execute_idempotent_command(
                &owner_grant,
                "b01-rename-hot-restore",
                CommandPayload::SessionRename(SessionRenameParams {
                    session_id: hot_sid.clone(),
                    title: Some("稳定标题".to_owned()),
                }),
            )
            .await
        {
            CommandOutcome::Ok { .. } => {}
            other @ CommandOutcome::Err { .. } => {
                panic!("expected restore title Ok, got {other:?}")
            }
        }
        for (tag, g) in [("adm", &admin_grant), ("not", &notifier_grant)] {
            let outcome = app
                .execute_idempotent_command(
                    g,
                    &format!("b01-unauth-{tag}"),
                    CommandPayload::SessionRename(SessionRenameParams {
                        session_id: hot_sid.clone(),
                        title: Some("越权改名_SECRET".to_owned()),
                    }),
                )
                .await;
            assert!(matches!(
                outcome,
                CommandOutcome::Err {
                    category: ContractErrorCategory::Unauthorized,
                    ..
                }
            ));
        }

        // 4. 非法输入（空白 session_id、不存在 session_id、控制字符、>200 字符、>1024 字节）拒绝且不泄露标题原文。
        let bad_cases = vec![
            ("blank-sid", "   ".to_owned(), Some("Valid".to_owned())),
            (
                "missing-sid",
                "sess-does-not-exist".to_owned(),
                Some("Valid".to_owned()),
            ),
            (
                "ctrl-newline",
                hot_sid.clone(),
                Some("秘文标题_LEAK_GUARD\nnext".to_owned()),
            ),
            (
                "ctrl-esc",
                hot_sid.clone(),
                Some("秘文标题_LEAK_GUARD\x1b[31m".to_owned()),
            ),
            (
                "over-200-chars",
                hot_sid.clone(),
                Some(format!(
                    "秘文标题_LEAK_GUARD_{}",
                    "字".repeat(MAX_SESSION_TITLE_CHARS)
                )),
            ),
            (
                "over-1024-bytes",
                hot_sid.clone(),
                Some(format!(
                    "秘文标题_LEAK_GUARD_{}",
                    "x".repeat(MAX_SESSION_TITLE_BYTES + 32)
                )),
            ),
        ];
        for (tag, sid, title) in bad_cases {
            let outcome = app
                .execute_idempotent_command(
                    &owner_grant,
                    &format!("b01-bad-{tag}"),
                    CommandPayload::SessionRename(SessionRenameParams {
                        session_id: sid,
                        title,
                    }),
                )
                .await;
            match outcome {
                CommandOutcome::Err { category, message } => {
                    assert_eq!(
                        category,
                        ContractErrorCategory::InvalidRequest,
                        "case {tag}"
                    );
                    assert!(
                        !message.contains("LEAK_GUARD"),
                        "错误消息不能包含标题原文: {message}"
                    );
                }
                other @ CommandOutcome::Ok { .. } => {
                    panic!("case {tag} expected InvalidRequest, got {other:?}")
                }
            }
        }
        assert_eq!(
            store
                .get_session(&hot_sid)
                .unwrap_or_else(|e| unreachable!("{e:?}"))
                .and_then(|s| s.title),
            Some("稳定标题".to_owned())
        );

        // 5. 并发硬删除守卫中拦截 session_rename。
        {
            let _deleting_guard = app
                .begin_deleting_session_for_test(&hot_sid)
                .unwrap_or_else(|e| unreachable!("{e:?}"));
            let outcome = app
                .execute_idempotent_command(
                    &owner_grant,
                    "b01-rename-while-deleting",
                    CommandPayload::SessionRename(SessionRenameParams {
                        session_id: hot_sid.clone(),
                        title: Some("删除窗口标题".to_owned()),
                    }),
                )
                .await;
            assert!(matches!(
                outcome,
                CommandOutcome::Err {
                    category: ContractErrorCategory::InvalidRequest,
                    ..
                }
            ));
        }

        // 6. 已归档会话允许重命名并保持 archived: true。
        assert!(matches!(
            app.execute_idempotent_command(
                &owner_grant,
                "b01-archive-cold",
                CommandPayload::SessionArchive(SessionArchiveParams {
                    session_id: cold_sid.clone(),
                    archived: true,
                    cleanup_worktree: false,
                }),
            )
            .await,
            CommandOutcome::Ok { .. }
        ));
        match app
            .execute_idempotent_command(
                &owner_grant,
                "b01-rename-archived",
                CommandPayload::SessionRename(SessionRenameParams {
                    session_id: cold_sid.clone(),
                    title: Some("已归档新名".to_owned()),
                }),
            )
            .await
        {
            CommandOutcome::Ok {
                response: CommandResponse::SessionRename(summary),
            } => {
                let summary = app
                    .session_list(
                        owner_grant.read_token().unwrap(),
                        auriga_protocol::SessionListParams {
                            include_archived: true,
                        },
                    )
                    .await
                    .unwrap()
                    .sessions
                    .into_iter()
                    .find(|row| row.session_id == summary.session_id)
                    .unwrap();
                assert!(summary.archived);
                assert_eq!(summary.title.as_deref(), Some("已归档新名"));
            }
            other => panic!("expected archived rename Ok, got {other:?}"),
        }

        // 7. 全程零 Harness 进程拉起。
        assert_eq!(start_calls.load(Ordering::SeqCst), 0);
        assert_eq!(resume_calls.load(Ordering::SeqCst), 0);

        app.shutdown_sessions().await;
    }

    #[tokio::test]
    #[allow(clippy::too_many_lines)]
    async fn acp_042_session_actor_plan_checklist_sequencing_and_subagent_isolation() {
        use crate::domain::session_hub::{SessionHub, SessionResourcePolicy, SessionStreamEvent};
        use crate::ports::harness::{
            HarnessLaunchSpec, HarnessPort, HarnessSessionHandle, HarnessStreamEvent,
            OpenedHarnessSession,
        };
        use auriga_protocol::{
            DeltaMergeMode, PlanChecklistItem, PlanChecklistItemStatus, PlanChecklistPayload,
            SubagentStatus, TimelineItemKind,
        };
        use std::sync::atomic::{AtomicUsize, Ordering};
        use std::time::Duration;
        use tokio::sync::{Mutex as TokioMutex, mpsc};

        struct PlanScriptHandle {
            tx: Arc<TokioMutex<Option<mpsc::Sender<HarnessStreamEvent>>>>,
            prompt_count: Arc<AtomicUsize>,
        }

        impl HarnessSessionHandle for PlanScriptHandle {
            fn prompt(
                &self,
                _text: &str,
                _attachment_blob_ids: &[String],
            ) -> crate::ports::harness::BoxFuture<'_, Result<(), ContractErrorCategory>>
            {
                let turn = self.prompt_count.fetch_add(1, Ordering::SeqCst) + 1;
                let tx_slot = Arc::clone(&self.tx);
                Box::pin(async move {
                    let tx = tx_slot.lock().await.clone();
                    if let Some(tx) = tx {
                        tokio::spawn(async move {
                            if turn == 1 {
                                let _ = tx
                                    .send(HarnessStreamEvent::PlanChecklist {
                                        subagent_session_id: None,
                                        payload: PlanChecklistPayload {
                                            title: Some("R1".to_owned()),
                                            items: vec![PlanChecklistItem {
                                                id: "step-1".to_owned(),
                                                text: "任务A".to_owned(),
                                                status: PlanChecklistItemStatus::InProgress,
                                            }],
                                        },
                                    })
                                    .await;
                                let _ = tx
                                    .send(HarnessStreamEvent::PlanChecklist {
                                        subagent_session_id: None,
                                        payload: PlanChecklistPayload {
                                            title: Some("R1".to_owned()),
                                            items: vec![PlanChecklistItem {
                                                id: "step-1".to_owned(),
                                                text: "任务A".to_owned(),
                                                status: PlanChecklistItemStatus::Completed,
                                            }],
                                        },
                                    })
                                    .await;
                                // 全完成后回退新增未完成项，is_complete 必须翻回 false
                                let _ = tx
                                    .send(HarnessStreamEvent::PlanChecklist {
                                        subagent_session_id: None,
                                        payload: PlanChecklistPayload {
                                            title: Some("R1".to_owned()),
                                            items: vec![
                                                PlanChecklistItem {
                                                    id: "step-1".to_owned(),
                                                    text: "任务A".to_owned(),
                                                    status: PlanChecklistItemStatus::Completed,
                                                },
                                                PlanChecklistItem {
                                                    id: "step-2".to_owned(),
                                                    text: "任务B".to_owned(),
                                                    status: PlanChecklistItemStatus::Pending,
                                                },
                                            ],
                                        },
                                    })
                                    .await;
                                // 子会话委派与子会话独立 PlanChecklist
                                let _ = tx
                                    .send(HarnessStreamEvent::SubagentDelegated {
                                        delegation_id: "del-plan-1".to_owned(),
                                        subagent_session_id: "sub-plan-1".to_owned(),
                                        parent_session_id: "nat-plan".to_owned(),
                                        parent_tool_call_id: None,
                                        title: "子任务".to_owned(),
                                        status: SubagentStatus::Running,
                                    })
                                    .await;
                                let _ = tx
                                    .send(HarnessStreamEvent::PlanChecklist {
                                        subagent_session_id: Some("sub-plan-1".to_owned()),
                                        payload: PlanChecklistPayload {
                                            title: Some("子计划".to_owned()),
                                            items: vec![PlanChecklistItem {
                                                id: "step-1".to_owned(),
                                                text: "子步骤".to_owned(),
                                                status: PlanChecklistItemStatus::Completed,
                                            }],
                                        },
                                    })
                                    .await;
                            } else {
                                let _ = tx
                                    .send(HarnessStreamEvent::PlanChecklist {
                                        subagent_session_id: None,
                                        payload: PlanChecklistPayload {
                                            title: Some("R2".to_owned()),
                                            items: vec![PlanChecklistItem {
                                                id: "step-1".to_owned(),
                                                text: "二轮步骤".to_owned(),
                                                status: PlanChecklistItemStatus::Completed,
                                            }],
                                        },
                                    })
                                    .await;
                            }
                            let _ = tx
                                .send(HarnessStreamEvent::TurnFinished {
                                    stop_reason: "end_turn".to_owned(),
                                })
                                .await;
                        });
                    }
                    Ok(())
                })
            }

            fn cancel(
                &self,
            ) -> crate::ports::harness::BoxFuture<'_, Result<(), ContractErrorCategory>>
            {
                Box::pin(async { Ok(()) })
            }

            fn shutdown(
                &self,
            ) -> crate::ports::harness::BoxFuture<'_, Result<(), ContractErrorCategory>>
            {
                Box::pin(async { Ok(()) })
            }
        }

        struct PlanPort;
        impl HarnessPort for PlanPort {
            fn start_session(
                &self,
                _spec: HarnessLaunchSpec,
            ) -> crate::ports::harness::BoxFuture<
                '_,
                Result<OpenedHarnessSession, ContractErrorCategory>,
            > {
                Box::pin(async move {
                    let (tx, rx) = mpsc::channel(32);
                    let handle = Arc::new(PlanScriptHandle {
                        tx: Arc::new(TokioMutex::new(Some(tx))),
                        prompt_count: Arc::new(AtomicUsize::new(0)),
                    });
                    Ok(OpenedHarnessSession {
                        native_session_id: Some("nat-plan".to_owned()),
                        handle,
                        events: rx,
                        session_capabilities: None,
                        initial_model: None,
                        initial_permission_mode: None,
                        initial_session_options: std::collections::BTreeMap::new(),
                    })
                })
            }
            fn resume_session(
                &self,
                spec: HarnessLaunchSpec,
                _native_session_id: String,
            ) -> crate::ports::harness::BoxFuture<
                '_,
                Result<OpenedHarnessSession, ContractErrorCategory>,
            > {
                self.start_session(spec)
            }
        }

        let hub = Arc::new(SessionHub::new(
            0xB050,
            SessionResourcePolicy::standard(),
            64,
            Arc::new(InMemoryControlStore::default()),
            Arc::new(StubRecovery(super::fresh_session())),
            Arc::new(StubSnapshotSink),
            Arc::new(PlanPort),
        ));
        let ws = env!("CARGO_MANIFEST_DIR").to_owned();
        let created = hub
            .create_session(ws, "codex".to_owned(), Some("plan-seq".to_owned()))
            .await
            .unwrap_or_else(|e| panic!("{e:?}"));
        let mut sub = hub
            .subscribe_session(&created.session_id, None)
            .await
            .unwrap_or_else(|e| panic!("{e:?}"));

        // 第一回合
        hub.prompt_session(
            &created.session_id,
            "turn 1".to_owned(),
            Vec::new(),
            "owner".to_owned(),
        )
        .await
        .unwrap_or_else(|e| panic!("{e:?}"));
        tokio::time::sleep(Duration::from_millis(80)).await;

        // 第二回合
        hub.prompt_session(
            &created.session_id,
            "turn 2".to_owned(),
            Vec::new(),
            "owner".to_owned(),
        )
        .await
        .unwrap_or_else(|e| panic!("{e:?}"));
        tokio::time::sleep(Duration::from_millis(80)).await;

        let mut plan_frames = Vec::new();
        while let Ok(Some(ev)) =
            tokio::time::timeout(Duration::from_millis(40), sub.events.recv()).await
        {
            if let SessionStreamEvent::Delta(frame) = ev
                && frame.delta.kind == TimelineItemKind::PlanChecklist
            {
                plan_frames.push(*frame);
            }
        }
        assert_eq!(plan_frames.len(), 5);
        // 根第 0 回合 3 次更新必须共享同一 anchor_seq、event_seq 严格递增、item_key = "t0:plan"
        assert_eq!(plan_frames[0].delta.item_key, "t0:plan");
        assert_eq!(plan_frames[1].delta.item_key, "t0:plan");
        assert_eq!(plan_frames[2].delta.item_key, "t0:plan");
        assert_eq!(
            plan_frames[0].stamp.anchor_seq(),
            plan_frames[1].stamp.anchor_seq()
        );
        assert_eq!(
            plan_frames[1].stamp.anchor_seq(),
            plan_frames[2].stamp.anchor_seq()
        );
        assert!(plan_frames[0].stamp.event_seq() < plan_frames[1].stamp.event_seq());
        assert!(plan_frames[1].stamp.event_seq() < plan_frames[2].stamp.event_seq());
        assert_eq!(plan_frames[0].merge_mode, DeltaMergeMode::Replace);
        assert!(!plan_frames[0].delta.is_complete);
        assert!(plan_frames[1].delta.is_complete);
        assert!(!plan_frames[2].delta.is_complete);
        assert_eq!(plan_frames[0].delta.subagent_session_id, None);

        // 子会话独立 item_key 与新 anchor_seq
        assert_eq!(plan_frames[3].delta.item_key, "sub:sub-plan-1:t0:plan");
        assert_eq!(
            plan_frames[3].delta.subagent_session_id.as_deref(),
            Some("sub-plan-1")
        );
        assert!(plan_frames[3].delta.is_complete);
        assert_ne!(
            plan_frames[3].stamp.anchor_seq(),
            plan_frames[0].stamp.anchor_seq()
        );

        // 根第 1 回合新 item_key 与新 anchor_seq
        assert_eq!(plan_frames[4].delta.item_key, "t1:plan");
        assert_eq!(plan_frames[4].delta.turn_index, 1);
        assert!(plan_frames[4].delta.is_complete);
        assert_ne!(
            plan_frames[4].stamp.anchor_seq(),
            plan_frames[0].stamp.anchor_seq()
        );

        hub.shutdown_all().await;
    }
}

mod worktree_control_plane_tests {
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
    use std::sync::{Arc, Mutex};
    use std::time::Duration;

    use auriga_protocol::{
        ClientKind, CommandOutcome, CommandPayload, CommandResponse, ContractErrorCategory,
        DeltaMergeMode, ExternalSessionsListParams, HarnessCapabilities, HelloFrame,
        SessionArchiveParams, SessionCreateParams, SessionDeleteHardParams, SessionForkParams,
        SessionListParams, SessionPromptParams, TimelineDelta, TimelineEventStamp,
    };
    use tokio::sync::{Notify, mpsc};

    use crate::app::{AppConfig, ControlPlaneApp};
    use crate::domain::trust::{LocalPeerEvidence, TrustGate};
    use crate::ports::control_store::{
        ControlStore, ControlStoreError, InMemoryControlStore, SessionRecord, WorkspaceRecord,
    };
    use crate::ports::harness::{
        BoxFuture, ExternalSessionPage, HarnessLaunchSpec, HarnessPort, HarnessSessionHandle,
        HarnessStreamEvent, OpenedHarnessSession,
    };
    use crate::ports::snapshot::{
        SnapshotRecoverySource, SnapshotRecoveryState, SnapshotWriteSink,
    };
    use crate::ports::worktree::{WorktreeCreateRequest, WorktreePort, WorktreePrepared};

    #[derive(Default)]
    struct MockWtSessionHandle {
        events_tx: Arc<Mutex<Option<mpsc::Sender<HarnessStreamEvent>>>>,
        dropped_count: Arc<AtomicUsize>,
    }

    impl Drop for MockWtSessionHandle {
        fn drop(&mut self) {
            self.dropped_count.fetch_add(1, Ordering::SeqCst);
        }
    }

    impl HarnessSessionHandle for MockWtSessionHandle {
        fn prompt(
            &self,
            _text: &str,
            _attachment_blob_ids: &[String],
        ) -> BoxFuture<'_, Result<(), ContractErrorCategory>> {
            let tx = self.events_tx.lock().ok().and_then(|g| g.clone());
            Box::pin(async move {
                if let Some(tx) = tx {
                    tokio::spawn(async move {
                        let _ = tx
                            .send(HarnessStreamEvent::TurnFinished {
                                stop_reason: "end_turn".to_owned(),
                            })
                            .await;
                    });
                }
                Ok(())
            })
        }

        fn cancel(&self) -> BoxFuture<'_, Result<(), ContractErrorCategory>> {
            Box::pin(async { Ok(()) })
        }

        fn shutdown(&self) -> BoxFuture<'_, Result<(), ContractErrorCategory>> {
            Box::pin(async { Ok(()) })
        }
    }

    #[derive(Default)]
    struct MockWtHarness {
        fork_gate: Mutex<Option<(Arc<Notify>, Arc<Notify>)>>,
        order_log: Mutex<Vec<String>>,
        fail_fork_thread: AtomicBool,
        handle_drops: Arc<AtomicUsize>,
        session_seq: AtomicUsize,
    }

    impl MockWtHarness {
        fn push_event(&self, item: impl Into<String>) {
            if let Ok(mut g) = self.order_log.lock() {
                g.push(item.into());
            }
        }

        fn events(&self) -> Vec<String> {
            self.order_log.lock().map(|g| g.clone()).unwrap_or_default()
        }
    }

    impl HarnessPort for MockWtHarness {
        fn start_session(
            &self,
            _spec: HarnessLaunchSpec,
        ) -> BoxFuture<'_, Result<OpenedHarnessSession, ContractErrorCategory>> {
            let seq = self.session_seq.fetch_add(1, Ordering::Relaxed) + 1;
            let drops = Arc::clone(&self.handle_drops);
            Box::pin(async move {
                let (tx, rx) = mpsc::channel(16);
                let handle = Arc::new(MockWtSessionHandle {
                    events_tx: Arc::new(Mutex::new(Some(tx))),
                    dropped_count: drops,
                });
                Ok(OpenedHarnessSession {
                    native_session_id: Some(format!("nat-{seq}")),
                    handle,
                    events: rx,

                    session_capabilities: None,

                    initial_model: None,

                    initial_permission_mode: None,
                    initial_session_options: std::collections::BTreeMap::new(),
                })
            })
        }

        fn resume_session(
            &self,
            _spec: HarnessLaunchSpec,
            native_session_id: String,
        ) -> BoxFuture<'_, Result<OpenedHarnessSession, ContractErrorCategory>> {
            let _seq = self.session_seq.fetch_add(1, Ordering::Relaxed) + 1;
            let drops = Arc::clone(&self.handle_drops);
            Box::pin(async move {
                let (tx, rx) = mpsc::channel(16);
                let handle = Arc::new(MockWtSessionHandle {
                    events_tx: Arc::new(Mutex::new(Some(tx))),
                    dropped_count: drops,
                });
                Ok(OpenedHarnessSession {
                    native_session_id: Some(native_session_id),
                    handle,
                    events: rx,

                    session_capabilities: None,

                    initial_model: None,

                    initial_permission_mode: None,
                    initial_session_options: std::collections::BTreeMap::new(),
                })
            })
        }

        fn fork_thread(
            &self,
            _spec: HarnessLaunchSpec,
            _source_native_session_id: String,
        ) -> BoxFuture<'_, Result<String, ContractErrorCategory>> {
            if let Some((entered, release)) = self.fork_gate.lock().unwrap().take() {
                return Box::pin(async move {
                    entered.notify_one();
                    release.notified().await;
                    Err(ContractErrorCategory::InternalUnavailable)
                });
            }
            if self.fail_fork_thread.load(Ordering::SeqCst) {
                return Box::pin(async { Err(ContractErrorCategory::InternalUnavailable) });
            }
            let seq = self.session_seq.fetch_add(1, Ordering::Relaxed) + 1;
            Box::pin(async move { Ok(format!("nat-fork-{seq}")) })
        }

        fn delete_native_session(
            &self,
            _spec: HarnessLaunchSpec,
            _native_session_id: String,
        ) -> BoxFuture<'_, Result<bool, ContractErrorCategory>> {
            self.push_event("delete_native_session");
            Box::pin(async { Ok(true) })
        }

        fn list_external_sessions(
            &self,
            _spec: HarnessLaunchSpec,
            _cursor: Option<String>,
        ) -> BoxFuture<'_, Result<ExternalSessionPage, ContractErrorCategory>> {
            Box::pin(async {
                Ok(ExternalSessionPage {
                    sessions: Vec::new(),
                    next_cursor: None,
                })
            })
        }

        fn capabilities(&self, _harness_id: &str) -> BoxFuture<'_, HarnessCapabilities> {
            Box::pin(async {
                HarnessCapabilities {
                    supports_fork: true,
                    ..HarnessCapabilities::default()
                }
            })
        }
    }

    #[derive(Default)]
    struct MockWtPort {
        seq: AtomicUsize,
        remove_calls: Mutex<Vec<String>>,
        fail_remove: Arc<AtomicBool>,
        remove_entered: Arc<Notify>,
        remove_gate: Mutex<Option<Arc<Notify>>>,
        harness_log_ref: Option<Arc<MockWtHarness>>,
    }

    impl MockWtPort {
        fn with_harness_log(harness: Arc<MockWtHarness>) -> Self {
            Self {
                harness_log_ref: Some(harness),
                ..Self::default()
            }
        }

        fn removed_paths(&self) -> Vec<String> {
            self.remove_calls
                .lock()
                .map(|g| g.clone())
                .unwrap_or_default()
        }
    }

    impl WorktreePort for MockWtPort {
        fn probe_git_branch<'a>(
            &'a self,
            _workspace_path: &'a str,
        ) -> BoxFuture<'a, Option<String>> {
            Box::pin(async { Some("main".to_owned()) })
        }

        fn prepare_worktree(
            &self,
            req: WorktreeCreateRequest,
        ) -> BoxFuture<'_, Result<WorktreePrepared, ContractErrorCategory>> {
            let n = self.seq.fetch_add(1, Ordering::Relaxed) + 1;
            Box::pin(async move {
                if req.new_branch.starts_with('-') || req.new_branch.contains("..") {
                    return Err(ContractErrorCategory::InvalidRequest);
                }
                let slug = req.new_branch.replace('/', "-");
                Ok(WorktreePrepared {
                    canonical_worktree_path: format!("{}/__wt_{n}", req.source_workspace_path),
                    git_branch: req.new_branch,
                    worktree_display_path: format!("worktrees/repo/{slug}-{n}"),
                })
            })
        }

        fn remove_worktree<'a>(
            &'a self,
            canonical_worktree_path: &'a str,
        ) -> BoxFuture<'a, Result<bool, ContractErrorCategory>> {
            if let Some(ref h) = self.harness_log_ref {
                h.push_event(format!("remove_worktree:{canonical_worktree_path}"));
            }
            if let Ok(mut g) = self.remove_calls.lock() {
                g.push(canonical_worktree_path.to_owned());
            }
            let gate = self.remove_gate.lock().ok().and_then(|g| g.clone());
            let entered = Arc::clone(&self.remove_entered);
            let fail = Arc::clone(&self.fail_remove);
            Box::pin(async move {
                entered.notify_waiters();
                if let Some(g) = gate {
                    g.notified().await;
                }
                if fail.load(Ordering::SeqCst) {
                    return Err(ContractErrorCategory::InternalUnavailable);
                }
                Ok(true)
            })
        }
    }

    struct EmptySnap;
    impl SnapshotRecoverySource for EmptySnap {
        fn recovery_state(&self, _session_id: &str) -> SnapshotRecoveryState {
            super::fresh_session()
        }
    }
    impl SnapshotWriteSink for EmptySnap {
        fn mark_session_active(&self, _root_session_id: &str) {}
        fn append_delta(
            &self,
            _root_session_id: &str,
            _stamp: TimelineEventStamp,
            _merge_mode: DeltaMergeMode,
            _delta: TimelineDelta,
        ) {
        }
        fn flush_session_clean(&self, _root_session_id: &str) {}
    }

    #[test]
    fn worktree_types_and_session_record_redact_sensitive_paths_and_titles_in_debug() {
        let req = WorktreeCreateRequest {
            source_workspace_path: "D:/secret/user/project".to_owned(),
            base_branch: Some("main".to_owned()),
            new_branch: "feat/demo".to_owned(),
        };
        for req_dbg in [format!("{req:?}"), format!("{req:#?}")] {
            assert!(!req_dbg.contains("D:/secret/user/project"));
            assert!(req_dbg.contains("[REDACTED]"));
        }

        let prep = WorktreePrepared {
            canonical_worktree_path: "C:/Users/alice/AppData/Local/Auriga/worktrees/ab/feat"
                .to_owned(),
            git_branch: "feat/demo".to_owned(),
            worktree_display_path: "worktrees/ab/feat-1234".to_owned(),
        };
        // CSTR-010④：Debug 同时隐藏物理路径与相对工作树展示路径，业务字段本身保持原值供 UI 展示与持久化。
        assert_eq!(prep.worktree_display_path, "worktrees/ab/feat-1234");
        for prep_dbg in [format!("{prep:?}"), format!("{prep:#?}")] {
            assert!(!prep_dbg.contains("C:/Users/alice"));
            assert!(!prep_dbg.contains("worktrees/ab/feat-1234"));
            assert!(prep_dbg.contains("[REDACTED]"));
        }

        let rec = SessionRecord {
            session_id: "s-dbg".to_owned(),
            workspace_id: "ws-1".to_owned(),
            harness_id: "codex".to_owned(),
            native_session_id: None,
            title: Some("TopSecretSessionTitle".to_owned()),
            archived: false,
            git_branch: Some("feat/demo".to_owned()),
            is_worktree: true,
            worktree_path: Some("D:/private/wt/secret_path".to_owned()),
            worktree_cleaned: false,
            created_at_ms: 1,
            updated_at_ms: 1,
        };
        for session_record_dbg in [format!("{rec:?}"), format!("{rec:#?}")] {
            assert!(!session_record_dbg.contains("TopSecretSessionTitle"));
            assert!(!session_record_dbg.contains("D:/private/wt/secret_path"));
            assert!(session_record_dbg.contains("[REDACTED]"));
        }

        let summary = auriga_protocol::SessionSummary {
            session_id: "s-dbg".to_owned(),
            workspace_path: "D:/secret/user/project".to_owned(),
            harness_id: "codex".to_owned(),
            title: Some("TopSecretSessionTitle".to_owned()),
            generation: auriga_protocol::TimelineGeneration::new(1, 1),
            is_running: false,
            pending_approvals: 0,
            queued_inputs: 0,
            archived: false,
            capabilities: auriga_protocol::HarnessCapabilities::default(),
            model: None,
            permission_mode: None,
            git_branch: Some("feat/demo".to_owned()),
            is_worktree: true,
            worktree_path: Some("worktrees/ab/feat-1234".to_owned()),
            worktree_cleaned: false,
            idle_warning: None,
            session_options: std::collections::BTreeMap::new(),
        };
        assert_eq!(
            summary.worktree_path.as_deref(),
            Some("worktrees/ab/feat-1234")
        );
        for summary_dbg in [format!("{summary:?}"), format!("{summary:#?}")] {
            assert!(!summary_dbg.contains("D:/secret/user/project"));
            assert!(!summary_dbg.contains("TopSecretSessionTitle"));
            assert!(!summary_dbg.contains("worktrees/ab/feat-1234"));
            assert!(summary_dbg.contains("[REDACTED]"));
        }
    }

    #[test]
    fn in_memory_store_mark_session_worktree_cleaned_matches_contract() {
        let store = InMemoryControlStore::new();
        assert!(matches!(
            store.mark_session_worktree_cleaned("missing", true, 100),
            Err(ControlStoreError::NotFound(_))
        ));
        store
            .register_workspace(WorkspaceRecord {
                workspace_id: "ws-1".to_owned(),
                canonical_path: "D:/repo".to_owned(),
                display_name: "repo".to_owned(),
                created_at_ms: 10,
            })
            .unwrap();
        store
            .create_session(SessionRecord {
                session_id: "s-1".to_owned(),
                workspace_id: "ws-1".to_owned(),
                harness_id: "codex".to_owned(),
                native_session_id: None,
                title: None,
                archived: false,
                git_branch: Some("feat/wt".to_owned()),
                is_worktree: true,
                worktree_path: Some("worktrees/r/feat-wt".to_owned()),
                worktree_cleaned: false,
                created_at_ms: 10,
                updated_at_ms: 10,
            })
            .unwrap();

        let cleaned = store
            .mark_session_worktree_cleaned("s-1", true, 200)
            .unwrap();
        assert!(cleaned.worktree_cleaned);
        assert_eq!(cleaned.updated_at_ms, 200);
        let uncleaned = store
            .mark_session_worktree_cleaned("s-1", false, 300)
            .unwrap();
        assert!(!uncleaned.worktree_cleaned);
    }

    #[tokio::test]
    #[allow(clippy::too_many_lines)]
    async fn worktree_create_fork_rollback_sibling_guard_and_cleaning_mutex_hold() {
        let store = Arc::new(InMemoryControlStore::new());
        let trust = Arc::new(TrustGate::new(
            0xB04,
            super::owner(),
            Box::new(super::FixedJwsVerifier),
        ));
        let owner_grant = trust
            .admit_local(
                &HelloFrame::current(ClientKind::LocalWorkbench),
                &LocalPeerEvidence::InProcessChannel,
            )
            .unwrap();
        let snap = Arc::new(EmptySnap);
        let harness = Arc::new(MockWtHarness::default());
        let wt_port = Arc::new(MockWtPort::with_harness_log(Arc::clone(&harness)));

        let mut cfg = AppConfig::new("node-b04");
        cfg.worktree_port = Arc::clone(&wt_port) as Arc<dyn WorktreePort>;
        let app = Arc::new(ControlPlaneApp::new(
            cfg,
            Arc::clone(&trust),
            store.clone(),
            snap.clone(),
            snap,
            harness.clone(),
        ));

        // 1. 显式空分支名与未启用 use_worktree 携带分支名均拒收 InvalidRequest。
        for (req_id, params) in [
            (
                "empty-new",
                SessionCreateParams {
                    workspace_path: "D:/repo-b04".to_owned(),
                    harness_id: "codex".to_owned(),
                    title: None,
                    model: None,
                    permission_mode: None,
                    use_worktree: Some(true),
                    base_branch: None,
                    new_branch: Some(String::new()),
                    session_options: std::collections::BTreeMap::new(),
                },
            ),
            (
                "empty-base",
                SessionCreateParams {
                    workspace_path: "D:/repo-b04".to_owned(),
                    harness_id: "codex".to_owned(),
                    title: None,
                    model: None,
                    permission_mode: None,
                    use_worktree: Some(true),
                    base_branch: Some("   ".to_owned()),
                    new_branch: Some("feat/x".to_owned()),
                    session_options: std::collections::BTreeMap::new(),
                },
            ),
            (
                "branch-without-flag",
                SessionCreateParams {
                    workspace_path: "D:/repo-b04".to_owned(),
                    harness_id: "codex".to_owned(),
                    title: None,
                    model: None,
                    permission_mode: None,
                    use_worktree: Some(false),
                    base_branch: None,
                    new_branch: Some("feat/x".to_owned()),
                    session_options: std::collections::BTreeMap::new(),
                },
            ),
        ] {
            assert!(matches!(
                app.execute_idempotent_command(
                    &owner_grant,
                    req_id,
                    CommandPayload::SessionCreate(params),
                )
                .await,
                CommandOutcome::Err {
                    category: ContractErrorCategory::InvalidRequest,
                    ..
                }
            ));
        }

        // 2. 创建启用 Worktree 的主会话（省略 new_branch 自动生成安全分支）并唤醒绑定原生 ID。
        let create_out = app
            .execute_idempotent_command(
                &owner_grant,
                "create-wt-auto",
                CommandPayload::SessionCreate(SessionCreateParams {
                    workspace_path: "D:/repo-b04".to_owned(),
                    harness_id: "codex".to_owned(),
                    title: Some("WT Auto".to_owned()),
                    model: None,
                    permission_mode: None,
                    use_worktree: Some(true),
                    base_branch: None,
                    new_branch: None,
                    session_options: std::collections::BTreeMap::new(),
                }),
            )
            .await;
        let CommandOutcome::Ok {
            response: CommandResponse::SessionCreate(created),
        } = create_out
        else {
            panic!("expected SessionCreate Ok, got {create_out:?}");
        };
        assert!(matches!(
            app.execute_idempotent_command(
                &owner_grant,
                "prompt-wt",
                CommandPayload::SessionPrompt(SessionPromptParams {
                    session_id: created.session_id.clone(),
                    text: "wake".to_owned(),
                    attachment_blob_ids: Vec::new(),
                    effort: None,
                    turn_options: std::collections::BTreeMap::new(),
                }),
            )
            .await,
            CommandOutcome::Ok { .. }
        ));
        tokio::time::sleep(Duration::from_millis(20)).await;

        // 3. fork_thread 失败时补偿清理已建 Worktree；恢复后普通 fork 共享同 workspace_id，阻断主会话 cleanup_worktree。
        harness.fail_fork_thread.store(true, Ordering::SeqCst);
        let fork_fail = app
            .execute_idempotent_command(
                &owner_grant,
                "fork-fail-rollback",
                CommandPayload::SessionFork(SessionForkParams {
                    session_id: created.session_id.clone(),
                    use_worktree: Some(true),
                    base_branch: Some("main".to_owned()),
                    new_branch: Some("feat/fork-fail".to_owned()),
                }),
            )
            .await;
        assert!(matches!(
            fork_fail,
            CommandOutcome::Err {
                category: ContractErrorCategory::InternalUnavailable,
                ..
            }
        ));
        assert_eq!(wt_port.removed_paths().len(), 1);
        wt_port.fail_remove.store(true, Ordering::SeqCst);
        let failed = app
            .execute_idempotent_command(
                &owner_grant,
                "fork-cleanup-blocked",
                CommandPayload::SessionFork(SessionForkParams {
                    session_id: created.session_id.clone(),
                    use_worktree: Some(true),
                    base_branch: Some("main".into()),
                    new_branch: Some("feat/blocked".into()),
                }),
            )
            .await;
        assert_eq!(wt_port.removed_paths().len(), 2);
        assert!(
            matches!(failed,CommandOutcome::Err{category:ContractErrorCategory::InternalUnavailable,message} if message.contains("补偿未完成"))
        );
        wt_port.fail_remove.store(false, Ordering::SeqCst);
        harness.fail_fork_thread.store(false, Ordering::SeqCst);

        let entered = Arc::new(Notify::new());
        let release = Arc::new(Notify::new());
        *harness.fork_gate.lock().unwrap() = Some((entered.clone(), release.clone()));
        let shared_path = "D:/repo-b04/__wt_1/__wt_4";
        let (failed, ()) = tokio::join!(
            app.execute_idempotent_command(
                &owner_grant,
                "fork-shared",
                CommandPayload::SessionFork(SessionForkParams {
                    session_id: created.session_id.clone(),
                    use_worktree: Some(true),
                    base_branch: None,
                    new_branch: Some("feat/shared".into())
                })
            ),
            async {
                tokio::time::timeout(Duration::from_secs(3), entered.notified())
                    .await
                    .unwrap();
                assert!(
                    app.session_hub()
                        .begin_cleaning_workspace(shared_path)
                        .is_err()
                );
                app.session_hub()
                    .find_or_register_external_session(shared_path, "codex", "other-owner", None)
                    .await
                    .unwrap();
                release.notify_one();
            }
        );
        assert!(matches!(failed,CommandOutcome::Err{message,..} if message.contains("补偿未完成")));
        assert_eq!(wt_port.removed_paths().len(), 2);

        let (release_write, wait_write) = std::sync::mpsc::channel();
        *store.create_gate.lock().unwrap() = Some(wait_write);
        let timeout = app
            .execute_idempotent_command(
                &owner_grant,
                "late-write",
                CommandPayload::SessionCreate(SessionCreateParams {
                    workspace_path: "D:/repo-b04".into(),
                    harness_id: "codex".into(),
                    title: Some("late".into()),
                    model: None,
                    permission_mode: None,
                    use_worktree: Some(true),
                    base_branch: None,
                    new_branch: Some("feat/late".into()),
                    session_options: std::collections::BTreeMap::new(),
                }),
            )
            .await;
        assert!(
            matches!(timeout,CommandOutcome::Err{message,..} if message.contains("补偿未完成"))
        );
        assert!(
            app.session_hub()
                .begin_cleaning_workspace("D:/repo-b04/__wt_5")
                .is_err()
        );
        release_write.send(()).unwrap();
        tokio::time::timeout(Duration::from_secs(3), async {
            while !store
                .list_sessions(true)
                .unwrap()
                .iter()
                .any(|s| s.title.as_deref() == Some("late"))
            {
                tokio::time::sleep(Duration::from_millis(5)).await;
            }
        })
        .await
        .unwrap();
        assert_eq!(wt_port.removed_paths().len(), 2);

        // 普通 fork（不开启新 worktree）共享源会话隔离工作区。
        let CommandOutcome::Ok {
            response: CommandResponse::SessionFork(sibling_forked),
        } = app
            .execute_idempotent_command(
                &owner_grant,
                "fork-sibling",
                CommandPayload::SessionFork(SessionForkParams {
                    session_id: created.session_id.clone(),
                    use_worktree: Some(false),
                    base_branch: None,
                    new_branch: None,
                }),
            )
            .await
        else {
            panic!("expected sibling fork ok");
        };

        // 同 workspace_id 存在共享兄弟会话时，拒绝销毁 Worktree 目录。
        assert!(matches!(
            app.execute_idempotent_command(
                &owner_grant,
                "arch-blocked-by-sibling",
                CommandPayload::SessionArchive(SessionArchiveParams {
                    session_id: created.session_id.clone(),
                    archived: true,
                    cleanup_worktree: true,
                }),
            )
            .await,
            CommandOutcome::Err {
                category: ContractErrorCategory::InvalidRequest,
                ..
            }
        ));
        assert_eq!(wt_port.removed_paths().len(), 2);

        // 先删除兄弟会话（cleanup_worktree: false），随后 verify cleanupWorktree: false 归档保留目录。
        assert!(matches!(
            app.execute_idempotent_command(
                &owner_grant,
                "del-sibling",
                CommandPayload::SessionDeleteHard(SessionDeleteHardParams {
                    session_id: sibling_forked.forked_session_id,
                    cleanup_worktree: false,
                }),
            )
            .await,
            CommandOutcome::Ok { .. }
        ));
        assert!(matches!(
            app.execute_idempotent_command(
                &owner_grant,
                "arch-keep-wt",
                CommandPayload::SessionArchive(SessionArchiveParams {
                    session_id: created.session_id.clone(),
                    archived: true,
                    cleanup_worktree: false,
                }),
            )
            .await,
            CommandOutcome::Ok { .. }
        ));
        assert_eq!(wt_port.removed_paths().len(), 2);

        // archived: false + cleanup_worktree: true 非法组合拒收。
        assert!(matches!(
            app.execute_idempotent_command(
                &owner_grant,
                "unarchive-cleanup-invalid",
                CommandPayload::SessionArchive(SessionArchiveParams {
                    session_id: created.session_id.clone(),
                    archived: false,
                    cleanup_worktree: true,
                }),
            )
            .await,
            CommandOutcome::Err {
                category: ContractErrorCategory::InvalidRequest,
                ..
            }
        ));

        // 4. 在清理窗口中通过 gate 暂停 remove_worktree，验证外部只读列表与并发恢复被 WorkspaceCleaningGuard 阻断，
        //    同时校验清理失败不能推进原生删除。
        let before_native = harness
            .events()
            .iter()
            .filter(|e| e.as_str() == "delete_native_session")
            .count();
        let gate = Arc::new(Notify::new());
        *wt_port.remove_gate.lock().unwrap() = Some(Arc::clone(&gate));
        let app_clone = Arc::clone(&app);
        let grant_clone = trust
            .admit_local(
                &HelloFrame::current(ClientKind::LocalWorkbench),
                &LocalPeerEvidence::InProcessChannel,
            )
            .unwrap();
        let sid_clone = created.session_id.clone();
        let del_task = tokio::spawn(async move {
            app_clone
                .execute_idempotent_command(
                    &grant_clone,
                    "del-cleanup-gated",
                    CommandPayload::SessionDeleteHard(SessionDeleteHardParams {
                        session_id: sid_clone,
                        cleanup_worktree: true,
                    }),
                )
                .await
        });
        wt_port.remove_entered.notified().await;

        let blocked_ext = app
            .execute_idempotent_command(
                &owner_grant,
                "ext-during-clean",
                CommandPayload::ExternalSessionsList(ExternalSessionsListParams {
                    workspace_path: "D:/repo-b04/__wt_1".to_owned(),
                    harness_id: "codex".to_owned(),
                    cursor: None,
                }),
            )
            .await;
        assert!(matches!(
            blocked_ext,
            CommandOutcome::Err {
                category: ContractErrorCategory::InvalidRequest,
                ..
            }
        ));

        // 注入首次 remove_worktree 失败，验证中止并保留会话记录以供解锁后重试。
        wt_port.fail_remove.store(true, Ordering::SeqCst);
        gate.notify_waiters();
        let del_fail = del_task.await.unwrap();
        assert!(matches!(
            del_fail,
            CommandOutcome::Err {
                category: ContractErrorCategory::InternalUnavailable,
                ..
            }
        ));
        assert!(store.get_session(&created.session_id).unwrap().is_some());

        assert_eq!(
            harness
                .events()
                .iter()
                .filter(|e| e.as_str() == "delete_native_session")
                .count(),
            before_native
        );
        // 解除故障重试硬删除成功，核实执行时序与 SessionSummary 彻底移除。
        *wt_port.remove_gate.lock().unwrap() = None;
        wt_port.fail_remove.store(false, Ordering::SeqCst);
        let del_ok = app
            .execute_idempotent_command(
                &owner_grant,
                "del-cleanup-retry-ok",
                CommandPayload::SessionDeleteHard(SessionDeleteHardParams {
                    session_id: created.session_id.clone(),
                    cleanup_worktree: true,
                }),
            )
            .await;
        assert!(matches!(del_ok, CommandOutcome::Ok { .. }));
        assert!(store.get_session(&created.session_id).unwrap().is_none());

        let events = harness.events();
        let pos_native = events
            .iter()
            .rposition(|e| e == "delete_native_session")
            .expect("delete_native_session logged");
        let pos_remove = events
            .iter()
            .rposition(|e| e == "remove_worktree:D:/repo-b04/__wt_1")
            .expect("remove_worktree logged for __wt_1");
        assert!(pos_remove < pos_native);

        // 核对 SessionList 正常映射非 Worktree 与 Worktree 归档摘要。
        let CommandOutcome::Ok {
            response: CommandResponse::SessionCreate(plain),
        } = app
            .execute_idempotent_command(
                &owner_grant,
                "create-plain",
                CommandPayload::SessionCreate(SessionCreateParams {
                    workspace_path: "D:/plain-repo".to_owned(),
                    harness_id: "codex".to_owned(),
                    title: None,
                    model: None,
                    permission_mode: None,
                    use_worktree: Some(false),
                    base_branch: None,
                    new_branch: None,
                    session_options: std::collections::BTreeMap::new(),
                }),
            )
            .await
        else {
            panic!("expected plain session");
        };
        let CommandOutcome::Ok {
            response: CommandResponse::SessionList(list),
        } = app
            .execute_idempotent_command(
                &owner_grant,
                "list-sessions",
                CommandPayload::SessionList(SessionListParams {
                    include_archived: true,
                }),
            )
            .await
        else {
            panic!("expected SessionList");
        };
        let summary = list
            .sessions
            .iter()
            .find(|s| s.session_id == plain.session_id)
            .expect("find plain session");
        assert_eq!(summary.git_branch.as_deref(), Some("main"));
        assert!(!summary.is_worktree);

        // 也验证在归档 cleanup_worktree 清理窗口中，并发 SessionPrompt 无法恢复 Actor（通过 gate 暂停验证），
        // 清理完成后 worktreeCleaned == true 且重复归档幂等成功。
        let CommandOutcome::Ok {
            response: CommandResponse::SessionCreate(wt_arch),
        } = app
            .execute_idempotent_command(
                &owner_grant,
                "create-wt-for-archive-gate",
                CommandPayload::SessionCreate(SessionCreateParams {
                    workspace_path: "D:/repo-b04".to_owned(),
                    harness_id: "codex".to_owned(),
                    title: None,
                    model: None,
                    permission_mode: None,
                    use_worktree: Some(true),
                    base_branch: None,
                    new_branch: Some("feat/wt-arch-gate".to_owned()),
                    session_options: std::collections::BTreeMap::new(),
                }),
            )
            .await
        else {
            panic!("expected wt_arch created");
        };
        let arch_gate = Arc::new(Notify::new());
        *wt_port.remove_gate.lock().unwrap() = Some(Arc::clone(&arch_gate));
        let app_arch = Arc::clone(&app);
        let grant_arch = trust
            .admit_local(
                &HelloFrame::current(ClientKind::LocalWorkbench),
                &LocalPeerEvidence::InProcessChannel,
            )
            .unwrap();
        let sid_arch = wt_arch.session_id.clone();
        let arch_task = tokio::spawn(async move {
            app_arch
                .execute_idempotent_command(
                    &grant_arch,
                    "arch-cleanup-gated",
                    CommandPayload::SessionArchive(SessionArchiveParams {
                        session_id: sid_arch,
                        archived: true,
                        cleanup_worktree: true,
                    }),
                )
                .await
        });
        wt_port.remove_entered.notified().await;
        let prompt_blocked = app
            .execute_idempotent_command(
                &owner_grant,
                "prompt-while-arch-cleaning",
                CommandPayload::SessionPrompt(SessionPromptParams {
                    session_id: wt_arch.session_id.clone(),
                    text: "hi".to_owned(),
                    attachment_blob_ids: Vec::new(),
                    effort: None,
                    turn_options: std::collections::BTreeMap::new(),
                }),
            )
            .await;
        assert!(matches!(
            prompt_blocked,
            CommandOutcome::Err {
                category: ContractErrorCategory::InvalidRequest,
                ..
            }
        ));
        *wt_port.remove_gate.lock().unwrap() = None;
        arch_gate.notify_waiters();
        assert!(matches!(
            arch_task.await.unwrap(),
            CommandOutcome::Ok { .. }
        ));
        let rec_after_arch = store.get_session(&wt_arch.session_id).unwrap().unwrap();
        assert!(rec_after_arch.archived);
        assert!(rec_after_arch.worktree_cleaned);

        // 对已清理 Worktree 的会话重复执行 cleanup_worktree 归档应幂等返回成功（不再二次触发 remove_worktree）。
        let removed_before_idem = wt_port.removed_paths().len();
        assert!(matches!(
            app.execute_idempotent_command(
                &owner_grant,
                "arch-cleanup-idem",
                CommandPayload::SessionArchive(SessionArchiveParams {
                    session_id: wt_arch.session_id,
                    archived: true,
                    cleanup_worktree: true,
                }),
            )
            .await,
            CommandOutcome::Ok { .. }
        ));
        assert_eq!(wt_port.removed_paths().len(), removed_before_idem);

        app.shutdown_sessions().await;
    }
}

mod sess_025_026_config_update_tests {
    use std::sync::Arc;
    use std::sync::Mutex;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::time::Duration;

    use auriga_protocol::{
        ClientKind, CommandOutcome, CommandPayload, CommandResponse, ContractErrorCategory,
        DriverTrackWire, HarnessCapabilities, HarnessPermissionModeWire, HelloFrame,
        SessionArchiveParams, SessionConfigUpdateParams, SessionCreateParams, SessionListParams,
        SessionPromptParams, TimelineDelta, TimelineEventStamp, WatchState, WatchTopic,
    };
    use tokio::sync::mpsc;

    use crate::app::{AppConfig, ControlPlaneApp};
    use crate::domain::session_hub::SessionResourcePolicy;
    use crate::domain::trust::{LocalPeerEvidence, PairedDevice, PairedDeviceKind, TrustGate};
    use crate::ports::control_store::InMemoryControlStore;
    use crate::ports::harness::{
        BoxFuture, HarnessLaunchSpec, HarnessPort, HarnessSessionHandle, HarnessStreamEvent,
        OpenedHarnessSession,
    };
    use crate::ports::snapshot::{
        SnapshotRecoverySource, SnapshotRecoveryState, SnapshotWriteSink,
    };

    #[derive(Default)]
    struct ConfigurableStubHarnessState {
        caps_by_harness: Mutex<std::collections::HashMap<String, HarnessCapabilities>>,
        start_calls: AtomicUsize,
        resume_calls: AtomicUsize,
        set_config_calls: AtomicUsize,
        shutdown_calls: AtomicUsize,
        prompt_calls: AtomicUsize,
        applied_configs: Mutex<Vec<(Option<String>, Option<String>)>>,
        fail_set_config_with: Mutex<Option<ContractErrorCategory>>,
        opened_initial_model: Mutex<Option<String>>,
        opened_initial_mode: Mutex<Option<String>>,
        opened_session_caps: Mutex<Option<HarnessCapabilities>>,
    }

    struct ConfigurableStubHarnessPort {
        state: Arc<ConfigurableStubHarnessState>,
    }

    struct ConfigurableStubSession {
        state: Arc<ConfigurableStubHarnessState>,
        events_tx: mpsc::Sender<HarnessStreamEvent>,
    }

    impl HarnessSessionHandle for ConfigurableStubSession {
        fn prompt(
            &self,
            _text: &str,
            _attachment_blob_ids: &[String],
        ) -> BoxFuture<'_, Result<(), ContractErrorCategory>> {
            self.state.prompt_calls.fetch_add(1, Ordering::SeqCst);
            let tx = self.events_tx.clone();
            Box::pin(async move {
                let _ = tx
                    .send(HarnessStreamEvent::TurnStarted {
                        native_turn_id: "nt-cfg".to_owned(),
                    })
                    .await;
                let _ = tx
                    .send(HarnessStreamEvent::TurnFinished {
                        stop_reason: "end_turn".to_owned(),
                    })
                    .await;
                Ok(())
            })
        }

        fn set_session_config<'a>(
            &'a self,
            patch: &'a crate::ports::harness::SessionOptionPatch,
        ) -> BoxFuture<'a, Result<(), crate::ports::harness::SessionConfigApplyError>> {
            self.state.set_config_calls.fetch_add(1, Ordering::SeqCst);
            let m = patch.model.clone();
            let pm = patch.permission_mode.clone();
            let state = Arc::clone(&self.state);
            Box::pin(async move {
                if let Some(err) = state.fail_set_config_with.lock().ok().and_then(|g| *g) {
                    return Err(crate::ports::harness::SessionConfigApplyError::new(err));
                }
                if let Ok(mut applied) = state.applied_configs.lock() {
                    applied.push((m, pm));
                }
                Ok(())
            })
        }

        fn cancel(&self) -> BoxFuture<'_, Result<(), ContractErrorCategory>> {
            Box::pin(async { Ok(()) })
        }

        fn shutdown(&self) -> BoxFuture<'_, Result<(), ContractErrorCategory>> {
            self.state.shutdown_calls.fetch_add(1, Ordering::SeqCst);
            Box::pin(async { Ok(()) })
        }
    }

    impl HarnessPort for ConfigurableStubHarnessPort {
        fn capabilities(&self, harness_id: &str) -> BoxFuture<'_, HarnessCapabilities> {
            let caps = self
                .state
                .caps_by_harness
                .lock()
                .ok()
                .and_then(|m| m.get(harness_id).cloned())
                .unwrap_or_default();
            Box::pin(async move { caps })
        }

        fn start_session(
            &self,
            _spec: HarnessLaunchSpec,
        ) -> BoxFuture<'_, Result<OpenedHarnessSession, ContractErrorCategory>> {
            let n = self.state.start_calls.fetch_add(1, Ordering::SeqCst) + 1;
            let state = Arc::clone(&self.state);
            Box::pin(async move {
                let (tx, rx) = mpsc::channel(32);
                let session_capabilities = state
                    .opened_session_caps
                    .lock()
                    .ok()
                    .and_then(|g| g.clone());
                let initial_model = state
                    .opened_initial_model
                    .lock()
                    .ok()
                    .and_then(|g| g.clone());
                let initial_permission_mode = state
                    .opened_initial_mode
                    .lock()
                    .ok()
                    .and_then(|g| g.clone());
                Ok(OpenedHarnessSession {
                    native_session_id: Some(format!("nat-cfg-{n}")),
                    handle: Arc::new(ConfigurableStubSession {
                        state,
                        events_tx: tx,
                    }),
                    events: rx,
                    session_capabilities,
                    initial_model,
                    initial_permission_mode,
                    initial_session_options: std::collections::BTreeMap::new(),
                })
            })
        }

        fn resume_session(
            &self,
            _spec: HarnessLaunchSpec,
            native_session_id: String,
        ) -> BoxFuture<'_, Result<OpenedHarnessSession, ContractErrorCategory>> {
            self.state.resume_calls.fetch_add(1, Ordering::SeqCst);
            let state = Arc::clone(&self.state);
            Box::pin(async move {
                let (tx, rx) = mpsc::channel(32);
                let session_capabilities = state
                    .opened_session_caps
                    .lock()
                    .ok()
                    .and_then(|g| g.clone());
                let initial_model = state
                    .opened_initial_model
                    .lock()
                    .ok()
                    .and_then(|g| g.clone());
                let initial_permission_mode = state
                    .opened_initial_mode
                    .lock()
                    .ok()
                    .and_then(|g| g.clone());
                Ok(OpenedHarnessSession {
                    native_session_id: Some(native_session_id),
                    handle: Arc::new(ConfigurableStubSession {
                        state,
                        events_tx: tx,
                    }),
                    events: rx,
                    session_capabilities,
                    initial_model,
                    initial_permission_mode,
                    initial_session_options: std::collections::BTreeMap::new(),
                })
            })
        }
    }

    struct StubRecovery(SnapshotRecoveryState);
    impl SnapshotRecoverySource for StubRecovery {
        fn recovery_state(&self, _root_session_id: &str) -> SnapshotRecoveryState {
            self.0
        }
    }

    struct StubSink;
    impl SnapshotWriteSink for StubSink {
        fn mark_session_active(&self, _root_session_id: &str) {}
        fn append_delta(
            &self,
            _root_session_id: &str,
            _stamp: TimelineEventStamp,
            _merge_mode: auriga_protocol::DeltaMergeMode,
            _delta: TimelineDelta,
        ) {
        }
        fn flush_session_clean(&self, _root_session_id: &str) {}
    }

    fn codex_caps() -> HarnessCapabilities {
        HarnessCapabilities {
            driver_track: DriverTrackWire::Native,
            models: vec!["gpt-5.4".to_owned(), "gpt-5.4-mini".to_owned()],
            default_model: Some("gpt-5.4".to_owned()),
            permission_modes: vec![
                HarnessPermissionModeWire {
                    id: "read-only".to_owned(),
                    label: "只读".to_owned(),
                    description: None,
                    dangerous: false,
                },
                HarnessPermissionModeWire {
                    id: "workspace-write".to_owned(),
                    label: "受控写入".to_owned(),
                    description: None,
                    dangerous: false,
                },
                HarnessPermissionModeWire {
                    id: "danger-full-access".to_owned(),
                    label: "完全访问".to_owned(),
                    description: None,
                    dangerous: true,
                },
            ],
            default_permission_mode: Some("workspace-write".to_owned()),
            supports_effort: true,
            supported_efforts: vec!["low".to_owned(), "high".to_owned()],
            ..HarnessCapabilities::default()
        }
    }

    fn pi_caps() -> HarnessCapabilities {
        HarnessCapabilities {
            driver_track: DriverTrackWire::StandardAcp,
            models: vec!["claude-sonnet-4".to_owned()],
            default_model: Some("claude-sonnet-4".to_owned()),
            permission_modes: Vec::new(),
            default_permission_mode: None,
            ..HarnessCapabilities::default()
        }
    }

    fn build_app(
        state: Arc<ConfigurableStubHarnessState>,
        idle_override: Option<Duration>,
    ) -> (Arc<ControlPlaneApp>, Arc<TrustGate>) {
        let store = Arc::new(InMemoryControlStore::default());
        let trust = Arc::new(TrustGate::new(
            0xB03,
            super::owner(),
            Box::new(super::FixedJwsVerifier),
        ));
        let mut cfg = AppConfig::new("cp-b03-tests");
        cfg.policy = SessionResourcePolicy {
            idle_reclaim_seconds: 3600,
            max_queued_inputs_per_session: 3,
        };
        cfg.idle_reclaim_override = idle_override;
        let app = Arc::new(ControlPlaneApp::new(
            cfg,
            Arc::clone(&trust),
            store,
            Arc::new(StubRecovery(super::fresh_session())),
            Arc::new(StubSink),
            Arc::new(ConfigurableStubHarnessPort { state }),
        ));
        (app, trust)
    }

    #[tokio::test]
    #[allow(clippy::too_many_lines)]
    async fn sess_025_config_update_rbac_validation_cold_zero_spawn_and_idempotency() {
        let state = Arc::new(ConfigurableStubHarnessState::default());
        {
            let mut map = state.caps_by_harness.lock().expect("caps");
            map.insert("codex".to_owned(), codex_caps());
            map.insert("pi".to_owned(), pi_caps());
        }
        let (app, trust) = build_app(Arc::clone(&state), None);

        let owner_grant = trust
            .admit_local(
                &HelloFrame::current(ClientKind::LocalWorkbench),
                &LocalPeerEvidence::InProcessChannel,
            )
            .unwrap_or_else(|e| unreachable!("{e:?}"));
        let admin_grant = trust
            .admit_local(
                &HelloFrame::current(ClientKind::LocalAdminCli),
                &LocalPeerEvidence::OsPeerCredential(super::owner()),
            )
            .unwrap_or_else(|e| unreachable!("{e:?}"));
        let owner_adm = owner_grant.admin_token().unwrap_or_else(|| unreachable!());
        trust
            .approve_pairing(
                owner_adm,
                PairedDevice {
                    device_id: "dev-cli".to_owned(),
                    kind: PairedDeviceKind::Client,
                    public_key: vec![1, 2, 3],
                },
            )
            .unwrap_or_else(|e| unreachable!("{e:?}"));
        trust
            .approve_pairing(
                owner_adm,
                PairedDevice {
                    device_id: "dev-not".to_owned(),
                    kind: PairedDeviceKind::Notifier {
                        notifier_scope_id: 7,
                    },
                    public_key: vec![4, 5, 6],
                },
            )
            .unwrap_or_else(|e| unreachable!("{e:?}"));
        let remote_grant = trust
            .admit_remote(
                &HelloFrame::current(ClientKind::RemoteSessionClient),
                &super::assertion("dev-cli", "valid-jws"),
            )
            .unwrap_or_else(|e| unreachable!("{e:?}"));
        let notifier_grant = trust
            .admit_remote(
                &HelloFrame::current(ClientKind::RemoteNotifierRelay),
                &super::assertion("dev-not", "valid-jws"),
            )
            .unwrap_or_else(|e| unreachable!("{e:?}"));

        let codex_sid = match app
            .execute_idempotent_command(
                &owner_grant,
                "mk-codex",
                CommandPayload::SessionCreate(SessionCreateParams {
                    workspace_path: "D:/repo-b03".to_owned(),
                    harness_id: "codex".to_owned(),
                    title: None,
                    model: None,
                    permission_mode: None,
                    use_worktree: None,
                    base_branch: None,
                    new_branch: None,
                    session_options: std::collections::BTreeMap::new(),
                }),
            )
            .await
        {
            CommandOutcome::Ok {
                response: CommandResponse::SessionCreate(res),
            } => res.session_id,
            other => panic!("unexpected create codex: {other:?}"),
        };
        let pi_sid = match app
            .execute_idempotent_command(
                &owner_grant,
                "mk-pi",
                CommandPayload::SessionCreate(SessionCreateParams {
                    workspace_path: "D:/repo-b03".to_owned(),
                    harness_id: "pi".to_owned(),
                    title: None,
                    model: None,
                    permission_mode: None,
                    use_worktree: None,
                    base_branch: None,
                    new_branch: None,
                    session_options: std::collections::BTreeMap::new(),
                }),
            )
            .await
        {
            CommandOutcome::Ok {
                response: CommandResponse::SessionCreate(res),
            } => res.session_id,
            other => panic!("unexpected create pi: {other:?}"),
        };

        // 1. 只读/管理权限拦截且零 HarnessPort 调用。
        let valid_cmd = CommandPayload::SessionConfigUpdate(SessionConfigUpdateParams {
            session_id: codex_sid.clone(),
            model: Some("gpt-5.4-mini".to_owned()),
            permission_mode: Some("read-only".to_owned()),
            session_options: std::collections::BTreeMap::new(),
        });
        for (tag, grant) in [("adm", &admin_grant), ("not", &notifier_grant)] {
            assert!(matches!(
                app.execute_idempotent_command(grant, &format!("rbac-{tag}"), valid_cmd.clone())
                    .await,
                CommandOutcome::Err {
                    category: ContractErrorCategory::Unauthorized,
                    ..
                }
            ));
        }
        assert_eq!(state.start_calls.load(Ordering::SeqCst), 0);
        assert_eq!(state.set_config_calls.load(Ordering::SeqCst), 0);

        // 2. 空白/全空/空白字段/不存在会话/冷态越界均返回 InvalidRequest 且零子进程拉起。
        for (idx, bad) in [
            SessionConfigUpdateParams {
                session_id: "   ".to_owned(),
                model: Some("gpt-5.4".to_owned()),
                permission_mode: None,
                session_options: std::collections::BTreeMap::new(),
            },
            SessionConfigUpdateParams {
                session_id: codex_sid.clone(),
                model: None,
                permission_mode: None,
                session_options: std::collections::BTreeMap::new(),
            },
            SessionConfigUpdateParams {
                session_id: codex_sid.clone(),
                model: Some("  ".to_owned()),
                permission_mode: None,
                session_options: std::collections::BTreeMap::new(),
            },
            SessionConfigUpdateParams {
                session_id: "nonexistent-sid".to_owned(),
                model: Some("gpt-5.4".to_owned()),
                permission_mode: None,
                session_options: std::collections::BTreeMap::new(),
            },
            SessionConfigUpdateParams {
                session_id: codex_sid.clone(),
                model: Some("bad\nmodel".to_owned()),
                permission_mode: None,
                session_options: std::collections::BTreeMap::new(),
            },
            SessionConfigUpdateParams {
                session_id: codex_sid.clone(),
                model: None,
                permission_mode: Some("--yolo".to_owned()),
                session_options: std::collections::BTreeMap::new(),
            },
        ]
        .into_iter()
        .enumerate()
        {
            assert!(matches!(
                app.execute_idempotent_command(
                    &owner_grant,
                    &format!("bad-{idx}"),
                    CommandPayload::SessionConfigUpdate(bad),
                )
                .await,
                CommandOutcome::Err {
                    category: ContractErrorCategory::InvalidRequest,
                    ..
                }
            ));
        }
        assert_eq!(state.start_calls.load(Ordering::SeqCst), 0);

        // 3. Pi 声明空 permission_modes -> CapabilityUnsupported。
        assert!(matches!(
            app.execute_idempotent_command(
                &owner_grant,
                "pi-unsupported-mode",
                CommandPayload::SessionConfigUpdate(SessionConfigUpdateParams {
                    session_id: pi_sid.clone(),
                    model: None,
                    permission_mode: Some("read-only".to_owned()),
                    session_options: std::collections::BTreeMap::new(),
                }),
            )
            .await,
            CommandOutcome::Err {
                category: ContractErrorCategory::CapabilityUnsupported,
                ..
            }
        ));

        // 4. 归档会话拒绝修改（InvalidRequest）。
        assert!(matches!(
            app.execute_idempotent_command(
                &owner_grant,
                "arch-pi",
                CommandPayload::SessionArchive(SessionArchiveParams {
                    session_id: pi_sid.clone(),
                    archived: true,
                    cleanup_worktree: false,
                }),
            )
            .await,
            CommandOutcome::Ok { .. }
        ));
        assert!(matches!(
            app.execute_idempotent_command(
                &owner_grant,
                "upd-archived",
                CommandPayload::SessionConfigUpdate(SessionConfigUpdateParams {
                    session_id: pi_sid,
                    model: Some("claude-sonnet-4".to_owned()),
                    permission_mode: None,
                    session_options: std::collections::BTreeMap::new(),
                }),
            )
            .await,
            CommandOutcome::Err {
                category: ContractErrorCategory::InvalidRequest,
                ..
            }
        ));

        // 5. 先唤醒 codex_sid，验证 Persistent 幂等重放、同键异参冲突与跨客户端隔离。
        assert!(matches!(
            app.execute_idempotent_command(
                &owner_grant,
                "warm-prompt",
                CommandPayload::SessionPrompt(SessionPromptParams {
                    session_id: codex_sid.clone(),
                    text: "hello".to_owned(),
                    attachment_blob_ids: Vec::new(),
                    effort: None,
                    turn_options: std::collections::BTreeMap::new(),
                }),
            )
            .await,
            CommandOutcome::Ok { .. }
        ));
        let before_set = state.set_config_calls.load(Ordering::SeqCst);
        let first_upd = app
            .execute_idempotent_command(&owner_grant, "same-req-1", valid_cmd.clone())
            .await;
        let replay_upd = app
            .execute_idempotent_command(&owner_grant, "same-req-1", valid_cmd)
            .await;
        assert_eq!(first_upd, replay_upd);
        assert_eq!(
            state.set_config_calls.load(Ordering::SeqCst),
            before_set + 1
        );

        // 同键异参冲突。
        assert!(matches!(
            app.execute_idempotent_command(
                &owner_grant,
                "same-req-1",
                CommandPayload::SessionConfigUpdate(SessionConfigUpdateParams {
                    session_id: codex_sid.clone(),
                    model: Some("gpt-5.4".to_owned()),
                    permission_mode: None,
                    session_options: std::collections::BTreeMap::new(),
                }),
            )
            .await,
            CommandOutcome::Err {
                category: ContractErrorCategory::InvalidRequest,
                ..
            }
        ));

        // 不同 client_id（RemoteClient）使用相同 request_id 不冲突且成功执行。
        let remote_res = app
            .execute_idempotent_command(
                &remote_grant,
                "same-req-1",
                CommandPayload::SessionConfigUpdate(SessionConfigUpdateParams {
                    session_id: codex_sid,
                    model: Some("gpt-5.4".to_owned()),
                    permission_mode: Some("danger-full-access".to_owned()),
                    session_options: std::collections::BTreeMap::new(),
                }),
            )
            .await;
        match remote_res {
            CommandOutcome::Ok {
                response: CommandResponse::SessionConfigUpdate(summary),
            } => {
                let summary = app
                    .session_list(
                        remote_grant.read_token().unwrap(),
                        auriga_protocol::SessionListParams {
                            include_archived: true,
                        },
                    )
                    .await
                    .unwrap()
                    .sessions
                    .into_iter()
                    .find(|row| row.session_id == summary.session_id)
                    .unwrap();
                assert_eq!(summary.model.as_deref(), Some("gpt-5.4"));
                assert_eq!(
                    summary.permission_mode.as_deref(),
                    Some("danger-full-access")
                );
            }
            other => panic!("expected remote SessionConfigUpdate Ok, got {other:?}"),
        }
        assert_eq!(
            state.set_config_calls.load(Ordering::SeqCst),
            before_set + 2
        );

        app.shutdown_sessions().await;
    }

    #[tokio::test]
    #[allow(clippy::too_many_lines)]
    async fn sess_026_atomic_failure_idle_reclaim_persistence_sync_fail_and_no_unrequested_set() {
        let state = Arc::new(ConfigurableStubHarnessState::default());
        {
            let mut map = state.caps_by_harness.lock().expect("caps");
            map.insert("codex".to_owned(), codex_caps());
            map.insert(
                "acp-ro".to_owned(),
                HarnessCapabilities {
                    driver_track: DriverTrackWire::StandardAcp,
                    models: vec!["gemini-3.1-pro".to_owned()],
                    default_model: Some("gemini-3.1-pro".to_owned()),
                    permission_modes: Vec::new(),
                    ..HarnessCapabilities::default()
                },
            );
        }
        let store = Arc::new(InMemoryControlStore::default());
        let trust = Arc::new(TrustGate::new(
            0xB04,
            super::owner(),
            Box::new(super::FixedJwsVerifier),
        ));
        let mut cfg = AppConfig::new("cp-b04-tests");
        cfg.policy = SessionResourcePolicy {
            idle_reclaim_seconds: 1,
            max_queued_inputs_per_session: 3,
        };
        cfg.idle_reclaim_override = Some(std::time::Duration::from_millis(50));
        let app = Arc::new(ControlPlaneApp::new(
            cfg,
            Arc::clone(&trust),
            store,
            Arc::new(StubRecovery(super::fresh_session())),
            Arc::new(StubSink),
            Arc::new(ConfigurableStubHarnessPort {
                state: Arc::clone(&state),
            }),
        ));
        let owner_grant = trust
            .admit_local(
                &HelloFrame::current(ClientKind::LocalWorkbench),
                &LocalPeerEvidence::InProcessChannel,
            )
            .unwrap_or_else(|e| unreachable!("{e:?}"));
        let mut watch_rx = app.subscribe_watch_revisions();

        let codex_sid = match app
            .execute_idempotent_command(
                &owner_grant,
                "mk-s26",
                CommandPayload::SessionCreate(SessionCreateParams {
                    workspace_path: "D:/repo-s26".to_owned(),
                    harness_id: "codex".to_owned(),
                    title: None,
                    model: None,
                    permission_mode: None,
                    use_worktree: None,
                    base_branch: None,
                    new_branch: None,
                    session_options: std::collections::BTreeMap::new(),
                }),
            )
            .await
        {
            CommandOutcome::Ok {
                response: CommandResponse::SessionCreate(res),
            } => res.session_id,
            other => panic!("{other:?}"),
        };

        // 1. 活跃会话驱动失败 -> 零脏写。
        assert!(matches!(
            app.execute_idempotent_command(
                &owner_grant,
                "wake-1",
                CommandPayload::SessionPrompt(SessionPromptParams {
                    session_id: codex_sid.clone(),
                    text: "p1".to_owned(),
                    attachment_blob_ids: Vec::new(),
                    effort: None,
                    turn_options: std::collections::BTreeMap::new(),
                }),
            )
            .await,
            CommandOutcome::Ok { .. }
        ));
        *state.fail_set_config_with.lock().expect("lock") =
            Some(ContractErrorCategory::CapabilityUnsupported);
        assert!(matches!(
            app.execute_idempotent_command(
                &owner_grant,
                "fail-upd",
                CommandPayload::SessionConfigUpdate(SessionConfigUpdateParams {
                    session_id: codex_sid.clone(),
                    model: Some("gpt-5.4-mini".to_owned()),
                    permission_mode: Some("read-only".to_owned()),
                    session_options: std::collections::BTreeMap::new(),
                }),
            )
            .await,
            CommandOutcome::Err {
                category: ContractErrorCategory::CapabilityUnsupported,
                ..
            }
        ));
        let list_after_fail = match app
            .execute_idempotent_command(
                &owner_grant,
                "list-after-fail",
                CommandPayload::SessionList(SessionListParams {
                    include_archived: false,
                }),
            )
            .await
        {
            CommandOutcome::Ok {
                response: CommandResponse::SessionList(res),
            } => res.sessions,
            other => panic!("{other:?}"),
        };
        assert_eq!(list_after_fail[0].model.as_deref(), Some("gpt-5.4"));
        assert_eq!(
            list_after_fail[0].permission_mode.as_deref(),
            Some("workspace-write")
        );

        // 2. 恢复正常并成功切换 + WatchTopic::SessionsSummary 广播。
        *state.fail_set_config_with.lock().expect("lock") = None;
        let rev_before = *watch_rx.borrow_and_update();
        let ok_upd = app
            .execute_idempotent_command(
                &owner_grant,
                "ok-upd-1",
                CommandPayload::SessionConfigUpdate(SessionConfigUpdateParams {
                    session_id: codex_sid.clone(),
                    model: Some("gpt-5.4-mini".to_owned()),
                    permission_mode: Some("read-only".to_owned()),
                    session_options: std::collections::BTreeMap::new(),
                }),
            )
            .await;
        assert!(matches!(ok_upd, CommandOutcome::Ok { .. }));
        tokio::time::timeout(Duration::from_secs(2), watch_rx.changed())
            .await
            .expect("watch changed")
            .expect("watch open");
        assert!(*watch_rx.borrow_and_update() > rev_before);
        let WatchState::SessionsSummary(watched) = app
            .read_watch_snapshot(&owner_grant, WatchTopic::SessionsSummary)
            .await
            .expect("read watch")
        else {
            panic!("expected SessionsSummary");
        };
        assert_eq!(watched[0].model.as_deref(), Some("gpt-5.4-mini"));
        assert_eq!(watched[0].permission_mode.as_deref(), Some("read-only"));

        // 3. 真实空闲回收（TryIdleShutdown）触发卸载至 active_sessions == 0 后：
        //    (a) 热态已落定配置在卸载后不再生成 pending_override，直接 resume 时绝不二次下发 set_session_config，
        //        而是反向同步底层原生回传（"gpt-5.4" / "danger-full-access"）刷新展示；
        let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(3);
        while app.active_session_count().await > 0 {
            assert!(
                tokio::time::Instant::now() < deadline,
                "timed out waiting for idle_reclaim_override to unload active session"
            );
            tokio::time::sleep(std::time::Duration::from_millis(20)).await;
        }
        assert_eq!(app.active_session_count().await, 0);
        let list_unloaded = match app
            .execute_idempotent_command(
                &owner_grant,
                "list-unloaded",
                CommandPayload::SessionList(SessionListParams {
                    include_archived: false,
                }),
            )
            .await
        {
            CommandOutcome::Ok {
                response: CommandResponse::SessionList(res),
            } => res.sessions,
            other => panic!("{other:?}"),
        };
        assert_eq!(list_unloaded[0].model.as_deref(), Some("gpt-5.4-mini"));
        assert_eq!(
            list_unloaded[0].permission_mode.as_deref(),
            Some("read-only")
        );

        *state.opened_initial_model.lock().expect("m") = Some("gpt-5.4".to_owned());
        *state.opened_initial_mode.lock().expect("pm") = Some("danger-full-access".to_owned());
        state.applied_configs.lock().expect("app").clear();
        let set_calls_before_resume = state.set_config_calls.load(Ordering::SeqCst);
        assert!(matches!(
            app.execute_idempotent_command(
                &owner_grant,
                "prompt-resume-native",
                CommandPayload::SessionPrompt(SessionPromptParams {
                    session_id: codex_sid.clone(),
                    text: "resume-observe-native".to_owned(),
                    attachment_blob_ids: Vec::new(),
                    effort: None,
                    turn_options: std::collections::BTreeMap::new(),
                }),
            )
            .await,
            CommandOutcome::Ok { .. }
        ));
        assert_eq!(
            state.set_config_calls.load(Ordering::SeqCst),
            set_calls_before_resume
        );
        assert!(state.applied_configs.lock().expect("app").is_empty());
        let list_observed = match app
            .execute_idempotent_command(
                &owner_grant,
                "list-observed",
                CommandPayload::SessionList(SessionListParams {
                    include_archived: false,
                }),
            )
            .await
        {
            CommandOutcome::Ok {
                response: CommandResponse::SessionList(res),
            } => res.sessions,
            other => panic!("{other:?}"),
        };
        assert_eq!(list_observed[0].model.as_deref(), Some("gpt-5.4"));
        assert_eq!(
            list_observed[0].permission_mode.as_deref(),
            Some("danger-full-access")
        );

        //    (b) 卸载后在冷态显式下发 session_config_update，唤醒同步失败时原子回收句柄且不执行 prompt；
        app.unload_session(&codex_sid).await;
        assert!(matches!(
            app.execute_idempotent_command(
                &owner_grant,
                "cold-override-1",
                CommandPayload::SessionConfigUpdate(SessionConfigUpdateParams {
                    session_id: codex_sid.clone(),
                    model: Some("gpt-5.4-mini".to_owned()),
                    permission_mode: Some("read-only".to_owned()),
                    session_options: std::collections::BTreeMap::new(),
                }),
            )
            .await,
            CommandOutcome::Ok { .. }
        ));
        *state.fail_set_config_with.lock().expect("lock") =
            Some(ContractErrorCategory::CapabilityUnsupported);
        let prompts_before_sync_fail = state.prompt_calls.load(Ordering::SeqCst);
        let shutdowns_before_sync_fail = state.shutdown_calls.load(Ordering::SeqCst);
        assert!(matches!(
            app.execute_idempotent_command(
                &owner_grant,
                "prompt-sync-fail",
                CommandPayload::SessionPrompt(SessionPromptParams {
                    session_id: codex_sid.clone(),
                    text: "must-not-run".to_owned(),
                    attachment_blob_ids: Vec::new(),
                    effort: None,
                    turn_options: std::collections::BTreeMap::new(),
                }),
            )
            .await,
            CommandOutcome::Err {
                category: ContractErrorCategory::CapabilityUnsupported,
                ..
            }
        ));
        assert_eq!(
            state.prompt_calls.load(Ordering::SeqCst),
            prompts_before_sync_fail
        );
        assert!(state.shutdown_calls.load(Ordering::SeqCst) > shutdowns_before_sync_fail);

        // 恢复成功同步，验证冷态显式配置仅下发一次且保持不覆写。
        *state.fail_set_config_with.lock().expect("lock") = None;
        state.applied_configs.lock().expect("app").clear();
        assert!(matches!(
            app.execute_idempotent_command(
                &owner_grant,
                "prompt-sync-ok",
                CommandPayload::SessionPrompt(SessionPromptParams {
                    session_id: codex_sid.clone(),
                    text: "run-with-restored-cfg".to_owned(),
                    attachment_blob_ids: Vec::new(),
                    effort: None,
                    turn_options: std::collections::BTreeMap::new(),
                }),
            )
            .await,
            CommandOutcome::Ok { .. }
        ));
        assert_eq!(
            state.applied_configs.lock().expect("app").as_slice(),
            &[(
                Some("gpt-5.4-mini".to_owned()),
                Some("read-only".to_owned())
            )]
        );
        let list_resynced = match app
            .execute_idempotent_command(
                &owner_grant,
                "list-resynced",
                CommandPayload::SessionList(SessionListParams {
                    include_archived: false,
                }),
            )
            .await
        {
            CommandOutcome::Ok {
                response: CommandResponse::SessionList(res),
            } => res.sessions,
            other => panic!("{other:?}"),
        };
        assert_eq!(list_resynced[0].model.as_deref(), Some("gpt-5.4-mini"));
        assert_eq!(
            list_resynced[0].permission_mode.as_deref(),
            Some("read-only")
        );

        // 4. R2-001 边界：未主动切换过配置的 ACP 会话在 start_session 与卸载后 resume_session 返回只读 initial_*
        // （同时句柄 set_session_config 返回 CapabilityUnsupported）时，绝不误触发 set_session_config 且回合正常成功。
        let ro_sid = match app
            .execute_idempotent_command(
                &owner_grant,
                "mk-acp-ro",
                CommandPayload::SessionCreate(SessionCreateParams {
                    workspace_path: "D:/repo-s26".to_owned(),
                    harness_id: "acp-ro".to_owned(),
                    title: None,
                    model: None,
                    permission_mode: None,
                    use_worktree: None,
                    base_branch: None,
                    new_branch: None,
                    session_options: std::collections::BTreeMap::new(),
                }),
            )
            .await
        {
            CommandOutcome::Ok {
                response: CommandResponse::SessionCreate(res),
            } => res.session_id,
            other => panic!("{other:?}"),
        };
        *state.opened_initial_model.lock().expect("m") = Some("gemini-3.1-pro".to_owned());
        *state.opened_initial_mode.lock().expect("pm") = Some("readonly-ro".to_owned());
        *state.fail_set_config_with.lock().expect("lock") =
            Some(ContractErrorCategory::CapabilityUnsupported);
        let set_calls_before_ro = state.set_config_calls.load(Ordering::SeqCst);
        assert!(matches!(
            app.execute_idempotent_command(
                &owner_grant,
                "ro-prompt-1",
                CommandPayload::SessionPrompt(SessionPromptParams {
                    session_id: ro_sid.clone(),
                    text: "hi".to_owned(),
                    attachment_blob_ids: Vec::new(),
                    effort: None,
                    turn_options: std::collections::BTreeMap::new(),
                }),
            )
            .await,
            CommandOutcome::Ok { .. }
        ));
        app.unload_session(&ro_sid).await;
        assert!(matches!(
            app.execute_idempotent_command(
                &owner_grant,
                "ro-prompt-2",
                CommandPayload::SessionPrompt(SessionPromptParams {
                    session_id: ro_sid.clone(),
                    text: "hi-again".to_owned(),
                    attachment_blob_ids: Vec::new(),
                    effort: None,
                    turn_options: std::collections::BTreeMap::new(),
                }),
            )
            .await,
            CommandOutcome::Ok { .. }
        ));
        assert_eq!(
            state.set_config_calls.load(Ordering::SeqCst),
            set_calls_before_ro
        );
        let ro_list = match app
            .execute_idempotent_command(
                &owner_grant,
                "list-ro",
                CommandPayload::SessionList(SessionListParams {
                    include_archived: false,
                }),
            )
            .await
        {
            CommandOutcome::Ok {
                response: CommandResponse::SessionList(res),
            } => res.sessions,
            other => panic!("{other:?}"),
        };
        let ro_item = ro_list
            .iter()
            .find(|s| s.session_id == ro_sid)
            .expect("ro session summary");
        assert_eq!(ro_item.model.as_deref(), Some("gemini-3.1-pro"));
        assert_eq!(ro_item.permission_mode.as_deref(), Some("readonly-ro"));

        app.shutdown_sessions().await;
    }
}

mod b06_elicitation_tests {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::time::Duration;

    use auriga_protocol::{
        AttentionUrgency, ClientKind, CommandOutcome, CommandPayload, CommandResponse,
        ContractErrorCategory, DeltaMergeMode, ElicitationCardStatus, ElicitationDecisionInput,
        ElicitationOptionWire, ElicitationQuestionAnswerWire, ElicitationQuestionWire,
        ElicitationRespondParams, HelloFrame, SessionCancelParams, SessionCreateParams,
        SessionPromptParams, TimelineDelta, TimelineEventStamp, TimelineItemKind,
    };
    use tokio::sync::{Mutex, mpsc, oneshot};

    use crate::app::{AppConfig, ControlPlaneApp};
    use crate::domain::trust::{LocalPeerEvidence, PairedDevice, PairedDeviceKind, TrustGate};
    use crate::ports::control_store::{ControlStore, InMemoryControlStore};
    use crate::ports::harness::{
        BoxFuture, HarnessElicitationDecision, HarnessElicitationRequest, HarnessLaunchSpec,
        HarnessPort, HarnessSessionHandle, HarnessStreamEvent, OpenedHarnessSession,
    };
    use crate::ports::snapshot::{
        SnapshotRecoverySource, SnapshotRecoveryState, SnapshotWriteSink,
    };

    struct StubRecovery(SnapshotRecoveryState);

    impl SnapshotRecoverySource for StubRecovery {
        fn recovery_state(&self, _root_session_id: &str) -> SnapshotRecoveryState {
            self.0
        }
    }

    struct StubSnapshotSink;

    impl SnapshotWriteSink for StubSnapshotSink {
        fn mark_session_active(&self, _root_session_id: &str) {}

        fn append_delta(
            &self,
            _root_session_id: &str,
            _stamp: TimelineEventStamp,
            _merge_mode: DeltaMergeMode,
            _delta: TimelineDelta,
        ) {
        }

        fn flush_session_clean(&self, _root_session_id: &str) {}
    }

    struct ScriptedElicitationHandle {
        events_tx: Mutex<Option<mpsc::Sender<HarnessStreamEvent>>>,
    }

    impl HarnessSessionHandle for ScriptedElicitationHandle {
        fn prompt(
            &self,
            _text: &str,
            _attachment_blob_ids: &[String],
        ) -> BoxFuture<'_, Result<(), ContractErrorCategory>> {
            Box::pin(async { Ok(()) })
        }

        fn cancel(&self) -> BoxFuture<'_, Result<(), ContractErrorCategory>> {
            Box::pin(async { Ok(()) })
        }

        fn shutdown(&self) -> BoxFuture<'_, Result<(), ContractErrorCategory>> {
            Box::pin(async {
                let _ = self.events_tx.lock().await.take();
                Ok(())
            })
        }
    }

    struct ScriptedElicitationPort {
        tx_slot: Mutex<Option<mpsc::Sender<HarnessStreamEvent>>>,
        handle: Arc<ScriptedElicitationHandle>,
    }

    impl ScriptedElicitationPort {
        fn new() -> (Self, mpsc::Sender<HarnessStreamEvent>) {
            let (tx, _rx) = mpsc::channel(64);
            let handle = Arc::new(ScriptedElicitationHandle {
                events_tx: Mutex::new(None),
            });
            (
                Self {
                    tx_slot: Mutex::new(None),
                    handle,
                },
                tx,
            )
        }

        async fn take_or_channel(
            &self,
        ) -> (
            mpsc::Sender<HarnessStreamEvent>,
            mpsc::Receiver<HarnessStreamEvent>,
        ) {
            let (tx, rx) = mpsc::channel(64);
            *self.tx_slot.lock().await = Some(tx.clone());
            *self.handle.events_tx.lock().await = Some(tx.clone());
            (tx, rx)
        }

        async fn sender(&self) -> mpsc::Sender<HarnessStreamEvent> {
            self.tx_slot
                .lock()
                .await
                .clone()
                .expect("harness channel opened")
        }
    }

    impl HarnessPort for ScriptedElicitationPort {
        fn start_session(
            &self,
            _spec: HarnessLaunchSpec,
        ) -> BoxFuture<'_, Result<OpenedHarnessSession, ContractErrorCategory>> {
            Box::pin(async move {
                let (_tx, rx) = self.take_or_channel().await;
                Ok(OpenedHarnessSession {
                    native_session_id: Some("nat-b06".to_owned()),
                    handle: Arc::clone(&self.handle) as Arc<dyn HarnessSessionHandle>,
                    events: rx,
                    session_capabilities: None,
                    initial_model: None,
                    initial_permission_mode: None,
                    initial_session_options: std::collections::BTreeMap::new(),
                })
            })
        }

        fn resume_session(
            &self,
            _spec: HarnessLaunchSpec,
            native_session_id: String,
        ) -> BoxFuture<'_, Result<OpenedHarnessSession, ContractErrorCategory>> {
            Box::pin(async move {
                let (_tx, rx) = self.take_or_channel().await;
                Ok(OpenedHarnessSession {
                    native_session_id: Some(native_session_id),
                    handle: Arc::clone(&self.handle) as Arc<dyn HarnessSessionHandle>,
                    events: rx,
                    session_capabilities: None,
                    initial_model: None,
                    initial_permission_mode: None,
                    initial_session_options: std::collections::BTreeMap::new(),
                })
            })
        }
    }

    fn make_questions() -> Vec<ElicitationQuestionWire> {
        vec![
            ElicitationQuestionWire {
                id: "q1".to_owned(),
                short_stem: Some("策略".to_owned()),
                prompt: "选择执行策略".to_owned(),
                multi_select: false,
                options: vec![
                    ElicitationOptionWire {
                        id: "fast".to_owned(),
                        label: "快速".to_owned(),
                        description: None,
                        recommended: true,
                    },
                    ElicitationOptionWire {
                        id: "safe".to_owned(),
                        label: "稳妥".to_owned(),
                        description: None,
                        recommended: false,
                    },
                ],
            },
            ElicitationQuestionWire {
                id: "q2".to_owned(),
                short_stem: Some("范围".to_owned()),
                prompt: "选择目标组件".to_owned(),
                multi_select: true,
                options: vec![
                    ElicitationOptionWire {
                        id: "api".to_owned(),
                        label: "API".to_owned(),
                        description: None,
                        recommended: false,
                    },
                    ElicitationOptionWire {
                        id: "cli".to_owned(),
                        label: "CLI".to_owned(),
                        description: None,
                        recommended: false,
                    },
                ],
            },
        ]
    }

    #[tokio::test]
    #[allow(clippy::too_many_lines)]
    async fn b06_single_barrier_concurrent_race_idempotency_and_attention_lifecycle() {
        let store = Arc::new(InMemoryControlStore::default());
        let trust = Arc::new(TrustGate::new(
            0xB6,
            super::owner(),
            Box::new(super::FixedJwsVerifier),
        ));
        let (port, _) = ScriptedElicitationPort::new();
        let port = Arc::new(port);
        let app = Arc::new(ControlPlaneApp::new(
            AppConfig::new("cp-b06-unit"),
            Arc::clone(&trust),
            Arc::clone(&store) as Arc<dyn ControlStore>,
            Arc::new(StubRecovery(super::fresh_session())),
            Arc::new(StubSnapshotSink),
            Arc::clone(&port) as Arc<dyn HarnessPort>,
        ));

        let owner_grant = trust
            .admit_local(
                &HelloFrame::current(ClientKind::LocalWorkbench),
                &LocalPeerEvidence::InProcessChannel,
            )
            .unwrap_or_else(|e| unreachable!("{e:?}"));
        let admin_tok = owner_grant.admin_token().unwrap_or_else(|| unreachable!());
        trust
            .approve_pairing(
                admin_tok,
                PairedDevice {
                    device_id: "dev-remote-b06".to_owned(),
                    kind: PairedDeviceKind::Client,
                    public_key: vec![7, 8, 9],
                },
            )
            .unwrap_or_else(|e| unreachable!("{e:?}"));
        let remote_grant = trust
            .admit_remote(
                &HelloFrame::current(ClientKind::RemoteSessionClient),
                &super::assertion("dev-remote-b06", "valid-jws"),
            )
            .unwrap_or_else(|e| unreachable!("{e:?}"));

        let CommandOutcome::Ok {
            response: CommandResponse::SessionCreate(created),
        } = app
            .execute_idempotent_command(
                &owner_grant,
                "b06-create",
                CommandPayload::SessionCreate(SessionCreateParams {
                    workspace_path: "/tmp/ws-b06".to_owned(),
                    harness_id: "codex".to_owned(),
                    title: None,
                    model: None,
                    permission_mode: None,
                    use_worktree: None,
                    base_branch: None,
                    new_branch: None,
                    session_options: std::collections::BTreeMap::new(),
                }),
            )
            .await
        else {
            panic!("create session");
        };
        let sid = created.session_id;
        let mut sub = app
            .subscribe_cursor_stream(owner_grant.read_token().expect("read"), sid.clone(), None)
            .await
            .expect("subscribe");

        assert!(matches!(
            app.execute_idempotent_command(
                &owner_grant,
                "b06-prompt",
                CommandPayload::SessionPrompt(SessionPromptParams {
                    session_id: sid.clone(),
                    text: "请提问".to_owned(),
                    attachment_blob_ids: Vec::new(),
                    effort: None,
                    turn_options: std::collections::BTreeMap::new(),
                }),
            )
            .await,
            CommandOutcome::Ok { .. }
        ));

        let ev_tx = port.sender().await;
        let (_snap, mut attn_rx) = app.attention_tracker().subscribe_with_snapshot();

        // 1. 注入待决多题提问，验证 Pending 卡片广播及 AttentionTracker 联动
        let (resp_tx, resp_rx) = oneshot::channel();
        let (commit_tx, commit_rx) = oneshot::channel();
        let write_count = Arc::new(AtomicUsize::new(0));
        let write_count_bg = Arc::clone(&write_count);
        tokio::spawn(async move {
            if resp_rx.await.is_ok() {
                write_count_bg.fetch_add(1, Ordering::SeqCst);
                let _ = commit_tx.send(true);
            }
        });
        ev_tx
            .send(HarnessStreamEvent::ElicitationRequested(
                HarnessElicitationRequest {
                    elicitation_id: "el-race-1".to_owned(),
                    subagent_session_id: None,
                    questions: make_questions(),
                    allow_custom_input: true,
                    url_auth: None,
                    responder: resp_tx,
                    response_committed: commit_rx,
                },
            ))
            .await
            .expect("send elicitation");

        let attn_alert = tokio::time::timeout(Duration::from_secs(2), attn_rx.recv())
            .await
            .expect("alert wait")
            .expect("alert");
        assert_eq!(attn_alert.urgency, AttentionUrgency::Alert);
        assert_eq!(attn_alert.snapshot.total_count, 1);
        assert_eq!(attn_alert.snapshot.plaintext.pending_approval_count, 0);

        // 读取 Pending delta
        let pending_frame = loop {
            match tokio::time::timeout(Duration::from_secs(2), sub.events.recv())
                .await
                .expect("stream wait")
                .expect("frame")
            {
                crate::domain::session_hub::SessionStreamEvent::Delta(frame)
                    if frame.delta.kind == TimelineItemKind::ElicitationCard =>
                {
                    break frame;
                }
                _ => {}
            }
        };
        assert_eq!(
            pending_frame
                .delta
                .elicitation_card
                .as_ref()
                .map(|c| c.status),
            Some(ElicitationCardStatus::Pending)
        );

        // 2. 非法提交不消费待决提问
        let bad = app
            .execute_idempotent_command(
                &owner_grant,
                "b06-bad-missing-q2",
                CommandPayload::ElicitationRespond(ElicitationRespondParams {
                    session_id: sid.clone(),
                    elicitation_id: "el-race-1".to_owned(),
                    decision: ElicitationDecisionInput::Submit {
                        answers: vec![ElicitationQuestionAnswerWire {
                            question_id: "q1".to_owned(),
                            selected_option_ids: vec!["fast".to_owned()],
                        }],
                        custom_note: None,
                    },
                }),
            )
            .await;
        assert!(matches!(
            bad,
            CommandOutcome::Err {
                category: ContractErrorCategory::InvalidRequest,
                ..
            }
        ));

        // 3. 多端并发抢答：LocalOwner 与 RemoteClient 并发提交，仅一方胜出
        let win_cmd = CommandPayload::ElicitationRespond(ElicitationRespondParams {
            session_id: sid.clone(),
            elicitation_id: "el-race-1".to_owned(),
            decision: ElicitationDecisionInput::Submit {
                answers: vec![
                    ElicitationQuestionAnswerWire {
                        question_id: "q1".to_owned(),
                        selected_option_ids: vec!["fast".to_owned()],
                    },
                    ElicitationQuestionAnswerWire {
                        question_id: "q2".to_owned(),
                        selected_option_ids: vec!["api".to_owned(), "cli".to_owned()],
                    },
                ],
                custom_note: Some("  优先保持兼容  ".to_owned()),
            },
        });
        let lose_cmd = CommandPayload::ElicitationRespond(ElicitationRespondParams {
            session_id: sid.clone(),
            elicitation_id: "el-race-1".to_owned(),
            decision: ElicitationDecisionInput::Cancelled,
        });
        let (r1, r2) = tokio::join!(
            app.execute_idempotent_command(&owner_grant, "b06-race-owner", win_cmd.clone()),
            app.execute_idempotent_command(&remote_grant, "b06-race-remote", lose_cmd),
        );
        let ok_count = [&r1, &r2]
            .iter()
            .filter(|r| matches!(r, CommandOutcome::Ok { .. }))
            .count();
        let conflict_count = [&r1, &r2]
            .iter()
            .filter(|r| {
                matches!(
                    r,
                    CommandOutcome::Err {
                        category: ContractErrorCategory::InvalidRequest,
                        ..
                    }
                )
            })
            .count();
        assert_eq!(ok_count, 1);
        assert_eq!(conflict_count, 1);
        assert_eq!(write_count.load(Ordering::SeqCst), 1);

        // 胜出方同键重放命中 Persistent 幂等，同键异参返回冲突
        let replay = app
            .execute_idempotent_command(&owner_grant, "b06-race-owner", win_cmd)
            .await;
        assert_eq!(replay, r1);
        let conflict_replay = app
            .execute_idempotent_command(
                &owner_grant,
                "b06-race-owner",
                CommandPayload::ElicitationRespond(ElicitationRespondParams {
                    session_id: sid.clone(),
                    elicitation_id: "el-race-1".to_owned(),
                    decision: ElicitationDecisionInput::Cancelled,
                }),
            )
            .await;
        assert!(matches!(
            conflict_replay,
            CommandOutcome::Err {
                category: ContractErrorCategory::InvalidRequest,
                ..
            }
        ));

        let attn_silent = tokio::time::timeout(Duration::from_secs(2), attn_rx.recv())
            .await
            .expect("silent wait")
            .expect("silent");
        assert_eq!(attn_silent.urgency, AttentionUrgency::Silent);
        assert_eq!(attn_silent.snapshot.total_count, 0);

        // 4. 子回合结束仅关闭子会话提问，不影响根提问；session_cancel 关闭根提问；Failed 零虚假 Silent
        let (r_tx_root, _r_rx_root) = oneshot::channel();
        let (_c_tx_root, c_rx_root) = oneshot::channel();
        let (sub_req_tx, sub_req_rx) = oneshot::channel();
        let (_sub_commit_tx, sub_commit_rx) = oneshot::channel();
        ev_tx
            .send(HarnessStreamEvent::ElicitationRequested(
                HarnessElicitationRequest {
                    elicitation_id: "el-root-keep".to_owned(),
                    subagent_session_id: None,
                    questions: make_questions(),
                    allow_custom_input: false,
                    url_auth: None,
                    responder: r_tx_root,
                    response_committed: c_rx_root,
                },
            ))
            .await
            .expect("send root");
        ev_tx
            .send(HarnessStreamEvent::ElicitationRequested(
                HarnessElicitationRequest {
                    elicitation_id: "el-sub-close".to_owned(),
                    subagent_session_id: Some("sub-1".to_owned()),
                    questions: make_questions(),
                    allow_custom_input: false,
                    url_auth: None,
                    responder: sub_req_tx,
                    response_committed: sub_commit_rx,
                },
            ))
            .await
            .expect("send sub");
        ev_tx
            .send(HarnessStreamEvent::SubagentTurnFinished {
                subagent_session_id: "sub-1".to_owned(),
                stop_reason: "end_turn".to_owned(),
            })
            .await
            .expect("sub finished");
        assert_eq!(
            tokio::time::timeout(Duration::from_secs(2), sub_req_rx)
                .await
                .expect("sub cancelled wait")
                .expect("sub cancelled"),
            HarnessElicitationDecision::Cancelled
        );

        // session_cancel 关闭仍在途的 el-root-keep
        assert!(matches!(
            app.execute_idempotent_command(
                &owner_grant,
                "b06-cancel-root",
                CommandPayload::SessionCancel(SessionCancelParams {
                    session_id: sid.clone(),
                }),
            )
            .await,
            CommandOutcome::Ok { .. }
        ));
        while attn_rx.try_recv().is_ok() {}

        // Failed 原子清除待决提问并标为失败，零虚假 Silent 闪烁
        let (fail_req_tx, fail_req_rx) = oneshot::channel();
        let (_fail_commit_tx, fail_commit_rx) = oneshot::channel();
        ev_tx
            .send(HarnessStreamEvent::ElicitationRequested(
                HarnessElicitationRequest {
                    elicitation_id: "el-fail-1".to_owned(),
                    subagent_session_id: None,
                    questions: make_questions(),
                    allow_custom_input: false,
                    url_auth: None,
                    responder: fail_req_tx,
                    response_committed: fail_commit_rx,
                },
            ))
            .await
            .expect("send fail");
        let a1 = tokio::time::timeout(Duration::from_secs(2), attn_rx.recv())
            .await
            .expect("alert fail-pre")
            .expect("alert");
        assert_eq!(a1.urgency, AttentionUrgency::Alert);
        ev_tx
            .send(HarnessStreamEvent::Failed {
                category: ContractErrorCategory::InternalUnavailable,
                message: "mock fail".to_owned(),
            })
            .await
            .expect("send failed");
        assert_eq!(
            tokio::time::timeout(Duration::from_secs(2), fail_req_rx)
                .await
                .expect("fail cancel")
                .expect("cancelled"),
            HarnessElicitationDecision::Cancelled
        );
        let a2 = tokio::time::timeout(Duration::from_secs(2), attn_rx.recv())
            .await
            .expect("alert failed")
            .expect("alert");
        assert_eq!(a2.urgency, AttentionUrgency::Alert);
        assert_eq!(a2.snapshot.plaintext.failed_run_count, 1);
        assert_eq!(a2.snapshot.total_count, 1);

        // response_committed == false 降级冻结为 Cancelled 并返回 InvalidRequest
        let (nocommit_req_tx, nocommit_req_rx) = oneshot::channel();
        let (nocommit_commit_tx, nocommit_commit_rx) = oneshot::channel();
        tokio::spawn(async move {
            if nocommit_req_rx.await.is_ok() {
                let _ = nocommit_commit_tx.send(false);
            }
        });
        assert!(matches!(
            app.execute_idempotent_command(
                &owner_grant,
                "b06-prompt-2",
                CommandPayload::SessionPrompt(SessionPromptParams {
                    session_id: sid.clone(),
                    text: "第二轮".to_owned(),
                    attachment_blob_ids: Vec::new(),
                    effort: None,
                    turn_options: std::collections::BTreeMap::new(),
                }),
            )
            .await,
            CommandOutcome::Ok { .. }
        ));
        let ev_tx2 = port.sender().await;
        ev_tx2
            .send(HarnessStreamEvent::ElicitationRequested(
                HarnessElicitationRequest {
                    elicitation_id: "el-nocommit".to_owned(),
                    subagent_session_id: None,
                    questions: make_questions(),
                    allow_custom_input: false,
                    url_auth: None,
                    responder: nocommit_req_tx,
                    response_committed: nocommit_commit_rx,
                },
            ))
            .await
            .expect("send nocommit");
        // 等待事件入 actor
        loop {
            match tokio::time::timeout(Duration::from_secs(2), sub.events.recv())
                .await
                .expect("wait nocommit delta")
                .expect("delta")
            {
                crate::domain::session_hub::SessionStreamEvent::Delta(f)
                    if f.delta
                        .elicitation_card
                        .as_ref()
                        .is_some_and(|c| c.elicitation_id == "el-nocommit") =>
                {
                    break;
                }
                _ => {}
            }
        }
        let nocommit_res = app
            .execute_idempotent_command(
                &owner_grant,
                "b06-nocommit-respond",
                CommandPayload::ElicitationRespond(ElicitationRespondParams {
                    session_id: sid.clone(),
                    elicitation_id: "el-nocommit".to_owned(),
                    decision: ElicitationDecisionInput::Submit {
                        answers: vec![
                            ElicitationQuestionAnswerWire {
                                question_id: "q1".to_owned(),
                                selected_option_ids: vec!["fast".to_owned()],
                            },
                            ElicitationQuestionAnswerWire {
                                question_id: "q2".to_owned(),
                                selected_option_ids: vec!["api".to_owned()],
                            },
                        ],
                        custom_note: None,
                    },
                }),
            )
            .await;
        assert!(matches!(
            nocommit_res,
            CommandOutcome::Err {
                category: ContractErrorCategory::InvalidRequest,
                ..
            }
        ));
        let frozen_cancel = loop {
            match tokio::time::timeout(Duration::from_secs(2), sub.events.recv())
                .await
                .expect("wait frozen cancel")
                .expect("delta")
            {
                crate::domain::session_hub::SessionStreamEvent::Delta(f)
                    if f.delta.elicitation_card.as_ref().is_some_and(|c| {
                        c.elicitation_id == "el-nocommit"
                            && c.status == ElicitationCardStatus::Cancelled
                    }) =>
                {
                    break f;
                }
                _ => {}
            }
        };
        assert!(frozen_cancel.delta.is_complete);
        assert_eq!(
            frozen_cancel
                .delta
                .elicitation_card
                .as_ref()
                .and_then(|c| c.submitted_answer.as_ref()),
            None
        );

        app.shutdown_sessions().await;
    }
}

mod b07_workspace_fs_tests {
    use std::sync::{Arc, Mutex};

    use auriga_protocol::{
        ClientKind, CommandOutcome, CommandPayload, CommandResponse, ContractErrorCategory,
        DeltaMergeMode, HarnessCapabilities, HarnessRuntimeConfigItem, HelloFrame,
        HostCreateDirectoryParams, HostCreateDirectoryResult, HostDirectoryEntryWire,
        HostListDirectoriesParams, HostListDirectoriesResult, TimelineDelta, TimelineEventStamp,
        WorkspaceFileChangeKind, WorkspaceFileEntryWire, WorkspaceFilesListParams,
        WorkspaceFilesListResult, WorkspaceReadFileParams, WorkspaceReadFileResult,
    };

    use crate::app::{AppConfig, ControlPlaneApp};
    use crate::domain::ops::{CommandDurability, command_durability};
    use crate::domain::trust::{LocalPeerEvidence, PairedDevice, PairedDeviceKind, TrustGate};
    use crate::ports::control_store::{
        ControlStore, InMemoryControlStore, SessionRecord, WorkspaceRecord,
    };
    use crate::ports::harness::{BoxFuture, HarnessLaunchSpec, HarnessPort, OpenedHarnessSession};
    use crate::ports::snapshot::{
        SnapshotRecoverySource, SnapshotRecoveryState, SnapshotWriteSink,
    };
    use crate::ports::workspace::{
        HostCreateDirectoryError, HostDirectoriesListRequest, HostDirectoryCreateRequest,
        WorkspaceFilesListRequest, WorkspaceFsPort, WorkspaceReadFileRequest,
    };

    struct StubRecovery;

    impl SnapshotRecoverySource for StubRecovery {
        fn recovery_state(&self, _root_session_id: &str) -> SnapshotRecoveryState {
            super::fresh_session()
        }
    }

    struct StubSnapshotSink;

    impl SnapshotWriteSink for StubSnapshotSink {
        fn mark_session_active(&self, _root_session_id: &str) {}

        fn append_delta(
            &self,
            _root_session_id: &str,
            _stamp: TimelineEventStamp,
            _merge_mode: DeltaMergeMode,
            _delta: TimelineDelta,
        ) {
        }

        fn flush_session_clean(&self, _root_session_id: &str) {}
    }

    struct StubHarnessPort;

    impl HarnessPort for StubHarnessPort {
        fn start_session(
            &self,
            _spec: HarnessLaunchSpec,
        ) -> BoxFuture<'_, Result<OpenedHarnessSession, ContractErrorCategory>> {
            Box::pin(async { Err(ContractErrorCategory::CapabilityUnsupported) })
        }

        fn resume_session(
            &self,
            _spec: HarnessLaunchSpec,
            _native_session_id: String,
        ) -> BoxFuture<'_, Result<OpenedHarnessSession, ContractErrorCategory>> {
            Box::pin(async { Err(ContractErrorCategory::CapabilityUnsupported) })
        }

        fn capabilities(&self, _harness_id: &str) -> BoxFuture<'_, HarnessCapabilities> {
            Box::pin(async { HarnessCapabilities::default() })
        }

        fn list_harness_configs(
            &self,
        ) -> BoxFuture<'_, Result<Vec<HarnessRuntimeConfigItem>, ContractErrorCategory>> {
            Box::pin(async { Ok(Vec::new()) })
        }
    }

    #[derive(Default)]
    struct RecordingWorkspaceFsPort {
        list_calls: Mutex<Vec<WorkspaceFilesListRequest>>,
        read_calls: Mutex<Vec<WorkspaceReadFileRequest>>,
        listed_dirs: Mutex<Vec<HostDirectoriesListRequest>>,
        created_dirs: Mutex<Vec<HostDirectoryCreateRequest>>,
        create_dir_error: Mutex<Option<HostCreateDirectoryError>>,
    }

    impl WorkspaceFsPort for RecordingWorkspaceFsPort {
        fn list_files(
            &self,
            req: &WorkspaceFilesListRequest,
        ) -> Result<WorkspaceFilesListResult, ContractErrorCategory> {
            self.list_calls
                .lock()
                .map_err(|_| ContractErrorCategory::InternalUnavailable)?
                .push(req.clone());
            Ok(WorkspaceFilesListResult {
                changes_available: None,
                session_id: req.session_id.clone(),
                files: vec![WorkspaceFileEntryWire {
                    path: "src/lib.rs".to_owned(),
                    change_kind: Some(WorkspaceFileChangeKind::Modified),
                    additions: Some(2),
                    deletions: Some(1),
                }],
                truncated: false,
                total_count: Some(1),
            })
        }

        fn read_file(
            &self,
            req: &WorkspaceReadFileRequest,
        ) -> Result<WorkspaceReadFileResult, ContractErrorCategory> {
            self.read_calls
                .lock()
                .map_err(|_| ContractErrorCategory::InternalUnavailable)?
                .push(req.clone());
            Ok(WorkspaceReadFileResult {
                session_id: req.session_id.clone(),
                path: req.path.clone(),
                content: Some("fn main() {}\n".to_owned()),
                base_content: None,
                content_blob_id: None,
                base_content_blob_id: None,
                is_binary: false,
                exceeds_size_limit: false,
                byte_len: 13,
                base_byte_len: None,
            })
        }

        fn list_directories(
            &self,
            req: &HostDirectoriesListRequest,
        ) -> Result<HostListDirectoriesResult, ContractErrorCategory> {
            self.listed_dirs
                .lock()
                .map_err(|_| ContractErrorCategory::InternalUnavailable)?
                .push(req.clone());
            let current = req
                .path
                .clone()
                .filter(|p| !p.trim().is_empty())
                .unwrap_or_else(|| "/home/tester".to_owned());
            Ok(HostListDirectoriesResult {
                current_path: current.clone(),
                parent_path: Some("/home".to_owned()),
                home_path: Some("/home/tester".to_owned()),
                roots: vec!["/".to_owned()],
                entries: vec![HostDirectoryEntryWire {
                    name: "Auriga".to_owned(),
                    path: format!("{current}/Auriga"),
                    is_git_repo: true,
                }],
                truncated: false,
            })
        }

        fn create_directory(
            &self,
            req: &HostDirectoryCreateRequest,
        ) -> Result<HostCreateDirectoryResult, HostCreateDirectoryError> {
            self.created_dirs
                .lock()
                .map_err(|_| HostCreateDirectoryError::Unavailable)?
                .push(req.clone());
            if let Some(err) = self
                .create_dir_error
                .lock()
                .map_err(|_| HostCreateDirectoryError::Unavailable)?
                .as_ref()
                .copied()
            {
                return Err(err);
            }
            let parent = req.parent_path.trim_end_matches('/');
            Ok(HostCreateDirectoryResult {
                path: format!("{parent}/{}", req.name),
                name: req.name.clone(),
                parent_path: req.parent_path.clone(),
            })
        }
    }

    #[test]
    fn workspace_fs_port_requests_redact_sensitive_paths_in_debug() {
        let list_req = WorkspaceFilesListRequest {
            session_id: "sess-red".to_owned(),
            canonical_workspace_path: "/secret/workspace/root_b07".to_owned(),
            changed_only: true,
            path_prefix: Some("secret_prefix/inner".to_owned()),
        };
        let list_dbg = format!("{list_req:?}");
        assert!(!list_dbg.contains("root_b07"));
        assert!(!list_dbg.contains("secret_prefix"));
        assert!(list_dbg.contains("[REDACTED]"));

        let read_req = WorkspaceReadFileRequest {
            session_id: "sess-red".to_owned(),
            canonical_workspace_path: "/secret/workspace/root_b07".to_owned(),
            path: "secret_dir/top_secret.rs".to_owned(),
            include_base: true,
        };
        let read_dbg = format!("{read_req:?}");
        assert!(!read_dbg.contains("root_b07"));
        assert!(!read_dbg.contains("top_secret.rs"));
        assert!(read_dbg.contains("[REDACTED]"));

        let dir_req = HostDirectoriesListRequest {
            path: Some("/home/secret_dir_SENTINEL".to_owned()),
        };
        let dir_dbg = format!("{dir_req:?}");
        assert!(!dir_dbg.contains("secret_dir_SENTINEL"));
        assert!(dir_dbg.contains("[REDACTED]"));

        let create_req = HostDirectoryCreateRequest {
            parent_path: "/home/secret_parent_SENTINEL".to_owned(),
            name: "secret_child_SENTINEL".to_owned(),
        };
        let create_dbg = format!("{create_req:?}");
        assert!(!create_dbg.contains("secret_parent_SENTINEL"));
        assert!(!create_dbg.contains("secret_child_SENTINEL"));
        assert!(create_dbg.contains("[REDACTED]"));
    }

    #[tokio::test]
    #[allow(clippy::too_many_lines)]
    async fn b07_control_plane_delegates_trusted_workspace_path_guards_and_auth() {
        let store = Arc::new(InMemoryControlStore::default());
        store
            .register_workspace(WorkspaceRecord {
                workspace_id: "ws-b07".to_owned(),
                canonical_path: "/trusted/workspace/b07-alpha".to_owned(),
                display_name: "b07-alpha".to_owned(),
                created_at_ms: 1_700_000_000_000,
            })
            .unwrap_or_else(|e| unreachable!("{e:?}"));
        store
            .create_session(SessionRecord {
                session_id: "sess-b07".to_owned(),
                workspace_id: "ws-b07".to_owned(),
                harness_id: "codex".to_owned(),
                native_session_id: None,
                title: None,
                archived: false,
                git_branch: None,
                is_worktree: false,
                worktree_path: None,
                worktree_cleaned: false,
                created_at_ms: 1_700_000_000_000,
                updated_at_ms: 1_700_000_000_000,
            })
            .unwrap_or_else(|e| unreachable!("{e:?}"));

        let port = Arc::new(RecordingWorkspaceFsPort::default());
        let trust = Arc::new(TrustGate::new(
            0xB7,
            super::owner(),
            Box::new(super::FixedJwsVerifier),
        ));
        let app = Arc::new(
            ControlPlaneApp::new(
                AppConfig::new("cp-b07"),
                Arc::clone(&trust),
                Arc::clone(&store) as Arc<dyn ControlStore>,
                Arc::new(StubRecovery),
                Arc::new(StubSnapshotSink),
                Arc::new(StubHarnessPort),
            )
            .with_workspace_fs(Arc::clone(&port) as Arc<dyn WorkspaceFsPort>),
        );

        let owner_grant = trust
            .admit_local(
                &HelloFrame::current(ClientKind::LocalWorkbench),
                &LocalPeerEvidence::InProcessChannel,
            )
            .unwrap_or_else(|e| unreachable!("{e:?}"));
        let admin_grant = trust
            .admit_local(
                &HelloFrame::current(ClientKind::LocalAdminCli),
                &LocalPeerEvidence::OsPeerCredential(super::owner()),
            )
            .unwrap_or_else(|e| unreachable!("{e:?}"));
        let admin_tok = owner_grant.admin_token().unwrap_or_else(|| unreachable!());
        trust
            .approve_pairing(
                admin_tok,
                PairedDevice {
                    device_id: "dev-client-b07".to_owned(),
                    kind: PairedDeviceKind::Client,
                    public_key: vec![1, 2, 3],
                },
            )
            .unwrap_or_else(|e| unreachable!("{e:?}"));
        trust
            .approve_pairing(
                admin_tok,
                PairedDevice {
                    device_id: "dev-notifier-b07".to_owned(),
                    kind: PairedDeviceKind::Notifier {
                        notifier_scope_id: 3,
                    },
                    public_key: vec![4, 5, 6],
                },
            )
            .unwrap_or_else(|e| unreachable!("{e:?}"));
        let remote_client_grant = trust
            .admit_remote(
                &HelloFrame::current(ClientKind::RemoteSessionClient),
                &super::assertion("dev-client-b07", "valid-jws"),
            )
            .unwrap_or_else(|e| unreachable!("{e:?}"));
        let remote_notifier_grant = trust
            .admit_remote(
                &HelloFrame::current(ClientKind::RemoteNotifierRelay),
                &super::assertion("dev-notifier-b07", "valid-jws"),
            )
            .unwrap_or_else(|e| unreachable!("{e:?}"));

        let cmd_list = CommandPayload::WorkspaceFilesList(WorkspaceFilesListParams {
            session_id: "sess-b07".to_owned(),
            changed_only: true,
            path_prefix: Some("src".to_owned()),
        });
        let cmd_read = CommandPayload::WorkspaceReadFile(WorkspaceReadFileParams {
            session_id: "sess-b07".to_owned(),
            path: "src/lib.rs".to_owned(),
            include_base: true,
        });
        assert_eq!(command_durability(&cmd_list), CommandDurability::Ephemeral);
        assert_eq!(command_durability(&cmd_read), CommandDurability::Ephemeral);

        for (tag, grant) in [("owner", &owner_grant), ("remote", &remote_client_grant)] {
            match app
                .execute_idempotent_command(grant, &format!("b07-{tag}-list"), cmd_list.clone())
                .await
            {
                CommandOutcome::Ok {
                    response: CommandResponse::WorkspaceFilesList(res),
                } => {
                    assert_eq!(res.session_id, "sess-b07");
                    assert_eq!(res.files.len(), 1);
                }
                other => panic!("{tag} list 失败：{other:?}"),
            }
            match app
                .execute_idempotent_command(grant, &format!("b07-{tag}-read"), cmd_read.clone())
                .await
            {
                CommandOutcome::Ok {
                    response: CommandResponse::WorkspaceReadFile(res),
                } => {
                    assert_eq!(res.session_id, "sess-b07");
                    assert_eq!(res.path, "src/lib.rs");
                }
                other => panic!("{tag} read 失败：{other:?}"),
            }
        }

        for (tag, grant) in [
            ("admin", &admin_grant),
            ("notifier", &remote_notifier_grant),
        ] {
            for (kind, cmd) in [("list", cmd_list.clone()), ("read", cmd_read.clone())] {
                let outcome = app
                    .execute_idempotent_command(grant, &format!("b07-{tag}-{kind}"), cmd)
                    .await;
                assert!(matches!(
                    outcome,
                    CommandOutcome::Err {
                        category: ContractErrorCategory::Unauthorized,
                        ..
                    }
                ));
            }
        }

        let before_list = port.list_calls.lock().map_or(0, |g| g.len());
        let before_read = port.read_calls.lock().map_or(0, |g| g.len());
        assert_eq!(before_list, 2);
        assert_eq!(before_read, 2);

        for bad_sid in ["  ", "sess-nonexistent"] {
            let list_out = app
                .execute_idempotent_command(
                    &owner_grant,
                    &format!("b07-bad-list-{bad_sid}"),
                    CommandPayload::WorkspaceFilesList(WorkspaceFilesListParams {
                        session_id: bad_sid.to_owned(),
                        changed_only: false,
                        path_prefix: None,
                    }),
                )
                .await;
            assert!(matches!(
                list_out,
                CommandOutcome::Err {
                    category: ContractErrorCategory::InvalidRequest,
                    ..
                }
            ));
        }

        {
            let _deleting = app
                .begin_deleting_session_for_test("sess-b07")
                .unwrap_or_else(|e| unreachable!("{e:?}"));
            let del_list = app
                .execute_idempotent_command(&owner_grant, "b07-del-list", cmd_list)
                .await;
            let del_read = app
                .execute_idempotent_command(&owner_grant, "b07-del-read", cmd_read)
                .await;
            assert!(matches!(
                del_list,
                CommandOutcome::Err {
                    category: ContractErrorCategory::InvalidRequest,
                    ..
                }
            ));
            assert!(matches!(
                del_read,
                CommandOutcome::Err {
                    category: ContractErrorCategory::InvalidRequest,
                    ..
                }
            ));
        }

        {
            let calls = port
                .list_calls
                .lock()
                .unwrap_or_else(|e| unreachable!("{e:?}"));
            assert_eq!(calls.len(), 2);
            assert_eq!(
                calls[0].canonical_workspace_path,
                "/trusted/workspace/b07-alpha"
            );
        }
        {
            let reads = port
                .read_calls
                .lock()
                .unwrap_or_else(|e| unreachable!("{e:?}"));
            assert_eq!(reads.len(), 2);
            assert_eq!(
                reads[0].canonical_workspace_path,
                "/trusted/workspace/b07-alpha"
            );
        }

        app.shutdown_sessions().await;
    }

    #[tokio::test]
    #[allow(clippy::too_many_lines)]
    async fn host_list_directories_enforces_session_write_scope_and_ephemeral_idempotency() {
        let store = Arc::new(InMemoryControlStore::default());
        let port = Arc::new(RecordingWorkspaceFsPort::default());
        let trust = Arc::new(TrustGate::new(
            0x356,
            super::owner(),
            Box::new(super::FixedJwsVerifier),
        ));
        let app = Arc::new(
            ControlPlaneApp::new(
                AppConfig::new("cp-356"),
                Arc::clone(&trust),
                Arc::clone(&store) as Arc<dyn ControlStore>,
                Arc::new(StubRecovery),
                Arc::new(StubSnapshotSink),
                Arc::new(StubHarnessPort),
            )
            .with_workspace_fs(Arc::clone(&port) as Arc<dyn WorkspaceFsPort>),
        );

        let owner_grant = trust
            .admit_local(
                &HelloFrame::current(ClientKind::LocalWorkbench),
                &LocalPeerEvidence::InProcessChannel,
            )
            .unwrap_or_else(|e| unreachable!("{e:?}"));
        let admin_grant = trust
            .admit_local(
                &HelloFrame::current(ClientKind::LocalAdminCli),
                &LocalPeerEvidence::OsPeerCredential(super::owner()),
            )
            .unwrap_or_else(|e| unreachable!("{e:?}"));
        let admin_tok = owner_grant.admin_token().unwrap_or_else(|| unreachable!());
        trust
            .approve_pairing(
                admin_tok,
                PairedDevice {
                    device_id: "dev-client-356".to_owned(),
                    kind: PairedDeviceKind::Client,
                    public_key: vec![1, 2, 3],
                },
            )
            .unwrap_or_else(|e| unreachable!("{e:?}"));
        trust
            .approve_pairing(
                admin_tok,
                PairedDevice {
                    device_id: "dev-notifier-356".to_owned(),
                    kind: PairedDeviceKind::Notifier {
                        notifier_scope_id: 9,
                    },
                    public_key: vec![4, 5, 6],
                },
            )
            .unwrap_or_else(|e| unreachable!("{e:?}"));

        let remote_client_grant = trust
            .admit_remote(
                &HelloFrame::current(ClientKind::RemoteSessionClient),
                &super::assertion("dev-client-356", "valid-jws"),
            )
            .unwrap_or_else(|e| unreachable!("{e:?}"));
        let remote_notifier_grant = trust
            .admit_remote(
                &HelloFrame::current(ClientKind::RemoteNotifierRelay),
                &super::assertion("dev-notifier-356", "valid-jws"),
            )
            .unwrap_or_else(|e| unreachable!("{e:?}"));

        let cmd_default =
            CommandPayload::HostListDirectories(HostListDirectoriesParams { path: None });
        let cmd_tilde = CommandPayload::HostListDirectories(HostListDirectoriesParams {
            path: Some("~/projects".to_owned()),
        });
        assert_eq!(
            command_durability(&cmd_default),
            CommandDurability::Ephemeral
        );

        for (tag, grant) in [("owner", &owner_grant), ("remote", &remote_client_grant)] {
            match app
                .execute_idempotent_command(grant, &format!("dir-{tag}-1"), cmd_default.clone())
                .await
            {
                CommandOutcome::Ok {
                    response: CommandResponse::HostListDirectories(res),
                } => {
                    assert_eq!(res.current_path, "/home/tester");
                    assert_eq!(res.entries.len(), 1);
                    assert!(res.entries[0].is_git_repo);
                }
                other => panic!("{tag} host_list_directories 失败：{other:?}"),
            }
        }

        // 同键同参命中幂等缓存，不重复调用底层端口；同键异参返回 InvalidRequest。
        let cached = app
            .execute_idempotent_command(&owner_grant, "dir-owner-1", cmd_default.clone())
            .await;
        assert!(matches!(
            cached,
            CommandOutcome::Ok {
                response: CommandResponse::HostListDirectories(_)
            }
        ));
        let conflict = app
            .execute_idempotent_command(&owner_grant, "dir-owner-1", cmd_tilde)
            .await;
        assert!(matches!(
            conflict,
            CommandOutcome::Err {
                category: ContractErrorCategory::InvalidRequest,
                ..
            }
        ));

        for (tag, grant) in [
            ("admin", &admin_grant),
            ("notifier", &remote_notifier_grant),
        ] {
            let outcome = app
                .execute_idempotent_command(
                    grant,
                    &format!("dir-{tag}-denied"),
                    cmd_default.clone(),
                )
                .await;
            assert!(
                matches!(
                    outcome,
                    CommandOutcome::Err {
                        category: ContractErrorCategory::Unauthorized,
                        ..
                    }
                ),
                "{tag} 不应拥有目录浏览权限：{outcome:?}"
            );
        }

        // 设备撤销后，原连接立即失权并被拒绝。
        trust
            .revoke_device(admin_tok, "dev-client-356")
            .unwrap_or_else(|e| unreachable!("{e:?}"));
        let revoked_outcome = app
            .execute_idempotent_command(&remote_client_grant, "dir-remote-revoked", cmd_default)
            .await;
        assert!(matches!(
            revoked_outcome,
            CommandOutcome::Err {
                category: ContractErrorCategory::Unauthorized,
                ..
            }
        ));

        let recorded = port.listed_dirs.lock().map_or(0, |g| g.len());
        assert_eq!(
            recorded, 2,
            "仅 owner 与有效 remote_client 两次请求应抵达端口"
        );
        app.shutdown_sessions().await;
    }

    #[tokio::test]
    #[allow(clippy::too_many_lines)]
    async fn host_create_directory_enforces_session_write_scope_ephemeral_idempotency_and_detailed_errors()
     {
        let store = Arc::new(InMemoryControlStore::default());
        let port = Arc::new(RecordingWorkspaceFsPort::default());
        let trust = Arc::new(TrustGate::new(
            0x388,
            super::owner(),
            Box::new(super::FixedJwsVerifier),
        ));
        let app = Arc::new(
            ControlPlaneApp::new(
                AppConfig::new("cp-388"),
                Arc::clone(&trust),
                Arc::clone(&store) as Arc<dyn ControlStore>,
                Arc::new(StubRecovery),
                Arc::new(StubSnapshotSink),
                Arc::new(StubHarnessPort),
            )
            .with_workspace_fs(Arc::clone(&port) as Arc<dyn WorkspaceFsPort>),
        );

        let owner_grant = trust
            .admit_local(
                &HelloFrame::current(ClientKind::LocalWorkbench),
                &LocalPeerEvidence::InProcessChannel,
            )
            .unwrap_or_else(|e| unreachable!("{e:?}"));
        let admin_grant = trust
            .admit_local(
                &HelloFrame::current(ClientKind::LocalAdminCli),
                &LocalPeerEvidence::OsPeerCredential(super::owner()),
            )
            .unwrap_or_else(|e| unreachable!("{e:?}"));
        let admin_tok = owner_grant.admin_token().unwrap_or_else(|| unreachable!());
        trust
            .approve_pairing(
                admin_tok,
                PairedDevice {
                    device_id: "dev-client-388".to_owned(),
                    kind: PairedDeviceKind::Client,
                    public_key: vec![1, 2, 3],
                },
            )
            .unwrap_or_else(|e| unreachable!("{e:?}"));
        trust
            .approve_pairing(
                admin_tok,
                PairedDevice {
                    device_id: "dev-notifier-388".to_owned(),
                    kind: PairedDeviceKind::Notifier {
                        notifier_scope_id: 10,
                    },
                    public_key: vec![4, 5, 6],
                },
            )
            .unwrap_or_else(|e| unreachable!("{e:?}"));

        let remote_client_grant = trust
            .admit_remote(
                &HelloFrame::current(ClientKind::RemoteSessionClient),
                &super::assertion("dev-client-388", "valid-jws"),
            )
            .unwrap_or_else(|e| unreachable!("{e:?}"));
        let remote_notifier_grant = trust
            .admit_remote(
                &HelloFrame::current(ClientKind::RemoteNotifierRelay),
                &super::assertion("dev-notifier-388", "valid-jws"),
            )
            .unwrap_or_else(|e| unreachable!("{e:?}"));

        let cmd_alpha = CommandPayload::HostCreateDirectory(HostCreateDirectoryParams {
            parent_path: "/home/tester/projects".to_owned(),
            name: "alpha-app".to_owned(),
        });
        let cmd_beta = CommandPayload::HostCreateDirectory(HostCreateDirectoryParams {
            parent_path: "/home/tester/projects".to_owned(),
            name: "beta-app".to_owned(),
        });
        assert_eq!(command_durability(&cmd_alpha), CommandDurability::Ephemeral);

        for (tag, grant) in [("owner", &owner_grant), ("remote", &remote_client_grant)] {
            match app
                .execute_idempotent_command(grant, &format!("cdir-{tag}-1"), cmd_alpha.clone())
                .await
            {
                CommandOutcome::Ok {
                    response: CommandResponse::HostCreateDirectory(res),
                } => {
                    assert_eq!(res.path, "/home/tester/projects/alpha-app");
                    assert_eq!(res.name, "alpha-app");
                    assert_eq!(res.parent_path, "/home/tester/projects");
                }
                other => panic!("{tag} host_create_directory 失败：{other:?}"),
            }
        }

        // 同键同参命中幂等缓存不重复调用端口；同键异参返回 InvalidRequest。
        let cached = app
            .execute_idempotent_command(&owner_grant, "cdir-owner-1", cmd_alpha.clone())
            .await;
        assert!(matches!(
            cached,
            CommandOutcome::Ok {
                response: CommandResponse::HostCreateDirectory(_)
            }
        ));
        let conflict = app
            .execute_idempotent_command(&owner_grant, "cdir-owner-1", cmd_beta)
            .await;
        assert!(matches!(
            conflict,
            CommandOutcome::Err {
                category: ContractErrorCategory::InvalidRequest,
                ..
            }
        ));

        for (tag, grant) in [
            ("admin", &admin_grant),
            ("notifier", &remote_notifier_grant),
        ] {
            let outcome = app
                .execute_idempotent_command(grant, &format!("cdir-{tag}-denied"), cmd_alpha.clone())
                .await;
            assert!(
                matches!(
                    outcome,
                    CommandOutcome::Err {
                        category: ContractErrorCategory::Unauthorized,
                        ..
                    }
                ),
                "{tag} 不应拥有目录创建权限：{outcome:?}"
            );
        }

        // 细化错误分类与脱敏中文文案精确透传
        for (err_kind, expected_cat) in [
            (
                HostCreateDirectoryError::InvalidParentPath,
                ContractErrorCategory::InvalidRequest,
            ),
            (
                HostCreateDirectoryError::InvalidDirectoryName,
                ContractErrorCategory::InvalidRequest,
            ),
            (
                HostCreateDirectoryError::AlreadyExists,
                ContractErrorCategory::InvalidRequest,
            ),
            (
                HostCreateDirectoryError::PermissionDenied,
                ContractErrorCategory::InvalidRequest,
            ),
            (
                HostCreateDirectoryError::CapabilityUnsupported,
                ContractErrorCategory::CapabilityUnsupported,
            ),
            (
                HostCreateDirectoryError::Unavailable,
                ContractErrorCategory::InternalUnavailable,
            ),
        ] {
            if let Ok(mut guard) = port.create_dir_error.lock() {
                *guard = Some(err_kind);
            }
            let err_outcome = app
                .execute_idempotent_command(
                    &owner_grant,
                    &format!("cdir-err-{err_kind:?}"),
                    CommandPayload::HostCreateDirectory(HostCreateDirectoryParams {
                        parent_path: "/secret_parent_LEAK".to_owned(),
                        name: "secret_child_LEAK".to_owned(),
                    }),
                )
                .await;
            match err_outcome {
                CommandOutcome::Err { category, message } => {
                    assert_eq!(category, expected_cat);
                    assert_eq!(message, err_kind.public_message());
                    assert!(!message.contains("secret_parent_LEAK"));
                    assert!(!message.contains("secret_child_LEAK"));
                }
                other @ CommandOutcome::Ok { .. } => {
                    panic!("预期错误 {err_kind:?}，实际：{other:?}")
                }
            }
        }
        if let Ok(mut guard) = port.create_dir_error.lock() {
            *guard = None;
        }

        // 默认 NoopWorkspaceFsPort 返回 CapabilityUnsupported
        let noop_app = ControlPlaneApp::new(
            AppConfig::new("cp-388-noop"),
            Arc::clone(&trust),
            Arc::clone(&store) as Arc<dyn ControlStore>,
            Arc::new(StubRecovery),
            Arc::new(StubSnapshotSink),
            Arc::new(StubHarnessPort),
        );
        let noop_outcome = noop_app
            .execute_idempotent_command(&owner_grant, "cdir-noop", cmd_alpha.clone())
            .await;
        assert!(matches!(
            noop_outcome,
            CommandOutcome::Err {
                category: ContractErrorCategory::CapabilityUnsupported,
                ..
            }
        ));

        // 撤销远程设备后立即拒接
        trust
            .revoke_device(admin_tok, "dev-client-388")
            .unwrap_or_else(|e| unreachable!("{e:?}"));
        let revoked = app
            .execute_idempotent_command(&remote_client_grant, "cdir-remote-revoked", cmd_alpha)
            .await;
        assert!(matches!(
            revoked,
            CommandOutcome::Err {
                category: ContractErrorCategory::Unauthorized,
                ..
            }
        ));

        let recorded = port.created_dirs.lock().map_or(0, |g| g.len());
        assert_eq!(
            recorded, 8,
            "仅 owner/remote_client（含 6 次细化错误探测）应抵达端口"
        );
        app.shutdown_sessions().await;
    }
}

mod cp01_session_init_config_tests {
    use crate::ports::harness::{
        PermissionModeSource, SessionCapabilities, SessionOptionPatch, StartedHarnessSession,
    };
    use std::collections::{HashMap, HashSet};
    use std::path::Path;
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
    use std::sync::{Arc, Mutex};
    use std::time::Duration;

    use auriga_protocol::{
        ClientFrame, ClientKind, CommandOutcome, CommandPayload, CommandResponse,
        ContractErrorCategory, DeltaMergeMode, DriverTrackWire, HarnessCapabilities,
        HarnessPermissionModeWire, HelloFrame, ServerFrame, SessionConfigUpdateParams,
        SessionCreateParams, SessionListParams, SessionPromptParams, SubscriptionTarget,
        TimelineDelta, TimelineEventStamp, WatchState, WatchTopic,
    };
    use tokio::sync::mpsc;
    use tokio_util::sync::CancellationToken;

    use crate::app::{AppConfig, ControlPlaneApp};
    use crate::domain::trust::{LocalPeerEvidence, PairedDevice, PairedDeviceKind, TrustGate};
    use crate::ingress::{
        ConnectionRegistry, IngressPeerAuth, open_in_process_channel, serve_connection,
    };
    use crate::ports::control_store::{
        ApprovalAuditRecord, ControlBackupMetadata, ControlStore, ControlStoreError,
        InMemoryControlStore, NodeIdentityRecord, PairedDeviceRecord, PairedDeviceWrite,
        PersistentIdempotencyEntry, PersistentIdempotencyLookup, PushTargetRecord, SessionRecord,
        StoreReadiness, TrustRecordSignFn, WorkspaceRecord,
    };
    use crate::ports::harness::{
        BoxFuture, HarnessLaunchSpec, HarnessPort, HarnessSessionHandle, HarnessStreamEvent,
        OpenedHarnessSession,
    };
    use crate::ports::snapshot::{
        SnapshotRecoverySource, SnapshotRecoveryState, SnapshotWriteSink,
    };
    use crate::ports::worktree::{WorktreeCreateRequest, WorktreePort, WorktreePrepared};

    struct BindGate {
        entered: tokio::sync::oneshot::Sender<String>,
        release: std::sync::mpsc::Receiver<Result<(), ControlStoreError>>,
        completed: tokio::sync::oneshot::Sender<()>,
    }

    struct PendingBind {
        entered: tokio::sync::oneshot::Receiver<String>,
        release: std::sync::mpsc::SyncSender<Result<(), ControlStoreError>>,
        completed: tokio::sync::oneshot::Receiver<()>,
    }

    #[derive(Default)]
    struct SharedControlStore {
        inner: InMemoryControlStore,
        create_session_calls: AtomicUsize,
        bind_calls: AtomicUsize,
        next_bind_gate: Mutex<Option<BindGate>>,
    }

    impl SharedControlStore {
        fn pause_next_bind(&self) -> PendingBind {
            let (entered_tx, entered) = tokio::sync::oneshot::channel();
            let (release, release_rx) = std::sync::mpsc::sync_channel(1);
            let (completed_tx, completed) = tokio::sync::oneshot::channel();
            let old_gate = self.next_bind_gate.lock().unwrap().replace(BindGate {
                entered: entered_tx,
                release: release_rx,
                completed: completed_tx,
            });
            assert!(old_gate.is_none());
            PendingBind {
                entered,
                release,
                completed,
            }
        }
    }

    impl ControlStore for SharedControlStore {
        fn readiness(&self) -> Result<StoreReadiness, ContractErrorCategory> {
            self.inner.readiness()
        }

        fn register_workspace(
            &self,
            record: WorkspaceRecord,
        ) -> Result<WorkspaceRecord, ControlStoreError> {
            self.inner.register_workspace(record)
        }

        fn get_workspace(
            &self,
            workspace_id: &str,
        ) -> Result<Option<WorkspaceRecord>, ControlStoreError> {
            self.inner.get_workspace(workspace_id)
        }

        fn list_workspaces(&self) -> Result<Vec<WorkspaceRecord>, ControlStoreError> {
            self.inner.list_workspaces()
        }

        fn create_session(
            &self,
            record: SessionRecord,
        ) -> Result<SessionRecord, ControlStoreError> {
            self.create_session_calls.fetch_add(1, Ordering::SeqCst);
            self.inner.create_session(record)
        }

        fn get_session(
            &self,
            session_id: &str,
        ) -> Result<Option<SessionRecord>, ControlStoreError> {
            self.inner.get_session(session_id)
        }

        fn list_sessions(
            &self,
            include_archived: bool,
        ) -> Result<Vec<SessionRecord>, ControlStoreError> {
            self.inner.list_sessions(include_archived)
        }

        fn update_session_title(
            &self,
            session_id: &str,
            title: Option<String>,
            updated_at_ms: i64,
        ) -> Result<SessionRecord, ControlStoreError> {
            self.inner
                .update_session_title(session_id, title, updated_at_ms)
        }

        fn bind_native_session_id(
            &self,
            session_id: &str,
            native_session_id: &str,
            updated_at_ms: i64,
        ) -> Result<SessionRecord, ControlStoreError> {
            self.bind_calls.fetch_add(1, Ordering::SeqCst);
            let gate = self.next_bind_gate.lock().unwrap().take();
            let bind = || {
                self.inner
                    .bind_native_session_id(session_id, native_session_id, updated_at_ms)
            };
            if let Some(gate) = gate {
                gate.entered.send(native_session_id.to_owned()).unwrap();
                let result = gate.release.recv().unwrap().and_then(|()| bind());
                let _ = gate.completed.send(());
                return result;
            }
            bind()
        }

        fn has_persistent_key(
            &self,
            client: &str,
            request: &str,
            now: i64,
            window: i64,
        ) -> Result<bool, ControlStoreError> {
            self.inner.has_persistent_key(client, request, now, window)
        }
        fn check_persistent_idempotency(
            &self,
            client_id: &str,
            request_id: &str,
            fingerprint: &str,
            now_ms: i64,
            window_ms: i64,
        ) -> Result<PersistentIdempotencyLookup, ControlStoreError> {
            self.inner.check_persistent_idempotency(
                client_id,
                request_id,
                fingerprint,
                now_ms,
                window_ms,
            )
        }

        fn record_persistent_idempotency(
            &self,
            entry: PersistentIdempotencyEntry,
            max_per_client: usize,
            prune_before_ms: i64,
        ) -> Result<(), ControlStoreError> {
            self.inner
                .record_persistent_idempotency(entry, max_per_client, prune_before_ms)
        }

        fn record_approval_audit(
            &self,
            record: ApprovalAuditRecord,
        ) -> Result<(), ControlStoreError> {
            self.inner.record_approval_audit(record)
        }

        fn finalize_approval_audit(
            &self,
            session_id: &str,
            approval_id: &str,
            committed: bool,
        ) -> Result<(), ControlStoreError> {
            self.inner
                .finalize_approval_audit(session_id, approval_id, committed)
        }

        fn list_approval_audits(
            &self,
            session_id: &str,
        ) -> Result<Vec<ApprovalAuditRecord>, ControlStoreError> {
            self.inner.list_approval_audits(session_id)
        }

        fn set_session_archived(
            &self,
            session_id: &str,
            archived: bool,
            updated_at_ms: i64,
        ) -> Result<SessionRecord, ControlStoreError> {
            self.inner
                .set_session_archived(session_id, archived, updated_at_ms)
        }

        fn mark_session_worktree_cleaned(
            &self,
            session_id: &str,
            cleaned: bool,
            updated_at_ms: i64,
        ) -> Result<SessionRecord, ControlStoreError> {
            self.inner
                .mark_session_worktree_cleaned(session_id, cleaned, updated_at_ms)
        }

        fn delete_session_hard(&self, session_id: &str) -> Result<bool, ControlStoreError> {
            self.inner.delete_session_hard(session_id)
        }

        fn find_session_by_native_id(
            &self,
            workspace_id: &str,
            harness_id: &str,
            native_session_id: &str,
        ) -> Result<Option<SessionRecord>, ControlStoreError> {
            self.inner
                .find_session_by_native_id(workspace_id, harness_id, native_session_id)
        }

        fn get_or_init_node_identity(
            &self,
            default_node_id: &str,
            default_fingerprint: &str,
            now_ms: i64,
        ) -> Result<NodeIdentityRecord, ControlStoreError> {
            self.inner
                .get_or_init_node_identity(default_node_id, default_fingerprint, now_ms)
        }

        fn rotate_node_identity_and_clear_paired_devices(
            &self,
            new_node_id: &str,
            new_fingerprint: &str,
            now_ms: i64,
        ) -> Result<NodeIdentityRecord, ControlStoreError> {
            self.inner.rotate_node_identity_and_clear_paired_devices(
                new_node_id,
                new_fingerprint,
                now_ms,
            )
        }

        fn upsert_paired_device_record(
            &self,
            record: PairedDeviceRecord,
        ) -> Result<(), ControlStoreError> {
            self.inner.upsert_paired_device_record(record)
        }

        fn list_paired_device_records(&self) -> Result<Vec<PairedDeviceRecord>, ControlStoreError> {
            self.inner.list_paired_device_records()
        }

        fn approve_or_repair_device_record(
            &self,
            write: PairedDeviceWrite,
            sign_fn: TrustRecordSignFn,
        ) -> Result<PairedDeviceRecord, ControlStoreError> {
            self.inner.approve_or_repair_device_record(write, sign_fn)
        }

        fn revoke_paired_device_record(
            &self,
            device_id: &str,
            updated_at_ms: i64,
            sign_fn: TrustRecordSignFn,
        ) -> Result<Option<PairedDeviceRecord>, ControlStoreError> {
            self.inner
                .revoke_paired_device_record(device_id, updated_at_ms, sign_fn)
        }

        fn backup_online_to_path(
            &self,
            dest_sqlite_path: &Path,
        ) -> Result<ControlBackupMetadata, ControlStoreError> {
            self.inner.backup_online_to_path(dest_sqlite_path)
        }

        fn upsert_push_target_record(
            &self,
            record: PushTargetRecord,
        ) -> Result<PushTargetRecord, ControlStoreError> {
            self.inner.upsert_push_target_record(record)
        }

        fn delete_push_target_for_client(
            &self,
            client_device_id: &str,
        ) -> Result<Option<String>, ControlStoreError> {
            self.inner.delete_push_target_for_client(client_device_id)
        }

        fn list_push_target_records(&self) -> Result<Vec<PushTargetRecord>, ControlStoreError> {
            self.inner.list_push_target_records()
        }
    }

    #[derive(Default)]
    struct TrackingSnapshotSink {
        dirty_sessions: Mutex<HashSet<String>>,
        appended_deltas: AtomicUsize,
    }

    impl TrackingSnapshotSink {
        fn is_dirty(&self, sid: &str) -> bool {
            self.dirty_sessions.lock().is_ok_and(|g| g.contains(sid))
        }
    }

    impl SnapshotWriteSink for TrackingSnapshotSink {
        fn mark_session_active(&self, root_session_id: &str) {
            if let Ok(mut guard) = self.dirty_sessions.lock() {
                guard.insert(root_session_id.to_owned());
            }
        }

        fn append_delta(
            &self,
            _root_session_id: &str,
            _stamp: TimelineEventStamp,
            _merge_mode: DeltaMergeMode,
            _delta: TimelineDelta,
        ) {
            self.appended_deltas.fetch_add(1, Ordering::SeqCst);
        }

        fn flush_session_clean(&self, root_session_id: &str) {
            if let Ok(mut guard) = self.dirty_sessions.lock() {
                guard.remove(root_session_id);
            }
        }
    }

    struct StubRecovery(SnapshotRecoveryState);
    impl SnapshotRecoverySource for StubRecovery {
        fn recovery_state(&self, _root_session_id: &str) -> SnapshotRecoveryState {
            self.0
        }
    }

    #[derive(Default)]
    struct CountingWorktreePort {
        prepare_calls: AtomicUsize,
        remove_calls: AtomicUsize,
    }

    impl WorktreePort for CountingWorktreePort {
        fn is_enabled(&self) -> bool {
            true
        }

        fn probe_git_branch<'a>(
            &'a self,
            _workspace_path: &'a str,
        ) -> BoxFuture<'a, Option<String>> {
            Box::pin(async { Some("main".to_owned()) })
        }

        fn prepare_worktree(
            &self,
            req: WorktreeCreateRequest,
        ) -> BoxFuture<'_, Result<WorktreePrepared, ContractErrorCategory>> {
            let n = self.prepare_calls.fetch_add(1, Ordering::SeqCst) + 1;
            Box::pin(async move {
                Ok(WorktreePrepared {
                    canonical_worktree_path: format!("{}/__cp01_wt_{n}", req.source_workspace_path),
                    git_branch: req.new_branch,
                    worktree_display_path: format!("worktrees/cp01/{n}"),
                })
            })
        }

        fn remove_worktree<'a>(
            &'a self,
            _canonical_worktree_path: &'a str,
        ) -> BoxFuture<'a, Result<bool, ContractErrorCategory>> {
            self.remove_calls.fetch_add(1, Ordering::SeqCst);
            Box::pin(async { Ok(true) })
        }
    }

    #[derive(Default)]
    struct Cp01StubHarnessState {
        sources: Mutex<HashMap<String, PermissionModeSource>>,
        starts: Mutex<Vec<SessionOptionPatch>>,
        consume_initial: AtomicBool,
        initial_is_volatile: AtomicBool,
        caps_by_harness: Mutex<HashMap<String, HarnessCapabilities>>,
        opened_caps_by_harness: Mutex<HashMap<String, HarnessCapabilities>>,
        refresh_caps_on_open: AtomicBool,
        opened_initial_model: Mutex<Option<String>>,
        opened_initial_mode: Mutex<Option<String>>,
        fail_set_config_with: Mutex<Option<ContractErrorCategory>>,
        partial_set_config_error: Mutex<Option<crate::ports::harness::SessionConfigApplyError>>,
        reapply_on_resume: AtomicBool,
        start_calls: AtomicUsize,
        resume_calls: AtomicUsize,
        set_config_calls: AtomicUsize,
        prompt_calls: AtomicUsize,
        observe_next_prompt: Mutex<Option<Box<dyn FnOnce() + Send>>>,
        shutdown_calls: AtomicUsize,
        applied_configs: Mutex<Vec<(Option<String>, Option<String>)>>,
    }

    struct Cp01StubHarnessPort {
        state: Arc<Cp01StubHarnessState>,
    }

    struct Cp01StubSession {
        state: Arc<Cp01StubHarnessState>,
        events_tx: mpsc::Sender<HarnessStreamEvent>,
    }

    impl HarnessSessionHandle for Cp01StubSession {
        fn prompt(
            &self,
            _text: &str,
            _attachment_blob_ids: &[String],
        ) -> BoxFuture<'_, Result<(), ContractErrorCategory>> {
            self.state.prompt_calls.fetch_add(1, Ordering::SeqCst);
            let observe = self.state.observe_next_prompt.lock().unwrap().take();
            if let Some(observe) = observe {
                observe();
            }
            let tx = self.events_tx.clone();
            Box::pin(async move {
                let _ = tx
                    .send(HarnessStreamEvent::TurnStarted {
                        native_turn_id: "nt-cp01".to_owned(),
                    })
                    .await;
                let _ = tx
                    .send(HarnessStreamEvent::TurnFinished {
                        stop_reason: "end_turn".to_owned(),
                    })
                    .await;
                Ok(())
            })
        }

        fn set_session_config<'a>(
            &'a self,
            patch: &'a crate::ports::harness::SessionOptionPatch,
        ) -> BoxFuture<'a, Result<(), crate::ports::harness::SessionConfigApplyError>> {
            self.state.set_config_calls.fetch_add(1, Ordering::SeqCst);
            let m = patch.model.clone();
            let pm = patch.permission_mode.clone();
            let state = Arc::clone(&self.state);
            Box::pin(async move {
                if let Some(err) = state.fail_set_config_with.lock().ok().and_then(|g| *g) {
                    return Err(crate::ports::harness::SessionConfigApplyError::new(err));
                }
                if let Some(err) = state.partial_set_config_error.lock().unwrap().take() {
                    return Err(err);
                }
                if let Ok(mut applied) = state.applied_configs.lock() {
                    applied.push((m, pm));
                }
                Ok(())
            })
        }

        fn cancel(&self) -> BoxFuture<'_, Result<(), ContractErrorCategory>> {
            Box::pin(async { Ok(()) })
        }

        fn requires_initial_config_reapply_on_resume(&self) -> bool {
            self.state.initial_is_volatile.load(Ordering::SeqCst)
        }
        fn requires_runtime_config_reapply_on_resume(&self) -> bool {
            self.state.reapply_on_resume.load(Ordering::SeqCst)
        }

        fn shutdown(&self) -> BoxFuture<'_, Result<(), ContractErrorCategory>> {
            self.state.shutdown_calls.fetch_add(1, Ordering::SeqCst);
            Box::pin(async { Ok(()) })
        }
    }

    impl HarnessPort for Cp01StubHarnessPort {
        fn session_capabilities<'a>(
            &'a self,
            harness_id: &'a str,
            workspace: Option<&'a str>,
        ) -> BoxFuture<'a, SessionCapabilities> {
            Box::pin(async move {
                let source = self
                    .state
                    .sources
                    .lock()
                    .expect("sources")
                    .get(harness_id)
                    .copied()
                    .unwrap_or(PermissionModeSource::Static);
                SessionCapabilities {
                    capabilities: self.capabilities(harness_id).await,
                    permission_source: match (source, workspace) {
                        (PermissionModeSource::Confirmed, None) => PermissionModeSource::Pending,
                        _ => source,
                    },
                }
            })
        }

        fn start_session_with_config(
            &self,
            spec: HarnessLaunchSpec,
            config: SessionOptionPatch,
        ) -> BoxFuture<'_, Result<StartedHarnessSession, ContractErrorCategory>> {
            self.state.starts.lock().expect("starts").push(config);
            Box::pin(async move {
                Ok(StartedHarnessSession {
                    session: self.start_session(spec).await?,
                    initial_config_applied: self.state.consume_initial.load(Ordering::SeqCst),
                })
            })
        }

        fn capabilities(&self, harness_id: &str) -> BoxFuture<'_, HarnessCapabilities> {
            let caps = self
                .state
                .caps_by_harness
                .lock()
                .ok()
                .and_then(|m| m.get(harness_id).cloned())
                .unwrap_or_default();
            Box::pin(async move { caps })
        }

        fn start_session(
            &self,
            spec: HarnessLaunchSpec,
        ) -> BoxFuture<'_, Result<OpenedHarnessSession, ContractErrorCategory>> {
            let n = self.state.start_calls.fetch_add(1, Ordering::SeqCst) + 1;
            let state = Arc::clone(&self.state);
            Box::pin(async move {
                let (tx, rx) = mpsc::channel(32);
                let session_capabilities = state
                    .opened_caps_by_harness
                    .lock()
                    .ok()
                    .and_then(|m| m.get(&spec.harness_id).cloned());
                if state.refresh_caps_on_open.load(Ordering::SeqCst)
                    && let Some(ref discovered) = session_capabilities
                    && let Ok(mut guard) = state.caps_by_harness.lock()
                {
                    guard.insert(spec.harness_id.clone(), discovered.clone());
                }
                let initial_model = state
                    .opened_initial_model
                    .lock()
                    .ok()
                    .and_then(|g| g.clone());
                let initial_permission_mode = state
                    .opened_initial_mode
                    .lock()
                    .ok()
                    .and_then(|g| g.clone());
                Ok(OpenedHarnessSession {
                    native_session_id: Some(format!("nat-cp01-{n}")),
                    handle: Arc::new(Cp01StubSession {
                        state,
                        events_tx: tx,
                    }),
                    events: rx,
                    session_capabilities,
                    initial_model,
                    initial_permission_mode,
                    initial_session_options: std::collections::BTreeMap::new(),
                })
            })
        }

        fn resume_session(
            &self,
            spec: HarnessLaunchSpec,
            native_session_id: String,
        ) -> BoxFuture<'_, Result<OpenedHarnessSession, ContractErrorCategory>> {
            self.state.resume_calls.fetch_add(1, Ordering::SeqCst);
            let state = Arc::clone(&self.state);
            Box::pin(async move {
                let (tx, rx) = mpsc::channel(32);
                let session_capabilities = state
                    .opened_caps_by_harness
                    .lock()
                    .ok()
                    .and_then(|m| m.get(&spec.harness_id).cloned());
                let initial_model = state
                    .opened_initial_model
                    .lock()
                    .ok()
                    .and_then(|g| g.clone());
                let initial_permission_mode = state
                    .opened_initial_mode
                    .lock()
                    .ok()
                    .and_then(|g| g.clone());
                Ok(OpenedHarnessSession {
                    native_session_id: Some(native_session_id),
                    handle: Arc::new(Cp01StubSession {
                        state,
                        events_tx: tx,
                    }),
                    events: rx,
                    session_capabilities,
                    initial_model,
                    initial_permission_mode,
                    initial_session_options: std::collections::BTreeMap::new(),
                })
            })
        }
    }

    struct IngressTestClient {
        tx: mpsc::Sender<ClientFrame>,
        rx: mpsc::Receiver<ServerFrame>,
        buffered_watch_sessions: Vec<(u64, Vec<auriga_protocol::SessionSummary>)>,
    }

    impl IngressTestClient {
        async fn connect_local(
            app: Arc<ControlPlaneApp>,
            registry: Arc<ConnectionRegistry>,
            shutdown: CancellationToken,
            client_kind: ClientKind,
        ) -> Self {
            let (tx, mut rx) = if client_kind == ClientKind::LocalWorkbench {
                open_in_process_channel(app, registry, shutdown)
            } else {
                let (client_tx, server_rx) = mpsc::channel(64);
                let (server_tx, client_rx) = mpsc::channel(64);
                tokio::spawn(serve_connection(
                    app,
                    registry,
                    IngressPeerAuth::Local(LocalPeerEvidence::OsPeerCredential(super::owner())),
                    server_rx,
                    server_tx,
                    shutdown,
                ));
                (client_tx, client_rx)
            };
            let _ = tx
                .send(ClientFrame::Hello {
                    hello: HelloFrame::current(client_kind),
                    device_assertion: None,
                })
                .await;
            assert!(matches!(
                tokio::time::timeout(Duration::from_secs(2), rx.recv()).await,
                Ok(Some(ServerFrame::Welcome { .. }))
            ));
            Self {
                tx,
                rx,
                buffered_watch_sessions: Vec::new(),
            }
        }

        async fn connect_remote(
            app: Arc<ControlPlaneApp>,
            registry: Arc<ConnectionRegistry>,
            trust: &TrustGate,
            shutdown: CancellationToken,
            client_kind: ClientKind,
            device_id: &str,
        ) -> Self {
            let hello = HelloFrame::current(client_kind);
            let grant = trust
                .admit_remote(&hello, &super::assertion(device_id, "valid-jws"))
                .expect("admit remote");
            let (tx, server_rx) = mpsc::channel(64);
            let (server_tx, mut rx) = mpsc::channel(64);
            tokio::spawn(serve_connection(
                app,
                registry,
                IngressPeerAuth::PreAuthorized(grant),
                server_rx,
                server_tx,
                shutdown,
            ));
            let _ = tx
                .send(ClientFrame::Hello {
                    hello,
                    device_assertion: None,
                })
                .await;
            assert!(matches!(
                tokio::time::timeout(Duration::from_secs(2), rx.recv()).await,
                Ok(Some(ServerFrame::Welcome { .. }))
            ));
            Self {
                tx,
                rx,
                buffered_watch_sessions: Vec::new(),
            }
        }

        async fn command(&mut self, request_id: &str, command: CommandPayload) -> CommandOutcome {
            self.tx
                .send(ClientFrame::Command {
                    request_id: request_id.to_owned(),
                    command,
                })
                .await
                .expect("send command");
            let deadline = tokio::time::Instant::now() + Duration::from_secs(3);
            while tokio::time::Instant::now() < deadline {
                if let Ok(Some(frame)) =
                    tokio::time::timeout(Duration::from_secs(2), self.rx.recv()).await
                {
                    match frame {
                        ServerFrame::CommandResult {
                            request_id: id,
                            outcome,
                        } if id == request_id => return outcome,
                        ServerFrame::WatchUpdate {
                            revision,
                            state: WatchState::SessionsSummary(items),
                            ..
                        } => {
                            self.buffered_watch_sessions.push((revision, items));
                        }
                        _ => {}
                    }
                } else {
                    break;
                }
            }
            panic!("timed out waiting for command result {request_id}");
        }

        async fn subscribe_sessions_summary(&mut self, sub_id: &str) {
            self.tx
                .send(ClientFrame::Subscribe {
                    subscription_id: sub_id.to_owned(),
                    target: SubscriptionTarget::Watch {
                        topic: WatchTopic::SessionsSummary,
                    },
                })
                .await
                .expect("send subscribe");
            let _ = self
                .wait_watch_sessions(|_| true, Duration::from_secs(2))
                .await;
        }

        async fn wait_watch_sessions<F>(
            &mut self,
            mut predicate: F,
            timeout: Duration,
        ) -> (u64, Vec<auriga_protocol::SessionSummary>)
        where
            F: FnMut(&[auriga_protocol::SessionSummary]) -> bool,
        {
            if let Some(pos) = self
                .buffered_watch_sessions
                .iter()
                .position(|(_, items)| predicate(items))
            {
                return self.buffered_watch_sessions.remove(pos);
            }
            let deadline = tokio::time::Instant::now() + timeout;
            while tokio::time::Instant::now() < deadline {
                let remain = deadline.saturating_duration_since(tokio::time::Instant::now());
                if let Ok(Some(frame)) = tokio::time::timeout(remain, self.rx.recv()).await
                    && let ServerFrame::WatchUpdate {
                        revision,
                        state: WatchState::SessionsSummary(items),
                        ..
                    } = frame
                {
                    if predicate(&items) {
                        return (revision, items);
                    }
                    self.buffered_watch_sessions.push((revision, items));
                }
            }
            panic!("timed out waiting for matching WatchTopic::SessionsSummary");
        }

        async fn drain_pending_watch_sessions(&mut self) {
            self.buffered_watch_sessions.clear();
            while let Ok(Some(_frame)) =
                tokio::time::timeout(Duration::from_millis(30), self.rx.recv()).await
            {}
        }
    }

    fn native_codex_caps() -> HarnessCapabilities {
        HarnessCapabilities {
            driver_track: DriverTrackWire::Native,
            models: vec!["gpt-5.4".to_owned(), "gpt-5.4-mini".to_owned()],
            default_model: Some("gpt-5.4".to_owned()),
            permission_modes: vec![
                HarnessPermissionModeWire {
                    id: "read-only".to_owned(),
                    label: "只读".to_owned(),
                    description: None,
                    dangerous: false,
                },
                HarnessPermissionModeWire {
                    id: "workspace-write".to_owned(),
                    label: "受控写入".to_owned(),
                    description: None,
                    dangerous: false,
                },
            ],
            default_permission_mode: Some("workspace-write".to_owned()),
            ..HarnessCapabilities::default()
        }
    }

    fn probed_pi_caps() -> HarnessCapabilities {
        HarnessCapabilities {
            driver_track: DriverTrackWire::StandardAcp,
            models: vec!["claude-sonnet-4".to_owned()],
            default_model: Some("claude-sonnet-4".to_owned()),
            permission_modes: Vec::new(),
            default_permission_mode: None,
            ..HarnessCapabilities::default()
        }
    }

    fn unprobed_acp_caps() -> HarnessCapabilities {
        HarnessCapabilities {
            driver_track: DriverTrackWire::StandardAcp,
            ..HarnessCapabilities::default()
        }
    }

    fn full_acp_caps() -> HarnessCapabilities {
        HarnessCapabilities {
            driver_track: DriverTrackWire::StandardAcp,
            models: vec!["gemini-2.5-pro".to_owned(), "gemini-2.5-flash".to_owned()],
            default_model: Some("gemini-2.5-pro".to_owned()),
            permission_modes: vec![
                HarnessPermissionModeWire {
                    id: "ask".to_owned(),
                    label: "询问".to_owned(),
                    description: None,
                    dangerous: false,
                },
                HarnessPermissionModeWire {
                    id: "auto".to_owned(),
                    label: "自动".to_owned(),
                    description: None,
                    dangerous: true,
                },
            ],
            default_permission_mode: Some("ask".to_owned()),
            ..HarnessCapabilities::default()
        }
    }

    fn setup_app(
        store: Arc<SharedControlStore>,
        sink: Arc<TrackingSnapshotSink>,
        state: Arc<Cp01StubHarnessState>,
        wt_port: Arc<CountingWorktreePort>,
    ) -> (
        Arc<ControlPlaneApp>,
        Arc<TrustGate>,
        Arc<ConnectionRegistry>,
    ) {
        let trust = Arc::new(TrustGate::new(
            0xC901_u64,
            super::owner(),
            Box::new(super::FixedJwsVerifier),
        ));
        let owner_grant = trust
            .admit_local(
                &HelloFrame::current(ClientKind::LocalWorkbench),
                &LocalPeerEvidence::InProcessChannel,
            )
            .unwrap_or_else(|e| unreachable!("{e:?}"));
        let adm_tok = owner_grant.admin_token().unwrap_or_else(|| unreachable!());
        trust
            .approve_pairing(
                adm_tok,
                PairedDevice {
                    device_id: "cp01-remote-client".to_owned(),
                    kind: PairedDeviceKind::Client,
                    public_key: vec![1, 2, 3],
                },
            )
            .unwrap_or_else(|e| unreachable!("{e:?}"));
        trust
            .approve_pairing(
                adm_tok,
                PairedDevice {
                    device_id: "cp01-remote-notifier".to_owned(),
                    kind: PairedDeviceKind::Notifier {
                        notifier_scope_id: 9,
                    },
                    public_key: vec![4, 5, 6],
                },
            )
            .unwrap_or_else(|e| unreachable!("{e:?}"));

        let mut cfg = AppConfig::new("cp01-node");
        cfg.worktree_port = wt_port;
        let app = Arc::new(ControlPlaneApp::new(
            cfg,
            Arc::clone(&trust),
            store,
            Arc::new(StubRecovery(super::fresh_session())),
            sink,
            Arc::new(Cp01StubHarnessPort { state }),
        ));
        let registry = ConnectionRegistry::new();
        (app, trust, registry)
    }

    fn permission_request(id: &str, mode: &str) -> SessionCreateParams {
        SessionCreateParams {
            workspace_path: "D:/repo-discovery".to_owned(),
            harness_id: id.to_owned(),
            title: None,
            model: Some("custom/valid".into()),
            permission_mode: Some(mode.into()),
            use_worktree: None,
            base_branch: None,
            new_branch: None,
            session_options: std::collections::BTreeMap::new(),
        }
    }

    async fn discovery_client(
        state: Arc<Cp01StubHarnessState>,
        store: Arc<SharedControlStore>,
        sink: Arc<TrackingSnapshotSink>,
        worktrees: Arc<CountingWorktreePort>,
    ) -> (Arc<ControlPlaneApp>, IngressTestClient) {
        let (app, _, registry) = setup_app(store, sink, state, worktrees);
        let owner = IngressTestClient::connect_local(
            Arc::clone(&app),
            registry,
            CancellationToken::new(),
            ClientKind::LocalWorkbench,
        )
        .await;
        (app, owner)
    }

    fn configure_discovery_sources(state: &Cp01StubHarnessState) {
        let caps = HarnessCapabilities {
            driver_track: DriverTrackWire::Native,
            supports_interactive_approval: true,
            supports_elicitation: true,
            ..probed_pi_caps()
        };
        for id in ["lazy", "empty", "static"] {
            state
                .caps_by_harness
                .lock()
                .expect("caps")
                .insert(id.into(), caps.clone());
        }
        state.sources.lock().expect("sources").extend([
            ("lazy".into(), PermissionModeSource::Pending),
            ("empty".into(), PermissionModeSource::Confirmed),
        ]);
        state
            .opened_caps_by_harness
            .lock()
            .expect("open")
            .insert("lazy".into(), full_acp_caps());
    }

    #[tokio::test]
    async fn sess_057_permission_source_controls_creation_and_cold_updates() {
        use ContractErrorCategory::{CapabilityUnsupported, InvalidRequest};
        let state = Arc::new(Cp01StubHarnessState::default());
        configure_discovery_sources(&state);
        let wt = Arc::new(CountingWorktreePort::default());
        let (app, mut owner) =
            discovery_client(state.clone(), Arc::default(), Arc::default(), wt.clone()).await;
        let mut illegal = permission_request("lazy", "auto");
        illegal.model = Some("invalid\nmodel".into());
        let mut unknown = permission_request("lazy", "auto");
        unknown.use_worktree = Some(true);
        unknown
            .session_options
            .insert("unknown".into(), "test".into());
        for (i, (params, expected)) in [
            (permission_request("static", "auto"), CapabilityUnsupported),
            (permission_request("empty", "auto"), CapabilityUnsupported),
            (permission_request("lazy", "  "), InvalidRequest),
            (illegal, InvalidRequest),
            (unknown.clone(), CapabilityUnsupported),
        ]
        .into_iter()
        .enumerate()
        {
            let result = owner
                .command(
                    &format!("reject-{i}"),
                    CommandPayload::SessionCreate(params),
                )
                .await;
            assert!(matches!(result, CommandOutcome::Err { category, .. } if category == expected));
        }
        assert_eq!(wt.prepare_calls.load(Ordering::SeqCst), 0);
        assert!(app.session_hub().live_summaries().is_empty());
        let mut worktree = permission_request("empty", "auto");
        worktree.use_worktree = Some(true);
        assert!(matches!(
            owner
                .command("wt", CommandPayload::SessionCreate(worktree))
                .await,
            CommandOutcome::Ok { .. }
        ));
        assert_eq!(wt.prepare_calls.load(Ordering::SeqCst), 1);

        let CommandOutcome::Ok {
            response: CommandResponse::SessionCreate(created),
        } = owner
            .command(
                "lazy",
                CommandPayload::SessionCreate(permission_request("lazy", " auto ")),
            )
            .await
        else {
            panic!("deferred driver")
        };
        let sid = created.session_id;
        let mut update = SessionConfigUpdateParams {
            session_id: sid.clone(),
            model: None,
            permission_mode: Some("ask".into()),
            session_options: unknown.session_options,
        };
        assert!(matches!(
            owner
                .command(
                    "unknown",
                    CommandPayload::SessionConfigUpdate(update.clone())
                )
                .await,
            CommandOutcome::Err {
                category: CapabilityUnsupported,
                ..
            }
        ));
        assert_eq!(
            app.session_hub().session_configs()[&sid]
                .pending_override_permission_mode
                .as_deref(),
            Some("auto")
        );
        assert_eq!(state.start_calls.load(Ordering::SeqCst), 0);
        update.session_options.clear();
        state.consume_initial.store(true, Ordering::SeqCst);
        assert!(matches!(
            owner
                .command("switch", CommandPayload::SessionConfigUpdate(update))
                .await,
            CommandOutcome::Ok { .. }
        ));
        assert_eq!(
            *state.starts.lock().expect("starts"),
            [SessionOptionPatch::default()]
        );
        assert_eq!(
            *state.applied_configs.lock().expect("applied"),
            [(Some("custom/valid".to_owned()), Some("ask".to_owned()))]
        );
        app.shutdown_sessions().await;
    }

    fn first_permission_prompt(sid: &str) -> CommandPayload {
        CommandPayload::SessionPrompt(SessionPromptParams {
            session_id: sid.to_owned(),
            text: "first".into(),
            attachment_blob_ids: Vec::new(),
            effort: None,
            turn_options: std::collections::BTreeMap::new(),
        })
    }

    async fn readiness_session(
        owner: &mut IngressTestClient,
        params: SessionCreateParams,
    ) -> String {
        let CommandOutcome::Ok {
            response: CommandResponse::SessionCreate(created),
        } = owner
            .command("readiness-create", CommandPayload::SessionCreate(params))
            .await
        else {
            panic!("create readiness session");
        };
        created.session_id
    }

    fn readiness_driver() -> Arc<Cp01StubHarnessState> {
        let state = Arc::new(Cp01StubHarnessState::default());
        state
            .caps_by_harness
            .lock()
            .unwrap()
            .insert("driver".into(), full_acp_caps());
        state
    }

    #[tokio::test]
    async fn consumed_initial_patch_is_retained_only_for_volatile_handles() {
        for volatile in [false, true] {
            let state = readiness_driver();
            state.consume_initial.store(true, Ordering::SeqCst);
            state.initial_is_volatile.store(volatile, Ordering::SeqCst);
            state.reapply_on_resume.store(volatile, Ordering::SeqCst);
            let (app, mut owner) = discovery_client(
                state.clone(),
                Arc::default(),
                Arc::default(),
                Arc::default(),
            )
            .await;
            let mut create = permission_request("driver", "ask");
            create.permission_mode = None;
            let sid = readiness_session(&mut owner, create).await;
            let hub = app.session_hub();
            hub.resume_session_only(&sid).await.unwrap();
            assert_eq!(
                state.starts.lock().unwrap()[0].model.as_deref(),
                Some("custom/valid")
            );
            assert_eq!(state.set_config_calls.load(Ordering::SeqCst), 0);
            app.unload_session(&sid).await;
            *state.opened_initial_model.lock().unwrap() = Some("native-observed".into());
            hub.resume_session_only(&sid).await.unwrap();
            assert_eq!(state.resume_calls.load(Ordering::SeqCst), 1);
            assert_eq!(
                state.set_config_calls.load(Ordering::SeqCst),
                usize::from(volatile)
            );
            if volatile {
                assert_eq!(
                    *state.applied_configs.lock().unwrap(),
                    [(Some("custom/valid".to_owned()), None)]
                );
            }
            app.shutdown_sessions().await;
        }
    }

    fn readiness_update(
        sid: &str,
        model: Option<&str>,
        mode: Option<&str>,
    ) -> SessionConfigUpdateParams {
        SessionConfigUpdateParams {
            session_id: sid.to_owned(),
            model: model.map(str::to_owned),
            permission_mode: mode.map(str::to_owned),
            session_options: std::collections::BTreeMap::new(),
        }
    }

    #[tokio::test]
    async fn sess_065_rejected_open_configuration_closes_without_binding() {
        use crate::ports::harness::SessionConfigApplyError;
        use auriga_protocol::{SessionOptionDescriptorWire, SessionOptionScopeWire};

        enum Rejection {
            Permission,
            Extension,
            PartialApply,
        }

        for (startup_applied, rejection) in [
            (true, Rejection::Permission),
            (false, Rejection::Permission),
            (false, Rejection::Extension),
            (false, Rejection::PartialApply),
        ] {
            let state = readiness_driver();
            let mut create = permission_request("driver", "auto");
            let expected_error = match rejection {
                Rejection::Permission => {
                    state
                        .opened_caps_by_harness
                        .lock()
                        .unwrap()
                        .insert("driver".into(), HarnessCapabilities::default());
                    ContractErrorCategory::CapabilityUnsupported
                }
                Rejection::Extension => {
                    let mut catalog = full_acp_caps();
                    catalog
                        .option_descriptors
                        .push(SessionOptionDescriptorWire {
                            key: "color".into(),
                            label: "Color".into(),
                            scope: SessionOptionScopeWire::Session,
                            description: None,
                            choices: Vec::new(),
                            default_value: None,
                        });
                    state
                        .caps_by_harness
                        .lock()
                        .unwrap()
                        .insert("driver".into(), catalog);
                    state
                        .opened_caps_by_harness
                        .lock()
                        .unwrap()
                        .insert("driver".into(), full_acp_caps());
                    create.session_options = [("color".into(), "green".into())].into();
                    ContractErrorCategory::CapabilityUnsupported
                }
                Rejection::PartialApply => {
                    *state.partial_set_config_error.lock().unwrap() =
                        Some(SessionConfigApplyError::with_applied_patch(
                            ContractErrorCategory::InvalidRequest,
                            SessionOptionPatch {
                                permission_mode: Some("auto".into()),
                                ..SessionOptionPatch::default()
                            },
                        ));
                    ContractErrorCategory::InvalidRequest
                }
            };
            state
                .consume_initial
                .store(startup_applied, Ordering::SeqCst);
            let store = Arc::new(SharedControlStore::default());
            let sink = Arc::new(TrackingSnapshotSink::default());
            let (app, mut owner) =
                discovery_client(state.clone(), store.clone(), sink.clone(), Arc::default()).await;
            let sid = readiness_session(&mut owner, create).await;
            let hub = app.session_hub();
            let revisions = hub.subscribe_summary_revisions();
            let before = *revisions.borrow();
            let config = hub.session_configs()[&sid].clone();
            let row = store.get_session(&sid).unwrap().unwrap();
            let result = owner
                .command("readiness-reject", first_permission_prompt(&sid))
                .await;
            assert!(
                matches!(result, CommandOutcome::Err { category, .. } if category == expected_error)
            );
            assert_eq!(state.shutdown_calls.load(Ordering::SeqCst), 1);
            assert_eq!(
                state.set_config_calls.load(Ordering::SeqCst),
                usize::from(matches!(rejection, Rejection::PartialApply))
            );
            assert_eq!(state.prompt_calls.load(Ordering::SeqCst), 0);
            assert_eq!(store.bind_calls.load(Ordering::SeqCst), 0);
            assert_eq!(store.get_session(&sid).unwrap().unwrap(), row);
            assert_eq!(*revisions.borrow(), before);
            assert_eq!(hub.session_configs()[&sid], config);
            assert_eq!(sink.appended_deltas.load(Ordering::SeqCst), 0);
            assert!(!sink.is_dirty(&sid));

            state.opened_caps_by_harness.lock().unwrap().clear();
            hub.resume_session_only(&sid).await.unwrap();
            assert_eq!(state.start_calls.load(Ordering::SeqCst), 2);
            assert_eq!(store.bind_calls.load(Ordering::SeqCst), 1);
            assert_eq!(*revisions.borrow(), before + 1);
            app.shutdown_sessions().await;
        }
    }

    #[tokio::test]
    async fn sess_066_failed_resume_publishes_only_persistently_applied_config() {
        use crate::ports::harness::SessionConfigApplyError;

        enum Rejection {
            PersistentPartial,
            RuntimePartial,
            Apply,
            Validation,
        }

        for rejection in [
            Rejection::PersistentPartial,
            Rejection::RuntimePartial,
            Rejection::Apply,
            Rejection::Validation,
        ] {
            let state = readiness_driver();
            state.reapply_on_resume.store(
                matches!(rejection, Rejection::RuntimePartial),
                Ordering::SeqCst,
            );
            *state.opened_initial_model.lock().unwrap() = Some("gemini-2.5-pro".into());
            *state.opened_initial_mode.lock().unwrap() = Some("ask".into());
            let store = Arc::new(SharedControlStore::default());
            let sink = Arc::new(TrackingSnapshotSink::default());
            let (app, mut owner) =
                discovery_client(state.clone(), store.clone(), sink.clone(), Arc::default()).await;
            let mut create = permission_request("driver", "ask");
            create.model = None;
            let sid = readiness_session(&mut owner, create).await;
            let hub = app.session_hub();
            hub.resume_session_only(&sid).await.unwrap();
            let bound_before = store.get_session(&sid).unwrap().unwrap();
            assert!(bound_before.native_session_id.is_some());
            app.unload_session(&sid).await;

            let update = CommandPayload::SessionConfigUpdate(readiness_update(
                &sid,
                Some("gemini-2.5-flash"),
                Some("auto"),
            ));
            assert!(matches!(
                owner.command("readiness-queue", update).await,
                CommandOutcome::Ok { .. }
            ));
            let revisions = hub.subscribe_summary_revisions();
            let rev_before = *revisions.borrow();
            let before = hub.session_configs()[&sid].clone();
            let shutdowns = state.shutdown_calls.load(Ordering::SeqCst);

            let error = ContractErrorCategory::CapabilityUnsupported;
            let rejects_before_apply = matches!(rejection, Rejection::Validation);
            if rejects_before_apply {
                state
                    .opened_caps_by_harness
                    .lock()
                    .unwrap()
                    .insert("driver".into(), HarnessCapabilities::default());
            } else {
                let applied = SessionOptionPatch {
                    permission_mode: matches!(
                        rejection,
                        Rejection::PersistentPartial | Rejection::RuntimePartial
                    )
                    .then(|| "auto".into()),
                    ..SessionOptionPatch::default()
                };
                *state.partial_set_config_error.lock().unwrap() =
                    Some(SessionConfigApplyError::with_applied_patch(error, applied));
            }
            let result = owner
                .command("readiness-resume-reject", first_permission_prompt(&sid))
                .await;
            assert!(matches!(result, CommandOutcome::Err { category, .. } if category == error));
            assert_eq!(state.resume_calls.load(Ordering::SeqCst), 1);
            let set_calls = usize::from(!rejects_before_apply);
            assert_eq!(state.set_config_calls.load(Ordering::SeqCst), set_calls);
            assert_eq!(state.shutdown_calls.load(Ordering::SeqCst), shutdowns + 1);
            assert_eq!(store.bind_calls.load(Ordering::SeqCst), 1);
            assert_eq!(store.get_session(&sid).unwrap().unwrap(), bound_before);
            assert_eq!(state.prompt_calls.load(Ordering::SeqCst), 0);
            assert_eq!(sink.appended_deltas.load(Ordering::SeqCst), 0);

            let persists = matches!(rejection, Rejection::PersistentPartial);
            let mut expected = before;
            if persists {
                expected.observed_permission_mode = Some("auto".into());
                expected.pending_override_permission_mode = None;
                *state.opened_initial_mode.lock().unwrap() = Some("auto".into());
            }
            assert_eq!(hub.session_configs()[&sid], expected);
            assert_eq!(*revisions.borrow(), rev_before + u64::from(persists));

            state.opened_caps_by_harness.lock().unwrap().clear();
            hub.resume_session_only(&sid).await.unwrap();
            assert_eq!(state.resume_calls.load(Ordering::SeqCst), 2);
            assert_eq!(state.set_config_calls.load(Ordering::SeqCst), set_calls + 1);
            assert_eq!(store.bind_calls.load(Ordering::SeqCst), 2);
            assert_eq!(
                *state.applied_configs.lock().unwrap(),
                [(
                    Some("gemini-2.5-flash".into()),
                    (!persists).then(|| "auto".into())
                )]
            );
            app.shutdown_sessions().await;
        }
    }

    #[derive(Clone, Copy, Debug)]
    enum ReadinessBindPath {
        StartupApplied,
        AfterOpen,
        Resume,
        ColdUpdate,
        ColdResumeUpdate,
    }

    async fn bind_readiness_attempt(
        path: ReadinessBindPath,
        owner: &mut IngressTestClient,
        sid: &str,
        request_id: &str,
    ) -> Result<(), ContractErrorCategory> {
        let payload = if matches!(
            path,
            ReadinessBindPath::ColdUpdate | ReadinessBindPath::ColdResumeUpdate
        ) {
            CommandPayload::SessionConfigUpdate(readiness_update(sid, None, Some("ask")))
        } else {
            first_permission_prompt(sid)
        };
        match owner.command(request_id, payload).await {
            CommandOutcome::Ok { .. } => Ok(()),
            CommandOutcome::Err { category, .. } => Err(category),
        }
    }

    #[allow(clippy::too_many_lines)]
    async fn verify_binding_publication(path: ReadinessBindPath, reject: bool) {
        let state = readiness_driver();
        let mut create = permission_request("driver", "auto");
        let resume = matches!(
            path,
            ReadinessBindPath::Resume | ReadinessBindPath::ColdResumeUpdate
        );
        let cold_update = matches!(
            path,
            ReadinessBindPath::ColdUpdate | ReadinessBindPath::ColdResumeUpdate
        );
        state.consume_initial.store(
            matches!(
                path,
                ReadinessBindPath::StartupApplied | ReadinessBindPath::ColdUpdate
            ),
            Ordering::SeqCst,
        );
        if cold_update {
            state
                .sources
                .lock()
                .unwrap()
                .insert("driver".into(), PermissionModeSource::Pending);
        }
        let store = Arc::new(SharedControlStore::default());
        let sink = Arc::new(TrackingSnapshotSink::default());
        let (app, mut owner) =
            discovery_client(state.clone(), store.clone(), sink.clone(), Arc::default()).await;
        if resume {
            create.model = None;
            create.permission_mode = None;
        }
        let sid = readiness_session(&mut owner, create).await;
        let hub = app.session_hub();
        if resume {
            hub.resume_session_only(&sid).await.unwrap();
            app.unload_session(&sid).await;
            hub.update_session_config(readiness_update(&sid, Some("custom/valid"), None))
                .await
                .unwrap();
        }
        let discovered = HarnessCapabilities {
            supports_fork: true,
            ..full_acp_caps()
        };
        state
            .opened_caps_by_harness
            .lock()
            .unwrap()
            .insert("driver".into(), discovered);

        let revisions = hub.subscribe_summary_revisions();
        let revision_before = *revisions.borrow();
        let config_before = hub.session_configs()[&sid].clone();
        let summary_before = hub.live_summaries()[&sid].clone();
        let row_before = store.get_session(&sid).unwrap().unwrap();
        let binds_before = store.bind_calls.load(Ordering::SeqCst);
        let shutdowns_before = state.shutdown_calls.load(Ordering::SeqCst);
        let (prompt_binding_tx, mut prompt_binding) = tokio::sync::oneshot::channel();
        if !cold_update {
            let app = Arc::downgrade(&app);
            let store = store.clone();
            let sink = sink.clone();
            let sid = sid.clone();
            let revisions = revisions.clone();
            *state.observe_next_prompt.lock().unwrap() = Some(Box::new(move || {
                let app = app.upgrade().unwrap();
                let hub = app.session_hub();
                let config = &hub.session_configs()[&sid];
                let summary = &hub.live_summaries()[&sid];
                assert_eq!(config.observed_model.as_deref(), Some("custom/valid"));
                assert_eq!(config.pending_override_model, None);
                assert!(summary.capabilities.as_ref().unwrap().supports_fork);
                assert!(summary.is_running);
                // 句柄进入提示时，连接就绪与轮次开始都已发布。
                assert_eq!(*revisions.borrow(), revision_before + 2);
                assert_eq!(sink.appended_deltas.load(Ordering::SeqCst), 1);
                let bound = store
                    .get_session(&sid)
                    .unwrap()
                    .unwrap()
                    .native_session_id
                    .unwrap();
                prompt_binding_tx.send(bound).unwrap();
            }));
        }
        let PendingBind {
            entered,
            release,
            completed,
        } = store.pause_next_bind();
        let (result, binding_id) = tokio::join!(
            bind_readiness_attempt(path, &mut owner, &sid, "readiness-attempt"),
            async {
                let binding_id = tokio::time::timeout(Duration::from_secs(3), entered)
                    .await
                    .unwrap()
                    .unwrap();
                if resume {
                    assert_eq!(
                        row_before.native_session_id.as_deref(),
                        Some(binding_id.as_str())
                    );
                }
                let followup = hub.resume_session_only(&sid);
                tokio::pin!(followup);
                if !reject {
                    std::future::poll_fn(|cx| {
                        assert!(std::future::Future::poll(followup.as_mut(), cx).is_pending());
                        std::task::Poll::Ready(())
                    })
                    .await;
                }
                let initial = match path {
                    ReadinessBindPath::Resume
                    | ReadinessBindPath::ColdUpdate
                    | ReadinessBindPath::ColdResumeUpdate => SessionOptionPatch::default(),
                    ReadinessBindPath::StartupApplied | ReadinessBindPath::AfterOpen => {
                        SessionOptionPatch {
                            model: Some("custom/valid".into()),
                            permission_mode: Some("auto".into()),
                            ..SessionOptionPatch::default()
                        }
                    }
                };
                assert_eq!(*state.starts.lock().unwrap(), [initial]);
                let applied = match path {
                    ReadinessBindPath::StartupApplied => None,
                    ReadinessBindPath::AfterOpen => {
                        Some((Some("custom/valid".into()), Some("auto".into())))
                    }
                    ReadinessBindPath::Resume => Some((Some("custom/valid".into()), None)),
                    ReadinessBindPath::ColdUpdate | ReadinessBindPath::ColdResumeUpdate => {
                        Some((Some("custom/valid".into()), Some("ask".into())))
                    }
                };
                assert_eq!(*state.applied_configs.lock().unwrap(), applied.as_slice());
                assert_eq!(
                    state.set_config_calls.load(Ordering::SeqCst),
                    usize::from(applied.is_some())
                );
                assert_eq!(state.prompt_calls.load(Ordering::SeqCst), 0);
                assert_eq!(sink.appended_deltas.load(Ordering::SeqCst), 0);
                assert_eq!(store.bind_calls.load(Ordering::SeqCst), binds_before + 1);
                assert_eq!(store.get_session(&sid).unwrap().unwrap(), row_before);
                assert_eq!(*revisions.borrow(), revision_before);
                assert_eq!(hub.session_configs()[&sid], config_before);
                assert_eq!(hub.live_summaries()[&sid], summary_before);
                let verdict = if reject {
                    Err(ControlStoreError::InvalidInput(
                        "test bind rejection".into(),
                    ))
                } else {
                    Ok(())
                };
                release.send(verdict).unwrap();
                completed.await.unwrap();
                if !reject {
                    followup.await.unwrap();
                }
                binding_id
            }
        );
        if reject {
            assert_eq!(result, Err(ContractErrorCategory::InvalidRequest));
            assert_eq!(
                state.shutdown_calls.load(Ordering::SeqCst),
                shutdowns_before + 1
            );
            assert_eq!(store.get_session(&sid).unwrap().unwrap(), row_before);
            assert_eq!(*revisions.borrow(), revision_before);
            assert_eq!(hub.session_configs()[&sid], config_before);
            assert_eq!(hub.live_summaries()[&sid], summary_before);
            assert_eq!(state.prompt_calls.load(Ordering::SeqCst), 0);
            assert_eq!(sink.appended_deltas.load(Ordering::SeqCst), 0);
            assert!(!sink.is_dirty(&sid));
            bind_readiness_attempt(path, &mut owner, &sid, "readiness-retry")
                .await
                .unwrap();
        } else {
            result.unwrap();
            assert_eq!(
                state.shutdown_calls.load(Ordering::SeqCst),
                shutdowns_before
            );
        }
        let bound = store
            .get_session(&sid)
            .unwrap()
            .unwrap()
            .native_session_id
            .unwrap();
        if resume || !reject {
            assert_eq!(bound, binding_id);
        } else {
            assert_ne!(bound, binding_id);
        }
        assert_eq!(
            state.resume_calls.load(Ordering::SeqCst),
            if resume { 1 + usize::from(reject) } else { 0 }
        );
        assert_eq!(
            store.bind_calls.load(Ordering::SeqCst),
            binds_before + 1 + usize::from(reject)
        );
        if cold_update {
            assert_eq!(*revisions.borrow(), revision_before + 1);
            assert_eq!(state.prompt_calls.load(Ordering::SeqCst), 0);
            assert_eq!(sink.appended_deltas.load(Ordering::SeqCst), 0);
        } else {
            assert_eq!(state.prompt_calls.load(Ordering::SeqCst), 1);
            assert_eq!(prompt_binding.try_recv().unwrap(), bound);
        }
        let config = &hub.session_configs()[&sid];
        assert_eq!(config.observed_model.as_deref(), Some("custom/valid"));
        assert_eq!(config.pending_override_model, None);
        let summary = &hub.live_summaries()[&sid];
        assert!(summary.capabilities.as_ref().unwrap().supports_fork);
        assert_eq!(
            summary.permission_mode.as_deref(),
            Some(if resume || cold_update { "ask" } else { "auto" })
        );
        app.shutdown_sessions().await;
    }

    #[tokio::test]
    async fn sess_068_definitive_binding_receipt_precedes_readiness_publication() {
        for path in [
            ReadinessBindPath::StartupApplied,
            ReadinessBindPath::AfterOpen,
            ReadinessBindPath::Resume,
            ReadinessBindPath::ColdUpdate,
            ReadinessBindPath::ColdResumeUpdate,
        ] {
            verify_binding_publication(path, false).await;
            verify_binding_publication(path, true).await;
        }
    }

    #[tokio::test]
    async fn sess_068_late_bind_receipt_cannot_publish_the_closed_connection() {
        let state = readiness_driver();
        let store = Arc::new(SharedControlStore::default());
        let sink = Arc::new(TrackingSnapshotSink::default());
        let (app, mut owner) =
            discovery_client(state.clone(), store.clone(), sink.clone(), Arc::default()).await;
        let sid = readiness_session(&mut owner, permission_request("driver", "auto")).await;
        let hub = app.session_hub();
        let revisions = hub.subscribe_summary_revisions();
        let before = *revisions.borrow();
        let config_before = hub.session_configs()[&sid].clone();
        let PendingBind {
            entered,
            release,
            completed,
        } = store.pause_next_bind();
        let attempt = hub.prompt_session(&sid, "first".into(), Vec::new(), "owner".into());
        tokio::pin!(attempt);
        let native_id = tokio::select! {
            result = &mut attempt => panic!("expected a pending binding: {result:?}"),
            result = tokio::time::timeout(Duration::from_secs(3), entered) => {
                result.unwrap().unwrap()
            }
        };
        assert!(matches!(
            tokio::time::timeout(Duration::from_secs(8), attempt)
                .await
                .unwrap(),
            Err(ContractErrorCategory::InternalUnavailable)
        ));
        assert_eq!(state.shutdown_calls.load(Ordering::SeqCst), 1);
        assert_eq!(state.prompt_calls.load(Ordering::SeqCst), 0);
        assert_eq!(sink.appended_deltas.load(Ordering::SeqCst), 0);
        assert_eq!(*revisions.borrow(), before);
        assert_eq!(hub.session_configs()[&sid], config_before);
        assert!(
            store
                .get_session(&sid)
                .unwrap()
                .unwrap()
                .native_session_id
                .is_none()
        );

        release.send(Ok(())).unwrap();
        completed.await.unwrap();
        assert_eq!(
            store
                .get_session(&sid)
                .unwrap()
                .unwrap()
                .native_session_id
                .as_deref(),
            Some(native_id.as_str())
        );
        assert_eq!(*revisions.borrow(), before);
        assert_eq!(hub.session_configs()[&sid], config_before);
        app.shutdown_sessions().await;
        assert_eq!(state.shutdown_calls.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn sess_068_queued_bind_is_cancelled_when_receipt_times_out() {
        tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .max_blocking_threads(1)
            .build()
            .unwrap()
            .block_on(async {
                let state = readiness_driver();
                let store = Arc::new(SharedControlStore::default());
                let sink = Arc::new(TrackingSnapshotSink::default());
                let (app, mut owner) =
                    discovery_client(state.clone(), store.clone(), sink.clone(), Arc::default())
                        .await;
                let sid = readiness_session(&mut owner, permission_request("driver", "auto")).await;
                let hub = app.session_hub();
                let revisions = hub.subscribe_summary_revisions();
                let before = *revisions.borrow();

                let (entered_tx, entered) = tokio::sync::oneshot::channel();
                let (release, release_rx) = std::sync::mpsc::sync_channel(1);
                let hold_worker = tokio::task::spawn_blocking(move || {
                    entered_tx.send(()).unwrap();
                    release_rx.recv().unwrap();
                });
                entered.await.unwrap();
                // 从执行体的提示入口触发，确保唯一阻塞线程只拦住绑定，不拦协议幂等读取。
                let attempt = hub.prompt_session(&sid, "first".into(), Vec::new(), "owner".into());
                let result = tokio::time::timeout(Duration::from_secs(8), attempt)
                    .await
                    .unwrap();
                assert!(matches!(
                    result,
                    Err(ContractErrorCategory::InternalUnavailable)
                ));
                assert_eq!(state.start_calls.load(Ordering::SeqCst), 1);
                assert_eq!(state.shutdown_calls.load(Ordering::SeqCst), 1);
                assert_eq!(store.bind_calls.load(Ordering::SeqCst), 0);
                assert_eq!(state.prompt_calls.load(Ordering::SeqCst), 0);
                assert_eq!(sink.appended_deltas.load(Ordering::SeqCst), 0);
                assert_eq!(*revisions.borrow(), before);

                release.send(()).unwrap();
                hold_worker.await.unwrap();
                tokio::task::spawn_blocking(|| ()).await.unwrap();
                assert_eq!(store.bind_calls.load(Ordering::SeqCst), 0);
                assert!(
                    store
                        .get_session(&sid)
                        .unwrap()
                        .unwrap()
                        .native_session_id
                        .is_none()
                );
                app.shutdown_sessions().await;
            });
    }

    #[tokio::test]
    async fn sess_060_previous_default_is_rechecked_against_the_opened_session() {
        use ContractErrorCategory::CapabilityUnsupported;

        let mut changed = full_acp_caps();
        changed.default_permission_mode = Some("auto".into());
        for (opened, failure, apply) in [
            (None, Some(CapabilityUnsupported), false),
            (Some(probed_pi_caps()), Some(CapabilityUnsupported), false),
            (
                Some(native_codex_caps()),
                Some(ContractErrorCategory::InvalidRequest),
                false,
            ),
            (Some(changed), None, true),
            (Some(full_acp_caps()), None, false),
        ] {
            let state = Arc::new(Cp01StubHarnessState::default());
            let store = Arc::new(SharedControlStore::default());
            let sink = Arc::new(TrackingSnapshotSink::default());
            let (app, mut owner) =
                discovery_client(state.clone(), store.clone(), sink.clone(), Arc::default()).await;
            state
                .sources
                .lock()
                .expect("source")
                .insert("driver".into(), PermissionModeSource::Confirmed);
            state
                .caps_by_harness
                .lock()
                .expect("history")
                .insert("driver".into(), full_acp_caps());
            if let Some(caps) = opened {
                state
                    .opened_caps_by_harness
                    .lock()
                    .expect("connection")
                    .insert("driver".into(), caps);
            }
            let mut request = permission_request("driver", "ask");
            request.model = None;
            let CommandOutcome::Ok {
                response: CommandResponse::SessionCreate(created),
            } = owner
                .command("new", CommandPayload::SessionCreate(request))
                .await
            else {
                panic!("creation")
            };
            let sid = created.session_id;
            let result = owner.command("prompt", first_permission_prompt(&sid)).await;
            if let Some(expected) = failure {
                assert!(
                    matches!(result, CommandOutcome::Err { category, .. } if category == expected),
                    "must reject before prompt: {result:?}"
                );
                assert_eq!(state.shutdown_calls.load(Ordering::SeqCst), 1);
                assert_eq!(state.prompt_calls.load(Ordering::SeqCst), 0);
                assert!(
                    store
                        .get_session(&sid)
                        .expect("read")
                        .expect("session")
                        .native_session_id
                        .is_none()
                );
                assert!(!sink.is_dirty(&sid));
            } else {
                assert!(matches!(result, CommandOutcome::Ok { .. }));
                assert_eq!(state.prompt_calls.load(Ordering::SeqCst), 1);
                let configs = app.session_hub().session_configs();
                assert_eq!(
                    configs[&sid].observed_permission_mode.as_deref(),
                    Some("ask")
                );
                assert!(configs[&sid].pending_override_permission_mode.is_none());
            }
            assert_eq!(
                *state.starts.lock().expect("starts"),
                [SessionOptionPatch::default()]
            );
            assert_eq!(
                state.set_config_calls.load(Ordering::SeqCst),
                usize::from(apply)
            );
            if apply {
                assert_eq!(
                    *state.applied_configs.lock().expect("applied"),
                    [(None, Some("ask".into()))]
                );
            }
            app.shutdown_sessions().await;
        }
    }

    #[tokio::test]
    async fn sess_060_missing_opened_permissions_never_use_catalog_or_history() {
        use ContractErrorCategory::{CapabilityUnsupported, InvalidRequest};
        for (source, opened, failure) in [
            (
                PermissionModeSource::Pending,
                None,
                Some(CapabilityUnsupported),
            ),
            (
                PermissionModeSource::Confirmed,
                None,
                Some(CapabilityUnsupported),
            ),
            (
                PermissionModeSource::Confirmed,
                Some(probed_pi_caps()),
                Some(CapabilityUnsupported),
            ),
            (
                PermissionModeSource::Confirmed,
                Some(native_codex_caps()),
                Some(InvalidRequest),
            ),
            (PermissionModeSource::Static, None, None),
        ] {
            let state = Arc::new(Cp01StubHarnessState::default());
            let store = Arc::new(SharedControlStore::default());
            let sink = Arc::new(TrackingSnapshotSink::default());
            let (app, mut owner) =
                discovery_client(state.clone(), store.clone(), sink.clone(), Arc::default()).await;
            state
                .sources
                .lock()
                .expect("source")
                .insert("driver".into(), source);
            state
                .caps_by_harness
                .lock()
                .expect("catalog")
                .insert("driver".into(), full_acp_caps());
            *state.opened_initial_mode.lock().expect("observed") = Some("auto".into());
            state.consume_initial.store(true, Ordering::SeqCst);
            if let Some(caps) = opened {
                state
                    .opened_caps_by_harness
                    .lock()
                    .expect("open")
                    .insert("driver".into(), caps);
            }
            let CommandOutcome::Ok {
                response: CommandResponse::SessionCreate(created),
            } = owner
                .command(
                    "create",
                    CommandPayload::SessionCreate(permission_request("driver", "auto")),
                )
                .await
            else {
                panic!("accepted by preflight")
            };
            let sid = created.session_id;
            let result = owner.command("wake", first_permission_prompt(&sid)).await;
            let started = state.starts.lock().expect("starts").clone();
            assert_eq!(started.len(), 1);
            assert_eq!(state.set_config_calls.load(Ordering::SeqCst), 0);
            let native = store
                .get_session(&sid)
                .expect("store")
                .expect("session")
                .native_session_id;
            if let Some(expected) = failure {
                assert!(
                    matches!(result, CommandOutcome::Err { category, .. } if category == expected)
                );
                assert!(started[0].is_empty());
                assert_eq!(state.shutdown_calls.load(Ordering::SeqCst), 1);
                assert_eq!(state.prompt_calls.load(Ordering::SeqCst), 0);
                assert!(native.is_none());
                assert!(!sink.is_dirty(&sid));
            } else {
                assert!(matches!(result, CommandOutcome::Ok { .. }));
                assert_eq!(started[0].permission_mode.as_deref(), Some("auto"));
                assert_eq!(state.prompt_calls.load(Ordering::SeqCst), 1);
                assert!(native.is_some());
            }
            app.shutdown_sessions().await;
        }
    }

    #[tokio::test]
    #[allow(clippy::too_many_lines)]
    async fn sess_033_create_init_config_rbac_zero_spawn_cold_echo_and_idempotency() {
        let store = Arc::new(SharedControlStore::default());
        let sink = Arc::new(TrackingSnapshotSink::default());
        let state = Arc::new(Cp01StubHarnessState::default());
        {
            let mut map = state.caps_by_harness.lock().expect("caps");
            map.insert("codex".to_owned(), native_codex_caps());
            map.insert("pi".to_owned(), probed_pi_caps());
            map.insert("agy".to_owned(), unprobed_acp_caps());
            state
                .sources
                .lock()
                .expect("sources")
                .insert("agy".into(), PermissionModeSource::Pending);
        }
        let wt_port = Arc::new(CountingWorktreePort::default());
        let (app, trust, registry) = setup_app(
            Arc::clone(&store),
            Arc::clone(&sink),
            Arc::clone(&state),
            Arc::clone(&wt_port),
        );
        let shutdown = CancellationToken::new();

        let mut owner = IngressTestClient::connect_local(
            Arc::clone(&app),
            Arc::clone(&registry),
            shutdown.clone(),
            ClientKind::LocalWorkbench,
        )
        .await;
        let mut observer = IngressTestClient::connect_local(
            Arc::clone(&app),
            Arc::clone(&registry),
            shutdown.clone(),
            ClientKind::LocalWorkbench,
        )
        .await;
        let mut admin = IngressTestClient::connect_local(
            Arc::clone(&app),
            Arc::clone(&registry),
            shutdown.clone(),
            ClientKind::LocalAdminCli,
        )
        .await;
        let mut remote = IngressTestClient::connect_remote(
            Arc::clone(&app),
            Arc::clone(&registry),
            &trust,
            shutdown.clone(),
            ClientKind::RemoteSessionClient,
            "cp01-remote-client",
        )
        .await;
        let mut notifier = IngressTestClient::connect_remote(
            Arc::clone(&app),
            Arc::clone(&registry),
            &trust,
            shutdown.clone(),
            ClientKind::RemoteNotifierRelay,
            "cp01-remote-notifier",
        )
        .await;

        observer.subscribe_sessions_summary("watch-s33").await;

        // 1. 权限矩阵：LocalAdmin 与 RemoteNotifier 一律返回 Unauthorized 且零落库/零 Worktree/零进程。
        let unauth_cmd = CommandPayload::SessionCreate(SessionCreateParams {
            workspace_path: "D:/repo-cp01".to_owned(),
            harness_id: "codex".to_owned(),
            title: None,
            model: Some("gpt-5.4-mini".to_owned()),
            permission_mode: Some("read-only".to_owned()),
            use_worktree: Some(true),
            base_branch: None,
            new_branch: Some("feat/unauth".to_owned()),
            session_options: std::collections::BTreeMap::new(),
        });
        assert!(matches!(
            admin.command("s33-unauth-adm", unauth_cmd.clone()).await,
            CommandOutcome::Err {
                category: ContractErrorCategory::Unauthorized,
                ..
            }
        ));
        assert!(matches!(
            notifier.command("s33-unauth-not", unauth_cmd).await,
            CommandOutcome::Err {
                category: ContractErrorCategory::Unauthorized,
                ..
            }
        ));
        assert_eq!(store.create_session_calls.load(Ordering::SeqCst), 0);
        assert_eq!(wt_port.prepare_calls.load(Ordering::SeqCst), 0);
        assert_eq!(state.start_calls.load(Ordering::SeqCst), 0);

        // 2. 失败前置校验（含 use_worktree: Some(true) 防假阳性）：零落库、零创建 Worktree、零启子进程。
        for (req_id, params, expected_err) in [
            (
                "bad-blank-model-codex",
                SessionCreateParams {
                    workspace_path: "D:/repo-cp01".to_owned(),
                    harness_id: "codex".to_owned(),
                    title: None,
                    model: Some("  \t ".to_owned()),
                    permission_mode: None,
                    use_worktree: Some(true),
                    base_branch: None,
                    new_branch: Some("feat/bad-1".to_owned()),
                    session_options: std::collections::BTreeMap::new(),
                },
                ContractErrorCategory::InvalidRequest,
            ),
            (
                "bad-blank-mode-acp",
                SessionCreateParams {
                    workspace_path: "D:/repo-cp01".to_owned(),
                    harness_id: "agy".to_owned(),
                    title: None,
                    model: None,
                    permission_mode: Some(String::new()),
                    use_worktree: None,
                    base_branch: None,
                    new_branch: None,
                    session_options: std::collections::BTreeMap::new(),
                },
                ContractErrorCategory::InvalidRequest,
            ),
            (
                "bad-invalid-model-codex",
                SessionCreateParams {
                    workspace_path: "D:/repo-cp01".to_owned(),
                    harness_id: "codex".to_owned(),
                    title: None,
                    model: Some("bad\nmodel".to_owned()),
                    permission_mode: None,
                    use_worktree: Some(true),
                    base_branch: None,
                    new_branch: Some("feat/bad-2".to_owned()),
                    session_options: std::collections::BTreeMap::new(),
                },
                ContractErrorCategory::InvalidRequest,
            ),
            (
                "bad-oob-mode-codex",
                SessionCreateParams {
                    workspace_path: "D:/repo-cp01".to_owned(),
                    harness_id: "codex".to_owned(),
                    title: None,
                    model: None,
                    permission_mode: Some("--yolo".to_owned()),
                    use_worktree: None,
                    base_branch: None,
                    new_branch: None,
                    session_options: std::collections::BTreeMap::new(),
                },
                ContractErrorCategory::InvalidRequest,
            ),
            (
                "bad-unsupported-pi-mode",
                SessionCreateParams {
                    workspace_path: "D:/repo-cp01".to_owned(),
                    harness_id: "pi".to_owned(),
                    title: None,
                    model: Some("claude-sonnet-4".to_owned()),
                    permission_mode: Some("read-only".to_owned()),
                    use_worktree: Some(true),
                    base_branch: None,
                    new_branch: Some("feat/bad-3".to_owned()),
                    session_options: std::collections::BTreeMap::new(),
                },
                ContractErrorCategory::CapabilityUnsupported,
            ),
            (
                "bad-unsupported-unknown-driver",
                SessionCreateParams {
                    workspace_path: "D:/repo-cp01".to_owned(),
                    harness_id: "unknown-drv".to_owned(),
                    title: None,
                    model: None,
                    permission_mode: Some("read-only".to_owned()),
                    use_worktree: None,
                    base_branch: None,
                    new_branch: None,
                    session_options: std::collections::BTreeMap::new(),
                },
                ContractErrorCategory::CapabilityUnsupported,
            ),
        ] {
            let outcome = owner
                .command(req_id, CommandPayload::SessionCreate(params))
                .await;
            assert!(
                matches!(outcome, CommandOutcome::Err { category, .. } if category == expected_err),
                "{req_id} got {outcome:?}"
            );
        }
        assert_eq!(store.create_session_calls.load(Ordering::SeqCst), 0);
        assert_eq!(wt_port.prepare_calls.load(Ordering::SeqCst), 0);
        assert_eq!(state.start_calls.load(Ordering::SeqCst), 0);
        assert_eq!(state.resume_calls.load(Ordering::SeqCst), 0);

        // 3. 合法创建：Codex（仅传 model 带首尾空白，permissionMode 回退默认）与未探测 StandardAcp（传双字段带空白）。
        let codex_create_cmd = CommandPayload::SessionCreate(SessionCreateParams {
            workspace_path: "D:/repo-cp01".to_owned(),
            harness_id: "codex".to_owned(),
            title: Some("Codex Init".to_owned()),
            model: Some(" gpt-5.4-mini ".to_owned()),
            permission_mode: None,
            use_worktree: None,
            base_branch: None,
            new_branch: None,
            session_options: std::collections::BTreeMap::new(),
        });
        let first_codex_outcome = owner
            .command("s33-ok-codex", codex_create_cmd.clone())
            .await;
        let codex_sid = match &first_codex_outcome {
            CommandOutcome::Ok {
                response: CommandResponse::SessionCreate(res),
            } => res.session_id.clone(),
            other => panic!("codex create failed: {other:?}"),
        };

        let (_, watch_after_codex) = observer
            .wait_watch_sessions(
                |items| {
                    items.iter().any(|s| {
                        s.session_id == codex_sid
                            && s.model.as_deref() == Some("gpt-5.4-mini")
                            && s.permission_mode.as_deref() == Some("workspace-write")
                    })
                },
                Duration::from_secs(2),
            )
            .await;
        assert!(watch_after_codex.iter().any(|s| s.session_id == codex_sid));

        let agy_create_cmd = CommandPayload::SessionCreate(SessionCreateParams {
            workspace_path: "D:/repo-cp01".to_owned(),
            harness_id: "agy".to_owned(),
            title: Some("Agy Init".to_owned()),
            model: Some(" gemini-2.5-pro ".to_owned()),
            permission_mode: Some(" ask ".to_owned()),
            use_worktree: None,
            base_branch: None,
            new_branch: None,
            session_options: std::collections::BTreeMap::new(),
        });
        let agy_sid = match remote.command("s33-ok-agy", agy_create_cmd).await {
            CommandOutcome::Ok {
                response: CommandResponse::SessionCreate(res),
            } => res.session_id,
            other => panic!("agy create failed: {other:?}"),
        };
        let _ = observer
            .wait_watch_sessions(
                |items| {
                    items.iter().any(|s| {
                        s.session_id == agy_sid
                            && s.model.as_deref() == Some("gemini-2.5-pro")
                            && s.permission_mode.as_deref() == Some("ask")
                    })
                },
                Duration::from_secs(2),
            )
            .await;

        // 全程零子进程拉起，且冷态与显式卸载 Actor 后 SessionList 均即时准确回显。
        assert_eq!(state.start_calls.load(Ordering::SeqCst), 0);
        assert_eq!(state.resume_calls.load(Ordering::SeqCst), 0);
        app.unload_session(&codex_sid).await;
        app.unload_session(&agy_sid).await;
        assert_eq!(app.active_session_count().await, 0);

        let CommandOutcome::Ok {
            response: CommandResponse::SessionList(listed),
        } = owner
            .command(
                "s33-list-unloaded",
                CommandPayload::SessionList(SessionListParams {
                    include_archived: false,
                }),
            )
            .await
        else {
            panic!("expected SessionList ok");
        };
        let codex_sum = listed
            .sessions
            .iter()
            .find(|s| s.session_id == codex_sid)
            .expect("codex summary");
        assert_eq!(codex_sum.model.as_deref(), Some("gpt-5.4-mini"));
        assert_eq!(
            codex_sum.permission_mode.as_deref(),
            Some("workspace-write")
        );
        let agy_sum = listed
            .sessions
            .iter()
            .find(|s| s.session_id == agy_sid)
            .expect("agy summary");
        assert_eq!(agy_sum.model.as_deref(), Some("gemini-2.5-pro"));
        assert_eq!(agy_sum.permission_mode.as_deref(), Some("ask"));

        // 4. Persistent 幂等重放（含共享持久 ControlStore 重建新 ControlPlaneApp）与同键异参冲突。
        let creates_before_replay = store.create_session_calls.load(Ordering::SeqCst);
        let replay_same = owner
            .command("s33-ok-codex", codex_create_cmd.clone())
            .await;
        assert_eq!(replay_same, first_codex_outcome);
        assert_eq!(
            store.create_session_calls.load(Ordering::SeqCst),
            creates_before_replay
        );

        let CommandPayload::SessionCreate(mut conflict_params) = codex_create_cmd else {
            unreachable!()
        };
        conflict_params.model = Some("gpt-5.4".to_owned());
        assert!(matches!(
            owner
                .command(
                    "s33-ok-codex",
                    CommandPayload::SessionCreate(conflict_params)
                )
                .await,
            CommandOutcome::Err {
                category: ContractErrorCategory::InvalidRequest,
                ..
            }
        ));

        shutdown.cancel();
        app.shutdown_sessions().await;

        // 跨控制面实例重建验证持久幂等重放仍命中且不二次建表。
        let (app2, _trust2, registry2) = setup_app(
            Arc::clone(&store),
            Arc::clone(&sink),
            Arc::clone(&state),
            Arc::clone(&wt_port),
        );
        let shutdown2 = CancellationToken::new();
        let mut owner2 = IngressTestClient::connect_local(
            Arc::clone(&app2),
            Arc::clone(&registry2),
            shutdown2.clone(),
            ClientKind::LocalWorkbench,
        )
        .await;
        let replay_restart = owner2
            .command(
                "s33-ok-codex",
                CommandPayload::SessionCreate(SessionCreateParams {
                    workspace_path: "D:/repo-cp01".to_owned(),
                    harness_id: "codex".to_owned(),
                    title: Some("Codex Init".to_owned()),
                    model: Some(" gpt-5.4-mini ".to_owned()),
                    permission_mode: None,
                    use_worktree: None,
                    base_branch: None,
                    new_branch: None,
                    session_options: std::collections::BTreeMap::new(),
                }),
            )
            .await;
        assert_eq!(replay_restart, first_codex_outcome);
        assert_eq!(
            store.create_session_calls.load(Ordering::SeqCst),
            creates_before_replay
        );
        shutdown2.cancel();
        app2.shutdown_sessions().await;
    }

    #[tokio::test]
    #[allow(clippy::too_many_lines)]
    async fn sess_034_first_wake_config_sync_unprobed_acp_recheck_and_atomic_cleanup() {
        let store = Arc::new(SharedControlStore::default());
        let sink = Arc::new(TrackingSnapshotSink::default());
        let state = Arc::new(Cp01StubHarnessState::default());
        {
            let mut map = state.caps_by_harness.lock().expect("caps");
            map.insert("codex".to_owned(), native_codex_caps());
            for id in ["acp-ok", "acp-nomode", "acp-badmodel"] {
                state
                    .sources
                    .lock()
                    .expect("sources")
                    .insert(id.into(), PermissionModeSource::Pending);
            }
            map.insert("acp-ok".to_owned(), unprobed_acp_caps());
            map.insert("acp-nomode".to_owned(), unprobed_acp_caps());
            map.insert("acp-badmodel".to_owned(), unprobed_acp_caps());
            let mut opened_map = state.opened_caps_by_harness.lock().expect("opened");
            opened_map.insert("acp-ok".to_owned(), full_acp_caps());
            opened_map.insert("acp-nomode".to_owned(), probed_pi_caps());
            opened_map.insert("acp-badmodel".to_owned(), full_acp_caps());
        }
        let wt_port = Arc::new(CountingWorktreePort::default());
        let (app, _trust, registry) = setup_app(
            Arc::clone(&store),
            Arc::clone(&sink),
            Arc::clone(&state),
            Arc::clone(&wt_port),
        );
        let shutdown = CancellationToken::new();
        let mut owner = IngressTestClient::connect_local(
            Arc::clone(&app),
            Arc::clone(&registry),
            shutdown.clone(),
            ClientKind::LocalWorkbench,
        )
        .await;
        let mut observer = IngressTestClient::connect_local(
            Arc::clone(&app),
            Arc::clone(&registry),
            shutdown.clone(),
            ClientKind::LocalWorkbench,
        )
        .await;
        observer.subscribe_sessions_summary("watch-s34").await;

        // 1. 首轮唤醒自动下发配置且 opened.initial_* 不覆写已选值（未选维度自然回填）。
        *state.opened_initial_model.lock().expect("im") = Some("gemini-2.5-pro".to_owned());
        *state.opened_initial_mode.lock().expect("ipm") = Some("auto".to_owned());
        let ok_sid = match owner
            .command(
                "s34-mk-ok",
                CommandPayload::SessionCreate(SessionCreateParams {
                    workspace_path: "D:/repo-cp01-34".to_owned(),
                    harness_id: "acp-ok".to_owned(),
                    title: None,
                    model: Some("gemini-2.5-flash".to_owned()),
                    permission_mode: None,
                    use_worktree: None,
                    base_branch: None,
                    new_branch: None,
                    session_options: std::collections::BTreeMap::new(),
                }),
            )
            .await
        {
            CommandOutcome::Ok {
                response: CommandResponse::SessionCreate(res),
            } => res.session_id,
            other => panic!("create acp-ok failed: {other:?}"),
        };
        assert!(matches!(
            owner
                .command(
                    "s34-wake-ok",
                    CommandPayload::SessionPrompt(SessionPromptParams {
                        session_id: ok_sid.clone(),
                        text: "hello".to_owned(),
                        attachment_blob_ids: Vec::new(),
                        effort: None,
                        turn_options: std::collections::BTreeMap::new(),
                    }),
                )
                .await,
            CommandOutcome::Ok { .. }
        ));
        assert_eq!(
            state.applied_configs.lock().expect("app").as_slice(),
            &[(Some("gemini-2.5-flash".to_owned()), None)]
        );
        let CommandOutcome::Ok {
            response: CommandResponse::SessionList(list_ok),
        } = owner
            .command(
                "s34-list-ok",
                CommandPayload::SessionList(SessionListParams {
                    include_archived: false,
                }),
            )
            .await
        else {
            panic!("expected SessionList");
        };
        let ok_item = list_ok
            .sessions
            .iter()
            .find(|s| s.session_id == ok_sid)
            .expect("ok item");
        assert_eq!(ok_item.model.as_deref(), Some("gemini-2.5-flash"));
        assert_eq!(ok_item.permission_mode.as_deref(), Some("auto"));

        // 2(a). 未探测 StandardAcp 握手后发现 permission_modes 为空 -> CapabilityUnsupported + 原子回收 + 零脏绑/零脏写。
        let nomode_sid = match owner
            .command(
                "s34-mk-nomode",
                CommandPayload::SessionCreate(SessionCreateParams {
                    workspace_path: "D:/repo-cp01-34".to_owned(),
                    harness_id: "acp-nomode".to_owned(),
                    title: None,
                    model: Some("claude-sonnet-4".to_owned()),
                    permission_mode: Some("read-only".to_owned()),
                    use_worktree: None,
                    base_branch: None,
                    new_branch: None,
                    session_options: std::collections::BTreeMap::new(),
                }),
            )
            .await
        {
            CommandOutcome::Ok {
                response: CommandResponse::SessionCreate(res),
            } => res.session_id,
            other => panic!("create nomode failed: {other:?}"),
        };
        let prompts_before = state.prompt_calls.load(Ordering::SeqCst);
        let shutdowns_before = state.shutdown_calls.load(Ordering::SeqCst);
        let set_calls_before = state.set_config_calls.load(Ordering::SeqCst);
        assert!(matches!(
            owner
                .command(
                    "s34-wake-nomode",
                    CommandPayload::SessionPrompt(SessionPromptParams {
                        session_id: nomode_sid.clone(),
                        text: "must-fail".to_owned(),
                        attachment_blob_ids: Vec::new(),
                        effort: None,
                        turn_options: std::collections::BTreeMap::new(),
                    }),
                )
                .await,
            CommandOutcome::Err {
                category: ContractErrorCategory::CapabilityUnsupported,
                ..
            }
        ));
        assert_eq!(
            state.shutdown_calls.load(Ordering::SeqCst),
            shutdowns_before + 1
        );
        assert_eq!(state.prompt_calls.load(Ordering::SeqCst), prompts_before);
        assert_eq!(
            state.set_config_calls.load(Ordering::SeqCst),
            set_calls_before
        );
        assert_eq!(
            store
                .get_session(&nomode_sid)
                .expect("get")
                .and_then(|r| r.native_session_id),
            None
        );
        assert!(!sink.is_dirty(&nomode_sid));

        // 2(b). 未探测 StandardAcp 握手后发现所选 permission_mode 越界 -> InvalidRequest + 原子回收 + 零脏绑，随后用 session_config_update 修复无死锁。
        let badmodel_sid = match owner
            .command(
                "s34-mk-badmode",
                CommandPayload::SessionCreate(SessionCreateParams {
                    workspace_path: "D:/repo-cp01-34".to_owned(),
                    harness_id: "acp-badmodel".to_owned(),
                    title: None,
                    model: Some("gemini-2.5-pro".to_owned()),
                    permission_mode: Some("invalid-acp-mode".to_owned()),
                    use_worktree: None,
                    base_branch: None,
                    new_branch: None,
                    session_options: std::collections::BTreeMap::new(),
                }),
            )
            .await
        {
            CommandOutcome::Ok {
                response: CommandResponse::SessionCreate(res),
            } => res.session_id,
            other => panic!("create badmode failed: {other:?}"),
        };
        let starts_before = state.start_calls.load(Ordering::SeqCst);
        let shutdowns_before_bad = state.shutdown_calls.load(Ordering::SeqCst);
        assert!(matches!(
            owner
                .command(
                    "s34-wake-badmode",
                    CommandPayload::SessionPrompt(SessionPromptParams {
                        session_id: badmodel_sid.clone(),
                        text: "must-fail-oob".to_owned(),
                        attachment_blob_ids: Vec::new(),
                        effort: None,
                        turn_options: std::collections::BTreeMap::new(),
                    }),
                )
                .await,
            CommandOutcome::Err {
                category: ContractErrorCategory::InvalidRequest,
                ..
            }
        ));
        assert_eq!(state.start_calls.load(Ordering::SeqCst), starts_before + 1);
        assert_eq!(
            state.shutdown_calls.load(Ordering::SeqCst),
            shutdowns_before_bad + 1
        );
        assert_eq!(state.prompt_calls.load(Ordering::SeqCst), prompts_before);
        assert_eq!(
            store
                .get_session(&badmodel_sid)
                .expect("get")
                .and_then(|r| r.native_session_id),
            None
        );
        assert!(!sink.is_dirty(&badmodel_sid));

        // 验证未残留半初始化句柄：先消耗之前创建时发出的旧快照，再通过 session_config_update
        // 修复为合法权限模式，验证重新 start_session 且仅调用一次 set_session_config，
        // 期间收到的 WatchTopic::SessionsSummary 无旧坏值中间脉冲。
        let _ = observer
            .wait_watch_sessions(
                |items| {
                    items.iter().any(|s| {
                        s.session_id == badmodel_sid
                            && s.permission_mode.as_deref() == Some("invalid-acp-mode")
                    })
                },
                Duration::from_secs(2),
            )
            .await;
        observer.drain_pending_watch_sessions().await;
        state.applied_configs.lock().expect("app").clear();
        let set_calls_before_fix = state.set_config_calls.load(Ordering::SeqCst);
        let fix_outcome = owner
            .command(
                "s34-fix-badmode",
                CommandPayload::SessionConfigUpdate(SessionConfigUpdateParams {
                    session_id: badmodel_sid.clone(),
                    model: None,
                    permission_mode: Some("ask".to_owned()),
                    session_options: std::collections::BTreeMap::new(),
                }),
            )
            .await;
        match fix_outcome {
            CommandOutcome::Ok {
                response: CommandResponse::SessionConfigUpdate(sum),
            } => {
                assert_eq!(sum.session_id, badmodel_sid);
                let CommandOutcome::Ok {
                    response: CommandResponse::SessionList(rows),
                } = owner
                    .command(
                        "read-after-fix",
                        CommandPayload::SessionList(auriga_protocol::SessionListParams::default()),
                    )
                    .await
                else {
                    panic!("expected list")
                };
                let sum = rows
                    .sessions
                    .iter()
                    .find(|row| row.session_id == badmodel_sid)
                    .unwrap();
                assert_eq!(sum.model.as_deref(), Some("gemini-2.5-pro"));
                assert_eq!(sum.permission_mode.as_deref(), Some("ask"));
            }
            other => panic!("expected fix SessionConfigUpdate ok, got {other:?}"),
        }
        assert_eq!(state.start_calls.load(Ordering::SeqCst), starts_before + 2);
        assert_eq!(
            state.set_config_calls.load(Ordering::SeqCst),
            set_calls_before_fix + 1
        );
        assert_eq!(
            state.applied_configs.lock().expect("app").as_slice(),
            &[(Some("gemini-2.5-pro".to_owned()), Some("ask".to_owned()))]
        );
        // 检查期间收到的 WatchUpdate，绝不能出现带旧坏值 invalid-acp-mode 的中间脉冲。
        let (_, watch_fixed) = observer
            .wait_watch_sessions(
                |items| {
                    items.iter().any(|s| {
                        s.session_id == badmodel_sid && s.permission_mode.as_deref() == Some("ask")
                    })
                },
                Duration::from_secs(2),
            )
            .await;
        assert!(watch_fixed.iter().any(|s| s.session_id == badmodel_sid));
        assert!(
            !observer.buffered_watch_sessions.iter().any(|(_, items)| {
                items.iter().any(|s| {
                    s.session_id == badmodel_sid
                        && s.permission_mode.as_deref() == Some("invalid-acp-mode")
                })
            }),
            "must not emit intermediate WatchUpdate with stale invalid permission_mode"
        );
        assert!(matches!(
            owner
                .command(
                    "s34-wake-fixed",
                    CommandPayload::SessionPrompt(SessionPromptParams {
                        session_id: badmodel_sid.clone(),
                        text: "now-works".to_owned(),
                        attachment_blob_ids: Vec::new(),
                        effort: None,
                        turn_options: std::collections::BTreeMap::new(),
                    }),
                )
                .await,
            CommandOutcome::Ok { .. }
        ));
        assert_eq!(
            state.prompt_calls.load(Ordering::SeqCst),
            prompts_before + 1
        );

        // 2(c). set_session_config 下发失败时同样原子回收句柄、零脏绑与零脏写。
        *state.fail_set_config_with.lock().expect("fail") =
            Some(ContractErrorCategory::InternalUnavailable);
        let codex_fail_sid = match owner
            .command(
                "s34-mk-setfail",
                CommandPayload::SessionCreate(SessionCreateParams {
                    workspace_path: "D:/repo-cp01-34".to_owned(),
                    harness_id: "codex".to_owned(),
                    title: None,
                    model: Some("gpt-5.4-mini".to_owned()),
                    permission_mode: Some("read-only".to_owned()),
                    use_worktree: None,
                    base_branch: None,
                    new_branch: None,
                    session_options: std::collections::BTreeMap::new(),
                }),
            )
            .await
        {
            CommandOutcome::Ok {
                response: CommandResponse::SessionCreate(res),
            } => res.session_id,
            other => panic!("create setfail failed: {other:?}"),
        };
        let shutdowns_before_setfail = state.shutdown_calls.load(Ordering::SeqCst);
        let prompts_before_setfail = state.prompt_calls.load(Ordering::SeqCst);
        assert!(matches!(
            owner
                .command(
                    "s34-wake-setfail",
                    CommandPayload::SessionPrompt(SessionPromptParams {
                        session_id: codex_fail_sid.clone(),
                        text: "must-not-run".to_owned(),
                        attachment_blob_ids: Vec::new(),
                        effort: None,
                        turn_options: std::collections::BTreeMap::new(),
                    }),
                )
                .await,
            CommandOutcome::Err {
                category: ContractErrorCategory::InternalUnavailable,
                ..
            }
        ));
        assert_eq!(
            state.shutdown_calls.load(Ordering::SeqCst),
            shutdowns_before_setfail + 1
        );
        assert_eq!(
            state.prompt_calls.load(Ordering::SeqCst),
            prompts_before_setfail
        );
        assert_eq!(
            store
                .get_session(&codex_fail_sid)
                .expect("get")
                .and_then(|r| r.native_session_id),
            None
        );
        assert!(!sink.is_dirty(&codex_fail_sid));

        shutdown.cancel();
        app.shutdown_sessions().await;
    }

    #[tokio::test]
    #[allow(clippy::too_many_lines)]
    async fn prot_037_session_create_init_config_auth_validation_and_stub_fallback() {
        let store = Arc::new(SharedControlStore::default());
        let sink = Arc::new(TrackingSnapshotSink::default());
        let state = Arc::new(Cp01StubHarnessState::default());
        // 显式置入 Native（已知候选）与 default 空能力（未声明能力窄端口兜底）。
        state
            .caps_by_harness
            .lock()
            .expect("caps")
            .insert("codex".to_owned(), native_codex_caps());
        let wt_port = Arc::new(CountingWorktreePort::default());
        let (app, trust, _registry) = setup_app(store, sink, state, wt_port);

        let owner_grant = trust
            .admit_local(
                &HelloFrame::current(ClientKind::LocalWorkbench),
                &LocalPeerEvidence::InProcessChannel,
            )
            .unwrap_or_else(|e| unreachable!("{e:?}"));
        let admin_grant = trust
            .admit_local(
                &HelloFrame::current(ClientKind::LocalAdminCli),
                &LocalPeerEvidence::OsPeerCredential(super::owner()),
            )
            .unwrap_or_else(|e| unreachable!("{e:?}"));
        let remote_grant = trust
            .admit_remote(
                &HelloFrame::current(ClientKind::RemoteSessionClient),
                &super::assertion("cp01-remote-client", "valid-jws"),
            )
            .unwrap_or_else(|e| unreachable!("{e:?}"));
        let notifier_grant = trust
            .admit_remote(
                &HelloFrame::current(ClientKind::RemoteNotifierRelay),
                &super::assertion("cp01-remote-notifier", "valid-jws"),
            )
            .unwrap_or_else(|e| unreachable!("{e:?}"));

        // 1. 越权角色拦截。
        let init_cmd = CommandPayload::SessionCreate(SessionCreateParams {
            workspace_path: "D:/repo-p37".to_owned(),
            harness_id: "codex".to_owned(),
            title: Some("秘密标题_SENTINEL".to_owned()),
            model: Some(" gpt-5.4-mini ".to_owned()),
            permission_mode: Some(" read-only ".to_owned()),
            use_worktree: None,
            base_branch: None,
            new_branch: None,
            session_options: std::collections::BTreeMap::new(),
        });
        for (tag, g) in [("adm", &admin_grant), ("not", &notifier_grant)] {
            assert!(matches!(
                app.execute_idempotent_command(g, &format!("p37-unauth-{tag}"), init_cmd.clone())
                    .await,
                CommandOutcome::Err {
                    category: ContractErrorCategory::Unauthorized,
                    ..
                }
            ));
        }

        // 2. 默认空能力窄端口精确兜底返回 CapabilityUnsupported，空白参数返回 InvalidRequest。
        assert!(matches!(
            app.execute_idempotent_command(
                &owner_grant,
                "p37-stub-unsup",
                CommandPayload::SessionCreate(SessionCreateParams {
                    workspace_path: "D:/repo-p37".to_owned(),
                    harness_id: "stub-unknown".to_owned(),
                    title: None,
                    model: None,
                    permission_mode: Some("read-only".to_owned()),
                    use_worktree: None,
                    base_branch: None,
                    new_branch: None,
                    session_options: std::collections::BTreeMap::new(),
                }),
            )
            .await,
            CommandOutcome::Err {
                category: ContractErrorCategory::CapabilityUnsupported,
                ..
            }
        ));
        assert!(matches!(
            app.execute_idempotent_command(
                &owner_grant,
                "p37-blank",
                CommandPayload::SessionCreate(SessionCreateParams {
                    workspace_path: "D:/repo-p37".to_owned(),
                    harness_id: "codex".to_owned(),
                    title: None,
                    model: Some("  ".to_owned()),
                    permission_mode: None,
                    use_worktree: None,
                    base_branch: None,
                    new_branch: None,
                    session_options: std::collections::BTreeMap::new(),
                }),
            )
            .await,
            CommandOutcome::Err {
                category: ContractErrorCategory::InvalidRequest,
                ..
            }
        ));

        // 3. RemoteClient 合法携带初始配置创建并验证 SessionSummary 精确回显。
        let ok = app
            .execute_idempotent_command(&remote_grant, "p37-rem-ok", init_cmd)
            .await;
        let sid = match ok {
            CommandOutcome::Ok {
                response: CommandResponse::SessionCreate(res),
            } => res.session_id,
            other => panic!("remote create failed: {other:?}"),
        };
        let CommandOutcome::Ok {
            response: CommandResponse::SessionList(list),
        } = app
            .execute_idempotent_command(
                &owner_grant,
                "p37-list",
                CommandPayload::SessionList(SessionListParams {
                    include_archived: false,
                }),
            )
            .await
        else {
            panic!("expected SessionList");
        };
        let summary = list
            .sessions
            .iter()
            .find(|s| s.session_id == sid)
            .expect("summary");
        assert_eq!(summary.model.as_deref(), Some("gpt-5.4-mini"));
        assert_eq!(summary.permission_mode.as_deref(), Some("read-only"));

        app.shutdown_sessions().await;
    }

    #[tokio::test]
    #[allow(clippy::too_many_lines)]
    async fn sess_issue359_session_create_returns_granular_sanitized_errors() {
        use crate::domain::session_hub::{
            WorkspacePathError, lexical_canonicalize_workspace_path_detailed,
        };
        use crate::ports::control_store::{
            ApprovalAuditRecord, ControlBackupMetadata, ControlStoreError, NodeIdentityRecord,
            PairedDeviceRecord, PairedDeviceWrite, PersistentIdempotencyEntry,
            PersistentIdempotencyLookup, PushTargetRecord, StoreReadiness, TrustRecordSignFn,
            WorkspaceRecord,
        };
        use crate::ports::harness::HarnessAvailabilityError;
        use crate::ports::worktree::{WorktreePort, WorktreePortError, WorktreePrepared};

        async fn assert_create_err(
            app: &ControlPlaneApp,
            grant: &crate::domain::trust::ConnectionGrant,
            req_id: &str,
            params: SessionCreateParams,
            expected_cat: ContractErrorCategory,
            expected_substr: &str,
        ) {
            let outcome = app
                .execute_idempotent_command(grant, req_id, CommandPayload::SessionCreate(params))
                .await;
            match outcome {
                CommandOutcome::Err { category, message } => {
                    assert_eq!(category, expected_cat, "unexpected category for {req_id}");
                    assert_ne!(message, "创建会话失败", "不得返回笼统默认错误 ({req_id})");
                    assert!(
                        message.contains(expected_substr),
                        "{req_id} message `{message}` must contain `{expected_substr}`"
                    );
                    assert!(
                        !message.contains("sk-secret-token-9999") && !message.contains("/private/"),
                        "{req_id} message `{message}` leaked sensitive data"
                    );
                }
                other @ CommandOutcome::Ok { .. } => {
                    panic!("expected CommandOutcome::Err for {req_id}, got {other:?}")
                }
            }
        }

        struct GranularHarnessPort {
            availability: Mutex<HashMap<String, Result<(), HarnessAvailabilityError>>>,
            caps: Mutex<HashMap<String, HarnessCapabilities>>,
        }

        impl HarnessPort for GranularHarnessPort {
            fn check_session_create_availability<'a>(
                &'a self,
                harness_id: &'a str,
            ) -> BoxFuture<'a, Result<(), HarnessAvailabilityError>> {
                let res = self
                    .availability
                    .lock()
                    .ok()
                    .and_then(|m| m.get(harness_id).copied())
                    .unwrap_or(Ok(()));
                Box::pin(async move { res })
            }

            fn capabilities(&self, harness_id: &str) -> BoxFuture<'_, HarnessCapabilities> {
                let caps = self
                    .caps
                    .lock()
                    .ok()
                    .and_then(|m| m.get(harness_id).cloned())
                    .unwrap_or_default();
                Box::pin(async move { caps })
            }

            fn start_session(
                &self,
                _spec: HarnessLaunchSpec,
            ) -> BoxFuture<'_, Result<OpenedHarnessSession, ContractErrorCategory>> {
                Box::pin(async { Err(ContractErrorCategory::InternalUnavailable) })
            }

            fn resume_session(
                &self,
                _spec: HarnessLaunchSpec,
                _native_session_id: String,
            ) -> BoxFuture<'_, Result<OpenedHarnessSession, ContractErrorCategory>> {
                Box::pin(async { Err(ContractErrorCategory::InternalUnavailable) })
            }
        }

        struct GranularWorktreePort {
            enabled: bool,
            next_err: Mutex<Option<WorktreePortError>>,
            prepare_calls: AtomicUsize,
        }

        impl WorktreePort for GranularWorktreePort {
            fn is_enabled(&self) -> bool {
                self.enabled
            }

            fn prepare_worktree(
                &self,
                req: WorktreeCreateRequest,
            ) -> BoxFuture<'_, Result<WorktreePrepared, ContractErrorCategory>> {
                Box::pin(async move {
                    self.prepare_worktree_detailed(req)
                        .await
                        .map_err(WorktreePortError::category)
                })
            }

            fn prepare_worktree_detailed(
                &self,
                _req: WorktreeCreateRequest,
            ) -> BoxFuture<'_, Result<WorktreePrepared, WorktreePortError>> {
                self.prepare_calls.fetch_add(1, Ordering::SeqCst);
                let err = self
                    .next_err
                    .lock()
                    .ok()
                    .and_then(|mut g| g.take())
                    .unwrap_or(WorktreePortError::ExecutionFailed);
                Box::pin(async move { Err(err) })
            }

            fn remove_worktree<'a>(
                &'a self,
                _canonical_worktree_path: &'a str,
            ) -> BoxFuture<'a, Result<bool, ContractErrorCategory>> {
                Box::pin(async { Ok(true) })
            }
        }

        struct FaultyControlStore {
            inner: SharedControlStore,
            create_err: Mutex<Option<ControlStoreError>>,
        }

        impl ControlStore for FaultyControlStore {
            fn readiness(&self) -> Result<StoreReadiness, ContractErrorCategory> {
                self.inner.readiness()
            }
            fn register_workspace(
                &self,
                record: WorkspaceRecord,
            ) -> Result<WorkspaceRecord, ControlStoreError> {
                self.inner.register_workspace(record)
            }
            fn get_workspace(
                &self,
                workspace_id: &str,
            ) -> Result<Option<WorkspaceRecord>, ControlStoreError> {
                self.inner.get_workspace(workspace_id)
            }
            fn list_workspaces(&self) -> Result<Vec<WorkspaceRecord>, ControlStoreError> {
                self.inner.list_workspaces()
            }
            fn create_session(
                &self,
                record: SessionRecord,
            ) -> Result<SessionRecord, ControlStoreError> {
                if let Some(err) = self.create_err.lock().ok().and_then(|mut g| g.take()) {
                    return Err(err);
                }
                self.inner.create_session(record)
            }
            fn get_session(
                &self,
                session_id: &str,
            ) -> Result<Option<SessionRecord>, ControlStoreError> {
                self.inner.get_session(session_id)
            }
            fn list_sessions(
                &self,
                include_archived: bool,
            ) -> Result<Vec<SessionRecord>, ControlStoreError> {
                self.inner.list_sessions(include_archived)
            }
            fn update_session_title(
                &self,
                session_id: &str,
                title: Option<String>,
                updated_at_ms: i64,
            ) -> Result<SessionRecord, ControlStoreError> {
                self.inner
                    .update_session_title(session_id, title, updated_at_ms)
            }
            fn bind_native_session_id(
                &self,
                session_id: &str,
                native_session_id: &str,
                updated_at_ms: i64,
            ) -> Result<SessionRecord, ControlStoreError> {
                self.inner
                    .bind_native_session_id(session_id, native_session_id, updated_at_ms)
            }
            fn has_persistent_key(
                &self,
                client: &str,
                request: &str,
                now: i64,
                window: i64,
            ) -> Result<bool, ControlStoreError> {
                self.inner.has_persistent_key(client, request, now, window)
            }
            fn check_persistent_idempotency(
                &self,
                client_id: &str,
                request_id: &str,
                fingerprint: &str,
                now_ms: i64,
                window_ms: i64,
            ) -> Result<PersistentIdempotencyLookup, ControlStoreError> {
                self.inner.check_persistent_idempotency(
                    client_id,
                    request_id,
                    fingerprint,
                    now_ms,
                    window_ms,
                )
            }
            fn record_persistent_idempotency(
                &self,
                entry: PersistentIdempotencyEntry,
                max_per_client: usize,
                prune_before_ms: i64,
            ) -> Result<(), ControlStoreError> {
                self.inner
                    .record_persistent_idempotency(entry, max_per_client, prune_before_ms)
            }
            fn record_approval_audit(
                &self,
                record: ApprovalAuditRecord,
            ) -> Result<(), ControlStoreError> {
                self.inner.record_approval_audit(record)
            }
            fn finalize_approval_audit(
                &self,
                session_id: &str,
                approval_id: &str,
                committed: bool,
            ) -> Result<(), ControlStoreError> {
                self.inner
                    .finalize_approval_audit(session_id, approval_id, committed)
            }
            fn list_approval_audits(
                &self,
                session_id: &str,
            ) -> Result<Vec<ApprovalAuditRecord>, ControlStoreError> {
                self.inner.list_approval_audits(session_id)
            }
            fn set_session_archived(
                &self,
                session_id: &str,
                archived: bool,
                updated_at_ms: i64,
            ) -> Result<SessionRecord, ControlStoreError> {
                self.inner
                    .set_session_archived(session_id, archived, updated_at_ms)
            }
            fn mark_session_worktree_cleaned(
                &self,
                session_id: &str,
                cleaned: bool,
                updated_at_ms: i64,
            ) -> Result<SessionRecord, ControlStoreError> {
                self.inner
                    .mark_session_worktree_cleaned(session_id, cleaned, updated_at_ms)
            }
            fn delete_session_hard(&self, session_id: &str) -> Result<bool, ControlStoreError> {
                self.inner.delete_session_hard(session_id)
            }
            fn find_session_by_native_id(
                &self,
                workspace_id: &str,
                harness_id: &str,
                native_session_id: &str,
            ) -> Result<Option<SessionRecord>, ControlStoreError> {
                self.inner
                    .find_session_by_native_id(workspace_id, harness_id, native_session_id)
            }
            fn get_or_init_node_identity(
                &self,
                default_node_id: &str,
                default_fingerprint: &str,
                now_ms: i64,
            ) -> Result<NodeIdentityRecord, ControlStoreError> {
                self.inner
                    .get_or_init_node_identity(default_node_id, default_fingerprint, now_ms)
            }
            fn rotate_node_identity_and_clear_paired_devices(
                &self,
                new_node_id: &str,
                new_fingerprint: &str,
                now_ms: i64,
            ) -> Result<NodeIdentityRecord, ControlStoreError> {
                self.inner.rotate_node_identity_and_clear_paired_devices(
                    new_node_id,
                    new_fingerprint,
                    now_ms,
                )
            }
            fn upsert_paired_device_record(
                &self,
                record: PairedDeviceRecord,
            ) -> Result<(), ControlStoreError> {
                self.inner.upsert_paired_device_record(record)
            }
            fn list_paired_device_records(
                &self,
            ) -> Result<Vec<PairedDeviceRecord>, ControlStoreError> {
                self.inner.list_paired_device_records()
            }
            fn approve_or_repair_device_record(
                &self,
                write: PairedDeviceWrite,
                sign_fn: TrustRecordSignFn,
            ) -> Result<PairedDeviceRecord, ControlStoreError> {
                self.inner.approve_or_repair_device_record(write, sign_fn)
            }
            fn revoke_paired_device_record(
                &self,
                device_id: &str,
                updated_at_ms: i64,
                sign_fn: TrustRecordSignFn,
            ) -> Result<Option<PairedDeviceRecord>, ControlStoreError> {
                self.inner
                    .revoke_paired_device_record(device_id, updated_at_ms, sign_fn)
            }
            fn backup_online_to_path(
                &self,
                dest_sqlite_path: &Path,
            ) -> Result<ControlBackupMetadata, ControlStoreError> {
                self.inner.backup_online_to_path(dest_sqlite_path)
            }
            fn upsert_push_target_record(
                &self,
                record: PushTargetRecord,
            ) -> Result<PushTargetRecord, ControlStoreError> {
                self.inner.upsert_push_target_record(record)
            }
            fn delete_push_target_for_client(
                &self,
                client_device_id: &str,
            ) -> Result<Option<String>, ControlStoreError> {
                self.inner.delete_push_target_for_client(client_device_id)
            }
            fn list_push_target_records(&self) -> Result<Vec<PushTargetRecord>, ControlStoreError> {
                self.inner.list_push_target_records()
            }
        }

        let store = Arc::new(FaultyControlStore {
            inner: SharedControlStore::default(),
            create_err: Mutex::new(None),
        });
        let sink = Arc::new(TrackingSnapshotSink::default());
        let wt_port = Arc::new(GranularWorktreePort {
            enabled: true,
            next_err: Mutex::new(None),
            prepare_calls: AtomicUsize::new(0),
        });
        let harness = Arc::new(GranularHarnessPort {
            availability: Mutex::new(HashMap::from([
                (
                    "disabled-h".to_owned(),
                    Err(HarnessAvailabilityError::Disabled),
                ),
                (
                    "notready-h".to_owned(),
                    Err(HarnessAvailabilityError::NotReady),
                ),
                (
                    "unsup-h".to_owned(),
                    Err(HarnessAvailabilityError::Unsupported),
                ),
                (
                    "unavail-h".to_owned(),
                    Err(HarnessAvailabilityError::Unavailable),
                ),
            ])),
            caps: Mutex::new(HashMap::from([
                ("codex".to_owned(), native_codex_caps()),
                (
                    "pi".to_owned(),
                    HarnessCapabilities {
                        driver_track: DriverTrackWire::StandardAcp,
                        models: vec!["claude-sonnet-4".to_owned()],
                        default_model: Some("claude-sonnet-4".to_owned()),
                        permission_modes: Vec::new(),
                        ..HarnessCapabilities::default()
                    },
                ),
            ])),
        });

        let trust = Arc::new(TrustGate::new(
            77,
            super::owner(),
            Box::new(super::FixedJwsVerifier),
        ));
        let mut cfg = AppConfig::new("node-issue359");
        cfg.worktree_port = Arc::clone(&wt_port) as Arc<dyn WorktreePort>;
        cfg.workspace_canonicalizer = Arc::new(|raw: &str| {
            let trimmed = raw.trim();
            if trimmed == "/private/missing/sk-secret-token-9999" {
                return Err(WorkspacePathError::NotFound);
            }
            if trimmed == "/private/file/sk-secret-token-9999" {
                return Err(WorkspacePathError::NotADirectory);
            }
            if trimmed == "/private/denied/sk-secret-token-9999" {
                return Err(WorkspacePathError::PermissionDenied);
            }
            lexical_canonicalize_workspace_path_detailed(trimmed)
        });
        let app = Arc::new(ControlPlaneApp::new(
            cfg,
            Arc::clone(&trust),
            Arc::clone(&store) as Arc<dyn ControlStore>,
            Arc::new(StubRecovery(SnapshotRecoveryState {
                watermark: None,
                dirty: crate::ports::snapshot::SessionDirtyState::Clean,
            })),
            sink,
            harness,
        ));
        let owner_grant = trust
            .admit_local(
                &HelloFrame::current(ClientKind::LocalWorkbench),
                &LocalPeerEvidence::InProcessChannel,
            )
            .expect("owner grant");

        let mut req_idx = 0_usize;
        let mut next_req_id = || {
            req_idx += 1;
            format!("issue359-req-{req_idx}")
        };
        macro_rules! expect_create_err {
            ($params:expr, $cat:expr, $substr:expr) => {
                assert_create_err(&app, &owner_grant, &next_req_id(), $params, $cat, $substr).await
            };
        }

        // 1. 基础参数与工作区路径错误。
        expect_create_err!(
            SessionCreateParams {
                workspace_path: "D:/ws".to_owned(),
                harness_id: "   ".to_owned(),
                title: None,
                model: None,
                permission_mode: None,
                use_worktree: None,
                base_branch: None,
                new_branch: None,
                session_options: std::collections::BTreeMap::new(),
            },
            ContractErrorCategory::InvalidRequest,
            "Harness 驱动标识不能为空"
        );
        expect_create_err!(
            SessionCreateParams {
                workspace_path: "   ".to_owned(),
                harness_id: "codex".to_owned(),
                title: None,
                model: None,
                permission_mode: None,
                use_worktree: None,
                base_branch: None,
                new_branch: None,
                session_options: std::collections::BTreeMap::new(),
            },
            ContractErrorCategory::InvalidRequest,
            "工作区目录路径不能为空"
        );
        expect_create_err!(
            SessionCreateParams {
                workspace_path: "/private/missing/sk-secret-token-9999".to_owned(),
                harness_id: "codex".to_owned(),
                title: None,
                model: None,
                permission_mode: None,
                use_worktree: None,
                base_branch: None,
                new_branch: None,
                session_options: std::collections::BTreeMap::new(),
            },
            ContractErrorCategory::InvalidRequest,
            "目标工作区目录不存在"
        );
        expect_create_err!(
            SessionCreateParams {
                workspace_path: "/private/file/sk-secret-token-9999".to_owned(),
                harness_id: "codex".to_owned(),
                title: None,
                model: None,
                permission_mode: None,
                use_worktree: None,
                base_branch: None,
                new_branch: None,
                session_options: std::collections::BTreeMap::new(),
            },
            ContractErrorCategory::InvalidRequest,
            "不是有效目录"
        );
        expect_create_err!(
            SessionCreateParams {
                workspace_path: "/private/denied/sk-secret-token-9999".to_owned(),
                harness_id: "codex".to_owned(),
                title: None,
                model: None,
                permission_mode: None,
                use_worktree: None,
                base_branch: None,
                new_branch: None,
                session_options: std::collections::BTreeMap::new(),
            },
            ContractErrorCategory::InvalidRequest,
            "权限不足"
        );

        // 2. Harness 未启用 / 未就绪 / 不支持 / 不可用（且绝不触发 Worktree 创建）。
        for (hid, cat, substr) in [
            (
                "disabled-h",
                ContractErrorCategory::CapabilityUnsupported,
                "未启用",
            ),
            (
                "notready-h",
                ContractErrorCategory::InternalUnavailable,
                "未就绪",
            ),
            (
                "unsup-h",
                ContractErrorCategory::CapabilityUnsupported,
                "不受支持",
            ),
            (
                "unavail-h",
                ContractErrorCategory::InternalUnavailable,
                "当前不可用",
            ),
        ] {
            expect_create_err!(
                SessionCreateParams {
                    workspace_path: "D:/repo-valid".to_owned(),
                    harness_id: hid.to_owned(),
                    title: None,
                    model: None,
                    permission_mode: None,
                    use_worktree: Some(true),
                    base_branch: None,
                    new_branch: None,
                    session_options: std::collections::BTreeMap::new(),
                },
                cat,
                substr
            );
        }
        assert_eq!(wt_port.prepare_calls.load(Ordering::SeqCst), 0);

        // 3. 初始模型与权限模式校验失败。
        expect_create_err!(
            SessionCreateParams {
                workspace_path: "D:/repo-valid".to_owned(),
                harness_id: "codex".to_owned(),
                title: None,
                model: Some("   ".to_owned()),
                permission_mode: None,
                use_worktree: None,
                base_branch: None,
                new_branch: None,
                session_options: std::collections::BTreeMap::new(),
            },
            ContractErrorCategory::InvalidRequest,
            "所选模型标识不能为空白"
        );
        expect_create_err!(
            SessionCreateParams {
                workspace_path: "D:/repo-valid".to_owned(),
                harness_id: "codex".to_owned(),
                title: None,
                model: None,
                permission_mode: Some("  ".to_owned()),
                use_worktree: None,
                base_branch: None,
                new_branch: None,
                session_options: std::collections::BTreeMap::new(),
            },
            ContractErrorCategory::InvalidRequest,
            "所选权限模式标识不能为空白"
        );
        expect_create_err!(
            SessionCreateParams {
                workspace_path: "D:/repo-valid".to_owned(),
                harness_id: "codex".to_owned(),
                title: None,
                model: Some("bad\nmodel".to_owned()),
                permission_mode: None,
                use_worktree: None,
                base_branch: None,
                new_branch: None,
                session_options: std::collections::BTreeMap::new(),
            },
            ContractErrorCategory::InvalidRequest,
            "所选模型标识包含非法控制字符或超过长度上限"
        );
        expect_create_err!(
            SessionCreateParams {
                workspace_path: "D:/repo-valid".to_owned(),
                harness_id: "codex".to_owned(),
                title: None,
                model: None,
                permission_mode: Some("bad-perm".to_owned()),
                use_worktree: None,
                base_branch: None,
                new_branch: None,
                session_options: std::collections::BTreeMap::new(),
            },
            ContractErrorCategory::InvalidRequest,
            "所选权限模式不受当前驱动支持"
        );
        expect_create_err!(
            SessionCreateParams {
                workspace_path: "D:/repo-valid".to_owned(),
                harness_id: "pi".to_owned(),
                title: None,
                model: None,
                permission_mode: Some("read-only".to_owned()),
                use_worktree: None,
                base_branch: None,
                new_branch: None,
                session_options: std::collections::BTreeMap::new(),
            },
            ContractErrorCategory::CapabilityUnsupported,
            "当前驱动不支持指定权限模式"
        );
        assert_eq!(wt_port.prepare_calls.load(Ordering::SeqCst), 0);

        // 4. Worktree 参数合法性及创建各类细粒度失败。
        expect_create_err!(
            SessionCreateParams {
                workspace_path: "D:/repo-valid".to_owned(),
                harness_id: "codex".to_owned(),
                title: None,
                model: None,
                permission_mode: None,
                use_worktree: Some(true),
                base_branch: Some("   ".to_owned()),
                new_branch: None,
                session_options: std::collections::BTreeMap::new(),
            },
            ContractErrorCategory::InvalidRequest,
            "基准分支名称不能为空白"
        );
        expect_create_err!(
            SessionCreateParams {
                workspace_path: "D:/repo-valid".to_owned(),
                harness_id: "codex".to_owned(),
                title: None,
                model: None,
                permission_mode: None,
                use_worktree: Some(true),
                base_branch: None,
                new_branch: Some("  ".to_owned()),
                session_options: std::collections::BTreeMap::new(),
            },
            ContractErrorCategory::InvalidRequest,
            "目标新建分支名称不能为空白"
        );
        expect_create_err!(
            SessionCreateParams {
                workspace_path: "D:/repo-valid".to_owned(),
                harness_id: "codex".to_owned(),
                title: None,
                model: None,
                permission_mode: None,
                use_worktree: Some(false),
                base_branch: Some("main".to_owned()),
                new_branch: None,
                session_options: std::collections::BTreeMap::new(),
            },
            ContractErrorCategory::InvalidRequest,
            "未启用 Git Worktree 隔离时不能指定基准分支或目标分支"
        );
        for (wt_err, cat, substr) in [
            (
                WorktreePortError::NotGitRepository,
                ContractErrorCategory::InvalidRequest,
                "不是有效的 Git 仓库",
            ),
            (
                WorktreePortError::BaseBranchNotFound,
                ContractErrorCategory::InvalidRequest,
                "基准分支不存在",
            ),
            (
                WorktreePortError::BranchConflict,
                ContractErrorCategory::InvalidRequest,
                "目标分支已存在",
            ),
            (
                WorktreePortError::WorktreePathConflict,
                ContractErrorCategory::InvalidRequest,
                "隔离 Worktree 目录已存在",
            ),
            (
                WorktreePortError::GitNotFound,
                ContractErrorCategory::InternalUnavailable,
                "未找到可用的 git",
            ),
            (
                WorktreePortError::Timeout,
                ContractErrorCategory::InternalUnavailable,
                "执行超时",
            ),
        ] {
            *wt_port.next_err.lock().expect("lock wt_err") = Some(wt_err);
            expect_create_err!(
                SessionCreateParams {
                    workspace_path: "D:/repo-valid".to_owned(),
                    harness_id: "codex".to_owned(),
                    title: None,
                    model: None,
                    permission_mode: None,
                    use_worktree: Some(true),
                    base_branch: Some("main".to_owned()),
                    new_branch: Some("feat/test".to_owned()),
                    session_options: std::collections::BTreeMap::new(),
                },
                cat,
                substr
            );
        }

        // 5. 控制面存储故障：禁止泄漏底层存储错误中携带的合成秘文与绝对路径。
        *store.create_err.lock().expect("lock store err") = Some(ControlStoreError::Unavailable(
            "sqlite error sk-secret-token-9999 at /private/db".to_owned(),
        ));
        expect_create_err!(
            SessionCreateParams {
                workspace_path: "D:/repo-valid".to_owned(),
                harness_id: "codex".to_owned(),
                title: None,
                model: None,
                permission_mode: None,
                use_worktree: None,
                base_branch: None,
                new_branch: None,
                session_options: std::collections::BTreeMap::new(),
            },
            ContractErrorCategory::InternalUnavailable,
            "控制面存储不可用"
        );
        *store.create_err.lock().expect("lock store err") =
            Some(ControlStoreError::AlreadyExists("sess_dup".to_owned()));
        expect_create_err!(
            SessionCreateParams {
                workspace_path: "D:/repo-valid".to_owned(),
                harness_id: "codex".to_owned(),
                title: None,
                model: None,
                permission_mode: None,
                use_worktree: None,
                base_branch: None,
                new_branch: None,
                session_options: std::collections::BTreeMap::new(),
            },
            ContractErrorCategory::InvalidRequest,
            "记录冲突"
        );

        app.shutdown_sessions().await;

        // 6. 默认未注入 WorktreePort（UnsupportedWorktreePort）下启用 Worktree 返回明确提示。
        let unsup_store = Arc::new(SharedControlStore::default());
        let unsup_trust = Arc::new(TrustGate::new(
            78,
            super::owner(),
            Box::new(super::FixedJwsVerifier),
        ));
        let unsup_app = ControlPlaneApp::new(
            AppConfig::new("node-issue359-unsup-wt"),
            Arc::clone(&unsup_trust),
            Arc::clone(&unsup_store) as Arc<dyn ControlStore>,
            Arc::new(StubRecovery(SnapshotRecoveryState {
                watermark: None,
                dirty: crate::ports::snapshot::SessionDirtyState::Clean,
            })),
            Arc::new(TrackingSnapshotSink::default()),
            Arc::new(GranularHarnessPort {
                availability: Mutex::new(HashMap::new()),
                caps: Mutex::new(HashMap::new()),
            }),
        );
        let unsup_grant = unsup_trust
            .admit_local(
                &HelloFrame::current(ClientKind::LocalWorkbench),
                &LocalPeerEvidence::InProcessChannel,
            )
            .expect("unsup owner grant");
        match unsup_app
            .execute_idempotent_command(
                &unsup_grant,
                "issue359-unsup-wt",
                CommandPayload::SessionCreate(SessionCreateParams {
                    workspace_path: "D:/repo-valid".to_owned(),
                    harness_id: "codex".to_owned(),
                    title: None,
                    model: None,
                    permission_mode: None,
                    use_worktree: Some(true),
                    base_branch: None,
                    new_branch: None,
                    session_options: std::collections::BTreeMap::new(),
                }),
            )
            .await
        {
            CommandOutcome::Err { category, message } => {
                assert_eq!(category, ContractErrorCategory::CapabilityUnsupported);
                assert_eq!(message, "当前宿主未启用 Git Worktree 隔离能力");
            }
            other @ CommandOutcome::Ok { .. } => {
                panic!("expected CapabilityUnsupported for disabled worktree port, got {other:?}")
            }
        }
        unsup_app.shutdown_sessions().await;
    }
}

mod p3_cp1_issue424_tests {
    mod cold_subscription_limits;

    use std::collections::HashMap;
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
    use std::sync::{Arc, Mutex};
    use std::time::Duration;

    use auriga_protocol::{
        ClientFrame, ClientKind, CommandOutcome, CommandPayload, CommandResponse,
        ContractErrorCategory, DeltaMergeMode, DriverTrackWire, ElicitationQuestionWire,
        HarnessCapabilities, HarnessPermissionModeWire, HarnessReloadEnvParams,
        HarnessReloadEnvResult, HelloFrame, ReviewTargetWire, ServerFrame, SessionArchiveParams,
        SessionConfigUpdateParams, SessionCreateParams, SessionDeleteHardParams, SessionForkParams,
        SessionListParams, SessionPromptParams, SessionReviewParams, SubscriptionTarget,
        TimelineDelta, TimelineEventStamp, TimelineItemKind, TurnIdleWarningPayload, WatchState,
        WatchTopic,
    };
    use tokio::sync::{mpsc, oneshot};
    use tokio_util::sync::CancellationToken;

    use crate::app::{AppConfig, ControlPlaneApp};
    use crate::domain::ops::{
        CommandAuthRequirement, CommandDurability, command_durability, command_operation_meta,
    };
    use crate::domain::session_config::{MAX_SESSION_MODEL_BYTES, MAX_SESSION_MODEL_CHARS};
    use crate::domain::session_hub::{
        DEFAULT_IDLE_RECLAIM_SECONDS, DEFAULT_SHARED_SERVER_HOT_LRU_CAPACITY,
        DEFAULT_SHARED_SERVER_IDLE_RECLAIM_SECONDS, SessionResourcePolicy,
    };
    use crate::domain::trust::{LocalPeerEvidence, PairedDevice, PairedDeviceKind, TrustGate};
    use crate::ingress::session::{ConnectionRegistry, IngressPeerAuth, serve_connection};
    use crate::ports::control_store::InMemoryControlStore;
    use crate::ports::harness::{
        BoxFuture, HarnessElicitationDecision, HarnessElicitationRequest,
        HarnessInitialSessionConfig, HarnessLaunchSpec, HarnessNativeLifecycle,
        HarnessPermissionDecision, HarnessPermissionOption, HarnessPermissionRequest, HarnessPort,
        HarnessSessionHandle, HarnessStreamEvent, OpenedHarnessSession, StartedHarnessSession,
    };
    use crate::ports::snapshot::{
        SessionDirtyState, SnapshotRecoverySource, SnapshotRecoveryState, SnapshotWriteSink,
    };

    #[derive(Default)]
    struct CountingSnapshotSink {
        append_delta_count: AtomicUsize,
    }

    impl SnapshotWriteSink for CountingSnapshotSink {
        fn mark_session_active(&self, _root_session_id: &str) {}

        fn append_delta(
            &self,
            _root_session_id: &str,
            _stamp: TimelineEventStamp,
            _merge_mode: DeltaMergeMode,
            _delta: TimelineDelta,
        ) {
            self.append_delta_count.fetch_add(1, Ordering::SeqCst);
        }

        fn flush_session_clean(&self, _root_session_id: &str) {}
    }

    struct CleanRecovery;
    impl SnapshotRecoverySource for CleanRecovery {
        fn recovery_state(&self, _root_session_id: &str) -> SnapshotRecoveryState {
            SnapshotRecoveryState {
                watermark: None,
                dirty: SessionDirtyState::Clean,
            }
        }
    }

    struct Cp1TestHarnessState {
        caps_by_harness: Mutex<HashMap<String, HarnessCapabilities>>,
        lifecycles_by_harness: Mutex<HashMap<String, HarnessNativeLifecycle>>,
        start_with_config_calls: Mutex<Vec<(String, HarnessInitialSessionConfig)>>,
        next_native_seq: AtomicUsize,
        resume_calls: AtomicUsize,
        set_config_calls: AtomicUsize,
        set_config_payloads: Mutex<Vec<(Option<String>, Option<String>)>>,
        set_config_option_payloads: Mutex<Vec<crate::ports::harness::SessionOptionPatch>>,
        pause_config_reply: Mutex<Option<(oneshot::Sender<()>, oneshot::Receiver<()>)>>,
        partial_set_config_error: Mutex<Option<crate::ports::harness::SessionConfigApplyError>>,
        reapply_on_resume: AtomicBool,
        shutdown_calls: AtomicUsize,
        effort_prompts: Mutex<Vec<Option<String>>>,
        turn_option_prompts: Mutex<Vec<std::collections::BTreeMap<String, String>>>,
        review_calls: AtomicUsize,
        fork_calls: AtomicUsize,
        reload_env_calls: Mutex<Vec<Option<String>>>,
        apply_initial_on_start: AtomicBool,
        auto_finish_turns: AtomicBool,
        opened_initial_model: Mutex<Option<String>>,
        opened_initial_mode: Mutex<Option<String>>,
        opened_initial_session_options: Mutex<std::collections::BTreeMap<String, String>>,
        opened_session_caps: Mutex<Option<HarnessCapabilities>>,
        event_senders: Mutex<Vec<mpsc::Sender<HarnessStreamEvent>>>,
    }

    impl Default for Cp1TestHarnessState {
        fn default() -> Self {
            Self {
                caps_by_harness: Mutex::new(HashMap::new()),
                lifecycles_by_harness: Mutex::new(HashMap::new()),
                start_with_config_calls: Mutex::new(Vec::new()),
                next_native_seq: AtomicUsize::new(1),
                resume_calls: AtomicUsize::new(0),
                set_config_calls: AtomicUsize::new(0),
                set_config_payloads: Mutex::new(Vec::new()),
                set_config_option_payloads: Mutex::new(Vec::new()),
                pause_config_reply: Mutex::new(None),
                partial_set_config_error: Mutex::new(None),
                reapply_on_resume: AtomicBool::new(false),
                shutdown_calls: AtomicUsize::new(0),
                effort_prompts: Mutex::new(Vec::new()),
                turn_option_prompts: Mutex::new(Vec::new()),
                review_calls: AtomicUsize::new(0),
                fork_calls: AtomicUsize::new(0),
                reload_env_calls: Mutex::new(Vec::new()),
                apply_initial_on_start: AtomicBool::new(true),
                auto_finish_turns: AtomicBool::new(true),
                opened_initial_model: Mutex::new(None),
                opened_initial_mode: Mutex::new(None),
                opened_initial_session_options: Mutex::new(std::collections::BTreeMap::new()),
                opened_session_caps: Mutex::new(None),
                event_senders: Mutex::new(Vec::new()),
            }
        }
    }

    struct Cp1TestSession {
        state: Arc<Cp1TestHarnessState>,
        events_tx: mpsc::Sender<HarnessStreamEvent>,
    }

    impl HarnessSessionHandle for Cp1TestSession {
        fn prompt(
            &self,
            _text: &str,
            _attachment_blob_ids: &[String],
        ) -> BoxFuture<'_, Result<(), ContractErrorCategory>> {
            self.prompt_with_effort("", &[], None)
        }

        fn prompt_with_effort<'a>(
            &'a self,
            _text: &'a str,
            _attachment_blob_ids: &'a [String],
            effort: Option<&'a str>,
        ) -> BoxFuture<'a, Result<(), ContractErrorCategory>> {
            if let Ok(mut efforts) = self.state.effort_prompts.lock() {
                efforts.push(effort.map(str::to_owned));
            }
            let auto_finish = self.state.auto_finish_turns.load(Ordering::SeqCst);
            let tx = self.events_tx.clone();
            Box::pin(async move {
                let _ = tx
                    .send(HarnessStreamEvent::TurnStarted {
                        native_turn_id: "nt-424".to_owned(),
                    })
                    .await;
                if auto_finish {
                    let _ = tx
                        .send(HarnessStreamEvent::TurnFinished {
                            stop_reason: "end_turn".to_owned(),
                        })
                        .await;
                }
                Ok(())
            })
        }

        fn prompt_with_options<'a>(
            &'a self,
            text: &'a str,
            attachment_blob_ids: &'a [String],
            options: &'a crate::ports::harness::TurnPromptOptions,
        ) -> BoxFuture<'a, Result<(), ContractErrorCategory>> {
            if let Ok(mut turns) = self.state.turn_option_prompts.lock() {
                turns.push(options.turn_options.clone());
            }
            self.prompt_with_effort(text, attachment_blob_ids, options.effort.as_deref())
        }

        fn start_review(
            &self,
            _target: ReviewTargetWire,
        ) -> BoxFuture<'_, Result<String, ContractErrorCategory>> {
            self.state.review_calls.fetch_add(1, Ordering::SeqCst);
            let tx = self.events_tx.clone();
            Box::pin(async move {
                let _ = tx
                    .send(HarnessStreamEvent::TurnFinished {
                        stop_reason: "end_turn".to_owned(),
                    })
                    .await;
                Ok("rev-424".to_owned())
            })
        }

        fn set_session_config<'a>(
            &'a self,
            patch: &'a crate::ports::harness::SessionOptionPatch,
        ) -> BoxFuture<'a, Result<(), crate::ports::harness::SessionConfigApplyError>> {
            self.state.set_config_calls.fetch_add(1, Ordering::SeqCst);
            if let Ok(mut payloads) = self.state.set_config_payloads.lock() {
                payloads.push((patch.model.clone(), patch.permission_mode.clone()));
            }
            if let Ok(mut patches) = self.state.set_config_option_payloads.lock() {
                patches.push(patch.clone());
            }
            let pause = self.state.pause_config_reply.lock().unwrap().take();
            let injected = self
                .state
                .partial_set_config_error
                .lock()
                .ok()
                .and_then(|mut g| g.take());
            Box::pin(async move {
                if let Some(err) = injected {
                    return Err(err);
                }
                if let Some((entered, release)) = pause {
                    let _ = entered.send(());
                    let _ = release.await;
                }
                Ok(())
            })
        }

        fn requires_runtime_config_reapply_on_resume(&self) -> bool {
            self.state.reapply_on_resume.load(Ordering::SeqCst)
        }

        fn cancel(&self) -> BoxFuture<'_, Result<(), ContractErrorCategory>> {
            let tx = self.events_tx.clone();
            Box::pin(async move {
                let _ = tx
                    .send(HarnessStreamEvent::TurnFinished {
                        stop_reason: "cancelled".to_owned(),
                    })
                    .await;
                Ok(())
            })
        }

        fn shutdown(&self) -> BoxFuture<'_, Result<(), ContractErrorCategory>> {
            self.state.shutdown_calls.fetch_add(1, Ordering::SeqCst);
            Box::pin(async { Ok(()) })
        }
    }

    struct Cp1TestHarnessPort {
        state: Arc<Cp1TestHarnessState>,
    }

    impl HarnessPort for Cp1TestHarnessPort {
        fn native_lifecycle(&self, harness_id: &str) -> BoxFuture<'_, HarnessNativeLifecycle> {
            let lc = self
                .state
                .lifecycles_by_harness
                .lock()
                .ok()
                .and_then(|m| m.get(harness_id).copied())
                .unwrap_or(HarnessNativeLifecycle::SessionProcess);
            Box::pin(async move { lc })
        }

        fn capabilities(&self, harness_id: &str) -> BoxFuture<'_, HarnessCapabilities> {
            let caps = self
                .state
                .caps_by_harness
                .lock()
                .ok()
                .and_then(|m| m.get(harness_id).cloned())
                .unwrap_or_default();
            Box::pin(async move { caps })
        }

        fn start_session(
            &self,
            spec: HarnessLaunchSpec,
        ) -> BoxFuture<'_, Result<OpenedHarnessSession, ContractErrorCategory>> {
            Box::pin(async move {
                let started = self
                    .start_session_with_config(spec, HarnessInitialSessionConfig::default())
                    .await?;
                Ok(started.session)
            })
        }

        fn start_session_with_config(
            &self,
            spec: HarnessLaunchSpec,
            initial_config: HarnessInitialSessionConfig,
        ) -> BoxFuture<'_, Result<StartedHarnessSession, ContractErrorCategory>> {
            if let Ok(mut calls) = self.state.start_with_config_calls.lock() {
                calls.push((spec.harness_id, initial_config));
            }
            let (tx, rx) = mpsc::channel(32);
            if let Ok(mut senders) = self.state.event_senders.lock() {
                senders.push(tx.clone());
            }
            let initial_model = self
                .state
                .opened_initial_model
                .lock()
                .ok()
                .and_then(|g| g.clone());
            let initial_permission_mode = self
                .state
                .opened_initial_mode
                .lock()
                .ok()
                .and_then(|g| g.clone());
            let initial_session_options = self
                .state
                .opened_initial_session_options
                .lock()
                .ok()
                .map(|g| g.clone())
                .unwrap_or_default();
            let session_capabilities = self
                .state
                .opened_session_caps
                .lock()
                .ok()
                .and_then(|g| g.clone());
            let applied = self.state.apply_initial_on_start.load(Ordering::SeqCst);
            let seq = self.state.next_native_seq.fetch_add(1, Ordering::SeqCst);
            let state = Arc::clone(&self.state);
            Box::pin(async move {
                Ok(StartedHarnessSession {
                    session: OpenedHarnessSession {
                        native_session_id: Some(format!("nat-424-{seq}")),
                        handle: Arc::new(Cp1TestSession {
                            state,
                            events_tx: tx,
                        }),
                        events: rx,
                        session_capabilities,
                        initial_model,
                        initial_permission_mode,
                        initial_session_options,
                    },
                    initial_config_applied: applied,
                })
            })
        }

        fn resume_session(
            &self,
            _spec: HarnessLaunchSpec,
            native_session_id: String,
        ) -> BoxFuture<'_, Result<OpenedHarnessSession, ContractErrorCategory>> {
            self.state.resume_calls.fetch_add(1, Ordering::SeqCst);
            let (tx, rx) = mpsc::channel(32);
            if let Ok(mut senders) = self.state.event_senders.lock() {
                senders.push(tx.clone());
            }
            let initial_model = self
                .state
                .opened_initial_model
                .lock()
                .ok()
                .and_then(|g| g.clone());
            let initial_permission_mode = self
                .state
                .opened_initial_mode
                .lock()
                .ok()
                .and_then(|g| g.clone());
            let initial_session_options = self
                .state
                .opened_initial_session_options
                .lock()
                .ok()
                .map(|g| g.clone())
                .unwrap_or_default();
            let session_capabilities = self
                .state
                .opened_session_caps
                .lock()
                .ok()
                .and_then(|g| g.clone());
            let state = Arc::clone(&self.state);
            Box::pin(async move {
                Ok(OpenedHarnessSession {
                    native_session_id: Some(native_session_id),
                    handle: Arc::new(Cp1TestSession {
                        state,
                        events_tx: tx,
                    }),
                    events: rx,
                    session_capabilities,
                    initial_model,
                    initial_permission_mode,
                    initial_session_options,
                })
            })
        }

        fn fork_thread(
            &self,
            _spec: HarnessLaunchSpec,
            _source_native_session_id: String,
        ) -> BoxFuture<'_, Result<String, ContractErrorCategory>> {
            let seq = self.state.fork_calls.fetch_add(1, Ordering::SeqCst) + 1;
            Box::pin(async move { Ok(format!("nat-fork-424-{seq}")) })
        }

        fn reload_env(
            &self,
            params: HarnessReloadEnvParams,
        ) -> BoxFuture<'_, Result<HarnessReloadEnvResult, ContractErrorCategory>> {
            if let Ok(mut calls) = self.state.reload_env_calls.lock() {
                calls.push(params.harness_id.clone());
            }
            let reloaded = params
                .harness_id
                .map_or_else(|| vec!["codex".to_owned()], |id| vec![id]);
            Box::pin(async move {
                Ok(HarnessReloadEnvResult {
                    env_revision: 42,
                    path_entries_count: 9,
                    reloaded_harness_ids: reloaded,
                    reloaded_at_ms: 1_796_402_000_000,
                })
            })
        }
    }

    fn codex_like_caps() -> HarnessCapabilities {
        HarnessCapabilities {
            driver_track: DriverTrackWire::Native,
            models: vec!["gpt-5.4".to_owned()],
            default_model: Some("gpt-5.4".to_owned()),
            permission_modes: vec![
                HarnessPermissionModeWire {
                    id: "read-only".to_owned(),
                    label: "只读".to_owned(),
                    description: None,
                    dangerous: false,
                },
                HarnessPermissionModeWire {
                    id: "workspace-write".to_owned(),
                    label: "受控写入".to_owned(),
                    description: None,
                    dangerous: false,
                },
            ],
            default_permission_mode: Some("workspace-write".to_owned()),
            ..HarnessCapabilities::default()
        }
    }

    fn build_424_app(
        mut cfg: AppConfig,
        state: Arc<Cp1TestHarnessState>,
        sink: Arc<CountingSnapshotSink>,
    ) -> (Arc<ControlPlaneApp>, Arc<TrustGate>) {
        let store = Arc::new(InMemoryControlStore::default());
        let trust = Arc::new(TrustGate::new(
            0x424,
            super::owner(),
            Box::new(super::FixedJwsVerifier),
        ));
        cfg.policy.max_queued_inputs_per_session = 3;
        let app = Arc::new(ControlPlaneApp::new(
            cfg,
            Arc::clone(&trust),
            store,
            Arc::new(CleanRecovery),
            sink,
            Arc::new(Cp1TestHarnessPort { state }),
        ));
        (app, trust)
    }

    fn owner_grant(trust: &TrustGate) -> crate::domain::trust::ConnectionGrant {
        trust
            .admit_local(
                &HelloFrame::current(ClientKind::LocalWorkbench),
                &LocalPeerEvidence::InProcessChannel,
            )
            .expect("owner grant")
    }

    async fn create_session_id(
        app: &ControlPlaneApp,
        grant: &crate::domain::trust::ConnectionGrant,
        req_id: &str,
        harness_id: &str,
        model: Option<&str>,
        permission_mode: Option<&str>,
    ) -> String {
        match app
            .execute_idempotent_command(
                grant,
                req_id,
                CommandPayload::SessionCreate(SessionCreateParams {
                    workspace_path: "D:/repo-424".to_owned(),
                    harness_id: harness_id.to_owned(),
                    title: None,
                    model: model.map(str::to_owned),
                    permission_mode: permission_mode.map(str::to_owned),
                    use_worktree: None,
                    base_branch: None,
                    new_branch: None,
                    session_options: std::collections::BTreeMap::new(),
                }),
            )
            .await
        {
            CommandOutcome::Ok {
                response: CommandResponse::SessionCreate(res),
            } => res.session_id,
            other => panic!("expected SessionCreate Ok ({req_id}), got {other:?}"),
        }
    }

    #[tokio::test]
    #[allow(clippy::too_many_lines)]
    async fn p3_cp1_d3_removes_static_model_whitelist_and_keeps_syntax_and_permission_guards() {
        let state = Arc::new(Cp1TestHarnessState::default());
        {
            let mut caps = state.caps_by_harness.lock().expect("caps");
            caps.insert("codex".to_owned(), codex_like_caps());
            caps.insert("empty-models".to_owned(), HarnessCapabilities::default());
        }
        let (app, trust) = build_424_app(
            AppConfig::new("node-424-d3"),
            state,
            Arc::new(CountingSnapshotSink::default()),
        );
        let owner = owner_grant(&trust);

        // 1. 任意合法自定义模型在有白名单或空列表下均不被控制面拦截。
        let sid1 = create_session_id(
            &app,
            &owner,
            "d3-create-custom-1",
            "codex",
            Some("custom/my-provider-model-2026"),
            None,
        )
        .await;
        let sid2 = create_session_id(
            &app,
            &owner,
            "d3-create-custom-2",
            "empty-models",
            Some("ollama/qwen3-coder"),
            None,
        )
        .await;
        assert!(matches!(
            app.execute_idempotent_command(
                &owner,
                "d3-upd-custom",
                CommandPayload::SessionConfigUpdate(SessionConfigUpdateParams {
                    session_id: sid1.clone(),
                    model: Some("anthropic/claude-opus-custom".to_owned()),
                    permission_mode: None,
                    session_options: std::collections::BTreeMap::new(),
                }),
            )
            .await,
            CommandOutcome::Ok { .. }
        ));

        // 2. 控制字符与超长模型名在创建与更新路径均被拦截为 InvalidRequest。
        let over_chars = "a".repeat(MAX_SESSION_MODEL_CHARS + 1);
        let over_bytes = "中".repeat((MAX_SESSION_MODEL_BYTES / 3) + 1);
        for (idx, bad) in [
            "bad\0model",
            "bad\nmodel",
            "bad\x1bmodel",
            &over_chars,
            &over_bytes,
        ]
        .into_iter()
        .enumerate()
        {
            assert!(matches!(
                app.execute_idempotent_command(
                    &owner,
                    &format!("d3-bad-create-{idx}"),
                    CommandPayload::SessionCreate(SessionCreateParams {
                        workspace_path: "D:/repo-424".to_owned(),
                        harness_id: "codex".to_owned(),
                        title: None,
                        model: Some(bad.to_owned()),
                        permission_mode: None,
                        use_worktree: None,
                        base_branch: None,
                        new_branch: None,
                        session_options: std::collections::BTreeMap::new(),
                    }),
                )
                .await,
                CommandOutcome::Err {
                    category: ContractErrorCategory::InvalidRequest,
                    ..
                }
            ));
            assert!(matches!(
                app.execute_idempotent_command(
                    &owner,
                    &format!("d3-bad-upd-{idx}"),
                    CommandPayload::SessionConfigUpdate(SessionConfigUpdateParams {
                        session_id: sid2.clone(),
                        model: Some(bad.to_owned()),
                        permission_mode: None,
                        session_options: std::collections::BTreeMap::new(),
                    }),
                )
                .await,
                CommandOutcome::Err {
                    category: ContractErrorCategory::InvalidRequest,
                    ..
                }
            ));
        }

        // 3. 权限模式白名单与能力不支持守卫继续严格生效。
        assert!(matches!(
            app.execute_idempotent_command(
                &owner,
                "d3-bad-perm-range",
                CommandPayload::SessionConfigUpdate(SessionConfigUpdateParams {
                    session_id: sid1,
                    model: None,
                    permission_mode: Some("--dangerously-skip-permissions".to_owned()),
                    session_options: std::collections::BTreeMap::new(),
                }),
            )
            .await,
            CommandOutcome::Err {
                category: ContractErrorCategory::InvalidRequest,
                ..
            }
        ));
        assert!(matches!(
            app.execute_idempotent_command(
                &owner,
                "d3-bad-perm-unsup",
                CommandPayload::SessionConfigUpdate(SessionConfigUpdateParams {
                    session_id: sid2,
                    model: None,
                    permission_mode: Some("read-only".to_owned()),
                    session_options: std::collections::BTreeMap::new(),
                }),
            )
            .await,
            CommandOutcome::Err {
                category: ContractErrorCategory::CapabilityUnsupported,
                ..
            }
        ));
        app.shutdown_sessions().await;
    }

    #[tokio::test]
    #[allow(clippy::too_many_lines)]
    async fn p3_cp1_d2_default_none_init_passthrough_and_resume_native_no_override_loop() {
        let state = Arc::new(Cp1TestHarnessState::default());
        state
            .caps_by_harness
            .lock()
            .expect("caps")
            .insert("codex".to_owned(), codex_like_caps());
        let (app, trust) = build_424_app(
            AppConfig::new("node-424-d2"),
            Arc::clone(&state),
            Arc::new(CountingSnapshotSink::default()),
        );
        let owner = owner_grant(&trust);

        // 子用例 A：显式传入等于 default_model / default_permission_mode 时归一为 None。
        let default_sid = create_session_id(
            &app,
            &owner,
            "d2-mk-default",
            "codex",
            Some("gpt-5.4"),
            Some("workspace-write"),
        )
        .await;
        assert!(matches!(
            app.execute_idempotent_command(
                &owner,
                "d2-wake-default",
                CommandPayload::SessionPrompt(SessionPromptParams {
                    session_id: default_sid,
                    text: "hello".to_owned(),
                    attachment_blob_ids: Vec::new(),
                    effort: None,
                    turn_options: std::collections::BTreeMap::new(),
                }),
            )
            .await,
            CommandOutcome::Ok { .. }
        ));
        {
            let calls = state.start_with_config_calls.lock().expect("starts");
            assert_eq!(calls.len(), 1);
            assert_eq!(calls[0].1, HarnessInitialSessionConfig::default());
        }
        assert_eq!(state.set_config_calls.load(Ordering::SeqCst), 0);

        // 子用例 B：显式非默认配置仅通过 start_session_with_config 建连透传一次，后续常规回合零覆写。
        let custom_sid = create_session_id(
            &app,
            &owner,
            "d2-mk-custom",
            "codex",
            Some("custom/o4-pro"),
            Some("read-only"),
        )
        .await;
        for turn in 1..=2 {
            assert!(matches!(
                app.execute_idempotent_command(
                    &owner,
                    &format!("d2-custom-turn-{turn}"),
                    CommandPayload::SessionPrompt(SessionPromptParams {
                        session_id: custom_sid.clone(),
                        text: format!("turn-{turn}"),
                        attachment_blob_ids: Vec::new(),
                        effort: None,
                        turn_options: std::collections::BTreeMap::new(),
                    }),
                )
                .await,
                CommandOutcome::Ok { .. }
            ));
        }
        {
            let calls = state.start_with_config_calls.lock().expect("starts");
            assert_eq!(calls.len(), 2);
            assert_eq!(
                calls[1].1,
                HarnessInitialSessionConfig {
                    model: Some("custom/o4-pro".to_owned()),
                    permission_mode: Some("read-only".to_owned()),
                    session_options: std::collections::BTreeMap::new(),
                }
            );
        }
        assert_eq!(state.set_config_calls.load(Ordering::SeqCst), 0);

        // 子用例 C：卸载后 resume 认原生回传状态刷新展示，且绝不触发 set_session_config 二次覆写回环。
        app.unload_session(&custom_sid).await;
        *state.opened_initial_model.lock().expect("im") = Some("native/real-model-v2".to_owned());
        *state.opened_initial_mode.lock().expect("ipm") = Some("workspace-write".to_owned());
        assert!(matches!(
            app.execute_idempotent_command(
                &owner,
                "d2-resume-1",
                CommandPayload::SessionPrompt(SessionPromptParams {
                    session_id: custom_sid.clone(),
                    text: "after-resume-1".to_owned(),
                    attachment_blob_ids: Vec::new(),
                    effort: None,
                    turn_options: std::collections::BTreeMap::new(),
                }),
            )
            .await,
            CommandOutcome::Ok { .. }
        ));
        assert_eq!(state.resume_calls.load(Ordering::SeqCst), 1);
        assert_eq!(state.set_config_calls.load(Ordering::SeqCst), 0);

        let CommandOutcome::Ok {
            response: CommandResponse::SessionList(list1),
        } = app
            .execute_idempotent_command(
                &owner,
                "d2-list-1",
                CommandPayload::SessionList(SessionListParams {
                    include_archived: false,
                }),
            )
            .await
        else {
            panic!("expected SessionList");
        };
        let sum1 = list1
            .sessions
            .iter()
            .find(|s| s.session_id == custom_sid)
            .expect("summary 1");
        assert_eq!(sum1.model.as_deref(), Some("native/real-model-v2"));
        assert_eq!(sum1.permission_mode.as_deref(), Some("workspace-write"));

        // 再跑一轮并再次卸载恢复到新原生状态，确认 observed 不回环为下轮覆写。
        assert!(matches!(
            app.execute_idempotent_command(
                &owner,
                "d2-next-turn",
                CommandPayload::SessionPrompt(SessionPromptParams {
                    session_id: custom_sid.clone(),
                    text: "next-turn".to_owned(),
                    attachment_blob_ids: Vec::new(),
                    effort: None,
                    turn_options: std::collections::BTreeMap::new(),
                }),
            )
            .await,
            CommandOutcome::Ok { .. }
        ));
        app.unload_session(&custom_sid).await;
        *state.opened_initial_model.lock().expect("im") = Some("native/real-model-v3".to_owned());
        assert!(matches!(
            app.execute_idempotent_command(
                &owner,
                "d2-resume-2",
                CommandPayload::SessionPrompt(SessionPromptParams {
                    session_id: custom_sid.clone(),
                    text: "after-resume-2".to_owned(),
                    attachment_blob_ids: Vec::new(),
                    effort: None,
                    turn_options: std::collections::BTreeMap::new(),
                }),
            )
            .await,
            CommandOutcome::Ok { .. }
        ));
        assert_eq!(state.resume_calls.load(Ordering::SeqCst), 2);
        assert_eq!(state.set_config_calls.load(Ordering::SeqCst), 0);
        let CommandOutcome::Ok {
            response: CommandResponse::SessionList(list2),
        } = app
            .execute_idempotent_command(
                &owner,
                "d2-list-2",
                CommandPayload::SessionList(SessionListParams {
                    include_archived: false,
                }),
            )
            .await
        else {
            panic!("expected SessionList 2");
        };
        let sum2 = list2
            .sessions
            .iter()
            .find(|s| s.session_id == custom_sid)
            .expect("summary 2");
        assert_eq!(sum2.model.as_deref(), Some("native/real-model-v3"));
        app.shutdown_sessions().await;
    }

    #[tokio::test]
    #[allow(clippy::too_many_lines)]
    async fn p3_cp1_d4_d7_native_lifecycle_idle_policy_shared_server_lru8_2h_and_session_process_30m()
     {
        assert_eq!(DEFAULT_IDLE_RECLAIM_SECONDS, 1800);
        assert_eq!(DEFAULT_SHARED_SERVER_IDLE_RECLAIM_SECONDS, 7200);
        assert_eq!(DEFAULT_SHARED_SERVER_HOT_LRU_CAPACITY, 8);
        assert_eq!(SessionResourcePolicy::standard().idle_reclaim_seconds, 1800);

        // 子用例 A：SharedServer 维持最近活跃 8 条热线程 LRU，且绝不淘汰活跃运行中的会话。
        let state_lru = Arc::new(Cp1TestHarnessState::default());
        state_lru
            .lifecycles_by_harness
            .lock()
            .expect("lc")
            .insert("codex".to_owned(), HarnessNativeLifecycle::SharedServer);
        let mut cfg_lru = AppConfig::new("node-424-lru");
        cfg_lru.policy.idle_reclaim_seconds = 3600;
        assert_eq!(cfg_lru.shared_server_hot_lru_capacity, 8);
        let (app_lru, trust_lru) = build_424_app(
            cfg_lru,
            Arc::clone(&state_lru),
            Arc::new(CountingSnapshotSink::default()),
        );
        let owner_lru = owner_grant(&trust_lru);

        let mut sids = Vec::new();
        for idx in 0..10 {
            let sid = create_session_id(
                &app_lru,
                &owner_lru,
                &format!("lru-mk-{idx}"),
                "codex",
                None,
                None,
            )
            .await;
            sids.push(sid);
        }
        let hub = app_lru.session_hub();
        assert_eq!(app_lru.active_session_count().await, 10);
        assert!(hub.hot_order("codex").is_empty());
        let mut changes = hub.subscribe_watch_revisions();
        for sid in &sids {
            hub.resume_session_only(sid).await.unwrap();
        }
        tokio::time::timeout(Duration::from_secs(2), async {
            while hub.live_summaries().len() > 8 {
                changes.changed().await.unwrap();
            }
        })
        .await
        .unwrap();
        assert_eq!(hub.hot_order("codex"), sids[2..]);
        assert_eq!(state_lru.shutdown_calls.load(Ordering::SeqCst), 2);
        assert_eq!(app_lru.active_session_count().await, 8);

        let CommandOutcome::Ok {
            response: CommandResponse::SessionList(list_lru),
        } = app_lru
            .execute_idempotent_command(
                &owner_lru,
                "lru-list-1",
                CommandPayload::SessionList(SessionListParams {
                    include_archived: false,
                }),
            )
            .await
        else {
            panic!("expected SessionList");
        };
        let active_gen_is_live = |sid: &str| -> bool {
            list_lru
                .sessions
                .iter()
                .find(|s| s.session_id == sid)
                .is_some_and(|s| s.generation.counter() > 0)
        };
        assert!(!active_gen_is_live(&sids[0]));
        assert!(!active_gen_is_live(&sids[1]));
        for sid in &sids[2..] {
            assert!(active_gen_is_live(sid), "expected {sid} hot in LRU(8)");
        }

        // 让 sids[2] 进入运行态。单纯新建保持原顺序，实际建连才淘汰 sids[3]。
        state_lru.auto_finish_turns.store(false, Ordering::SeqCst);
        assert!(matches!(
            app_lru
                .execute_idempotent_command(
                    &owner_lru,
                    "lru-busy-2",
                    CommandPayload::SessionPrompt(SessionPromptParams {
                        session_id: sids[2].clone(),
                        text: "long-running".to_owned(),
                        attachment_blob_ids: Vec::new(),
                        effort: None,
                        turn_options: std::collections::BTreeMap::new(),
                    }),
                )
                .await,
            CommandOutcome::Ok { .. }
        ));
        let sid_10 =
            create_session_id(&app_lru, &owner_lru, "lru-mk-10", "codex", None, None).await;
        assert_eq!(state_lru.shutdown_calls.load(Ordering::SeqCst), 2);
        assert!(!hub.lru_contains(&sid_10));
        hub.resume_session_only(&sid_10).await.unwrap();
        tokio::time::timeout(Duration::from_secs(2), async {
            while hub.live_summaries().contains_key(&sids[3]) {
                changes.changed().await.unwrap();
            }
        })
        .await
        .unwrap();
        assert_eq!(state_lru.shutdown_calls.load(Ordering::SeqCst), 3);
        assert_eq!(app_lru.active_session_count().await, 8);
        let CommandOutcome::Ok {
            response: CommandResponse::SessionList(list_lru_2),
        } = app_lru
            .execute_idempotent_command(
                &owner_lru,
                "lru-list-2",
                CommandPayload::SessionList(SessionListParams {
                    include_archived: false,
                }),
            )
            .await
        else {
            panic!("expected SessionList 2");
        };
        let s2 = list_lru_2
            .sessions
            .iter()
            .find(|s| s.session_id == sids[2])
            .expect("sids[2]");
        let s3 = list_lru_2
            .sessions
            .iter()
            .find(|s| s.session_id == sids[3])
            .expect("sids[3]");
        let s10 = list_lru_2
            .sessions
            .iter()
            .find(|s| s.session_id == sid_10)
            .expect("sid_10");
        assert!(s2.is_running && s2.generation.counter() > 0);
        assert_eq!(s3.generation.counter(), 0);
        assert!(s10.generation.counter() > 0);
        app_lru.shutdown_sessions().await;

        // 子用例 B：SharedServer 与 SessionProcess 按形态独立分流空闲卸载阈值。
        let state_split = Arc::new(Cp1TestHarnessState::default());
        state_split
            .lifecycles_by_harness
            .lock()
            .expect("lc")
            .insert("codex".to_owned(), HarnessNativeLifecycle::SharedServer);
        let mut cfg_split = AppConfig::new("node-424-split");
        cfg_split.idle_reclaim_override = Some(Duration::from_secs(60));
        cfg_split.shared_server_idle_reclaim_override = Some(Duration::from_millis(50));
        let (app_split, trust_split) = build_424_app(
            cfg_split,
            Arc::clone(&state_split),
            Arc::new(CountingSnapshotSink::default()),
        );
        let owner_split = owner_grant(&trust_split);
        let shared_sid = create_session_id(
            &app_split,
            &owner_split,
            "split-shared",
            "codex",
            None,
            None,
        )
        .await;
        let proc_sid =
            create_session_id(&app_split, &owner_split, "split-proc", "agy", None, None).await;
        let deadline = tokio::time::Instant::now() + Duration::from_secs(2);
        while app_split.active_session_count().await > 1 {
            assert!(tokio::time::Instant::now() < deadline);
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        assert_eq!(app_split.active_session_count().await, 1);
        let CommandOutcome::Ok {
            response: CommandResponse::SessionList(split_list),
        } = app_split
            .execute_idempotent_command(
                &owner_split,
                "split-list",
                CommandPayload::SessionList(SessionListParams {
                    include_archived: false,
                }),
            )
            .await
        else {
            panic!("expected split SessionList");
        };
        let shared_sum = split_list
            .sessions
            .iter()
            .find(|s| s.session_id == shared_sid)
            .expect("shared");
        let proc_sum = split_list
            .sessions
            .iter()
            .find(|s| s.session_id == proc_sid)
            .expect("proc");
        assert_eq!(shared_sum.generation.counter(), 0);
        assert!(proc_sum.generation.counter() > 0);
        app_split.shutdown_sessions().await;
    }

    async fn subscribe_and_read_first_sessions_summary(
        app: Arc<ControlPlaneApp>,
        registry: Arc<ConnectionRegistry>,
        trust: &TrustGate,
        shutdown: CancellationToken,
        device_id: Option<&str>,
    ) -> Vec<auriga_protocol::SessionSummary> {
        let (tx, server_rx) = mpsc::channel(32);
        let (server_tx, mut rx) = mpsc::channel(32);
        let (client_kind, auth) = match device_id {
            Some(dev) => {
                let hello = HelloFrame::current(ClientKind::RemoteSessionClient);
                let grant = trust
                    .admit_remote(&hello, &super::assertion(dev, "valid-jws"))
                    .expect("remote grant");
                (
                    ClientKind::RemoteSessionClient,
                    IngressPeerAuth::PreAuthorized(grant),
                )
            }
            None => (
                ClientKind::LocalWorkbench,
                IngressPeerAuth::Local(LocalPeerEvidence::InProcessChannel),
            ),
        };
        tokio::spawn(serve_connection(
            app, registry, auth, server_rx, server_tx, shutdown,
        ));
        tx.send(ClientFrame::Hello {
            hello: HelloFrame::current(client_kind),
            device_assertion: None,
        })
        .await
        .expect("send hello");
        assert!(matches!(
            tokio::time::timeout(Duration::from_secs(2), rx.recv()).await,
            Ok(Some(ServerFrame::Welcome { .. }))
        ));
        tx.send(ClientFrame::Subscribe {
            subscription_id: "sub-first".to_owned(),
            target: SubscriptionTarget::Watch {
                topic: WatchTopic::SessionsSummary,
            },
        })
        .await
        .expect("send subscribe");
        let frame = tokio::time::timeout(Duration::from_secs(2), rx.recv())
            .await
            .expect("watch first frame timeout")
            .expect("watch first frame");
        match frame {
            ServerFrame::WatchUpdate {
                state: WatchState::SessionsSummary(items),
                ..
            } => items,
            other => panic!("expected WatchState::SessionsSummary, got {other:?}"),
        }
    }

    #[tokio::test]
    #[allow(clippy::too_many_lines)]
    async fn p3_cp1_d8_in_memory_idle_warning_survives_reconnect_clears_on_activity_and_zero_transcript_write()
     {
        let state = Arc::new(Cp1TestHarnessState::default());
        state.auto_finish_turns.store(false, Ordering::SeqCst);
        let sink = Arc::new(CountingSnapshotSink::default());
        let (app, trust) = build_424_app(
            AppConfig::new("node-424-d8"),
            Arc::clone(&state),
            Arc::clone(&sink),
        );
        let owner = owner_grant(&trust);
        let owner_adm = owner.admin_token().expect("adm");
        trust
            .approve_pairing(
                owner_adm,
                PairedDevice {
                    device_id: "dev-d8".to_owned(),
                    kind: PairedDeviceKind::Client,
                    public_key: vec![1, 2, 3],
                },
            )
            .expect("pair dev-d8");

        let sid = create_session_id(&app, &owner, "d8-mk", "codex", None, None).await;
        let mut watch_rx = app.subscribe_watch_revisions();
        assert!(matches!(
            app.execute_idempotent_command(
                &owner,
                "d8-prompt",
                CommandPayload::SessionPrompt(SessionPromptParams {
                    session_id: sid.clone(),
                    text: "deep think".to_owned(),
                    attachment_blob_ids: Vec::new(),
                    effort: None,
                    turn_options: std::collections::BTreeMap::new(),
                }),
            )
            .await,
            CommandOutcome::Ok { .. }
        ));
        let event_tx = state
            .event_senders
            .lock()
            .expect("senders")
            .first()
            .cloned()
            .expect("sender");

        // 等待 TurnStarted 被 Actor 消费后再记录 snapshot_sink 基线。
        tokio::time::sleep(Duration::from_millis(30)).await;
        let append_before_warning = sink.append_delta_count.load(Ordering::SeqCst);
        let _ = watch_rx.borrow_and_update();

        let warning = TurnIdleWarningPayload {
            idle_secs: 600,
            triggered_at_ms: 1_796_401_000_000,
        };
        event_tx
            .send(HarnessStreamEvent::TurnIdleWarning { warning })
            .await
            .expect("send idle warning");
        tokio::time::timeout(Duration::from_secs(2), watch_rx.changed())
            .await
            .expect("watch changed for warning")
            .expect("watch open");

        // 1. 不落 transcript.db（append_delta 严格零增长）
        assert_eq!(
            sink.append_delta_count.load(Ordering::SeqCst),
            append_before_warning
        );

        // 2. 新建本机与远程重连订阅首帧快照均保留 idle_warning
        let registry = ConnectionRegistry::new();
        let shutdown = CancellationToken::new();
        for dev in [None, Some("dev-d8")] {
            let first_items = subscribe_and_read_first_sessions_summary(
                Arc::clone(&app),
                Arc::clone(&registry),
                &trust,
                shutdown.clone(),
                dev,
            )
            .await;
            let found = first_items
                .iter()
                .find(|s| s.session_id == sid)
                .expect("session in watch");
            assert_eq!(found.idle_warning, Some(warning));
        }

        // 3. 收到新输出 Delta 立即清零 idle_warning 并广播消退
        let _ = watch_rx.borrow_and_update();
        event_tx
            .send(HarnessStreamEvent::Delta {
                background: false,
                display: None,
                item_key: "msg-1".to_owned(),
                subagent_session_id: None,
                kind: TimelineItemKind::AssistantMessage,
                is_complete: false,
                merge_mode: DeltaMergeMode::Append,
                text_delta: Some("hello".to_owned()),
            })
            .await
            .expect("send delta");
        tokio::time::timeout(Duration::from_secs(2), watch_rx.changed())
            .await
            .expect("watch changed after delta")
            .expect("watch open");
        let cleared_items = subscribe_and_read_first_sessions_summary(
            Arc::clone(&app),
            Arc::clone(&registry),
            &trust,
            shutdown.clone(),
            None,
        )
        .await;
        assert_eq!(
            cleared_items
                .iter()
                .find(|s| s.session_id == sid)
                .expect("sum")
                .idle_warning,
            None
        );

        // 4. 审批挂起期间自动清零且迟到 TurnIdleWarning 不会误置位
        let _ = watch_rx.borrow_and_update();
        event_tx
            .send(HarnessStreamEvent::TurnIdleWarning { warning })
            .await
            .expect("send warning 2");
        tokio::time::timeout(Duration::from_secs(2), watch_rx.changed())
            .await
            .expect("watch changed 2")
            .expect("watch open");

        let (resp_tx, _resp_rx) = oneshot::channel::<HarnessPermissionDecision>();
        let (_commit_tx, commit_rx) = oneshot::channel::<bool>();
        let _ = watch_rx.borrow_and_update();
        event_tx
            .send(HarnessStreamEvent::PermissionRequested(
                HarnessPermissionRequest {
                    approval_id: "appr-424".to_owned(),
                    subagent_session_id: None,
                    tool_call_id: "tc-1".to_owned(),
                    tool_name: "bash".to_owned(),
                    options: vec![HarnessPermissionOption {
                        option_id: "allow".to_owned(),
                        option_id_raw_json: "\"allow\"".to_owned(),
                        label: Some("Allow".to_owned()),
                        kind: Some("allow_once".to_owned()),
                        raw_json: r#"{"optionId":"allow"}"#.to_owned(),
                    }],
                    responder: resp_tx,
                    response_committed: commit_rx,
                },
            ))
            .await
            .expect("send perm");
        tokio::time::timeout(Duration::from_secs(2), watch_rx.changed())
            .await
            .expect("watch changed on perm")
            .expect("watch open");
        // 挂起审批期间发送 TurnIdleWarning 不得置位
        event_tx
            .send(HarnessStreamEvent::TurnIdleWarning { warning })
            .await
            .expect("send warning while pending perm");
        tokio::time::sleep(Duration::from_millis(20)).await;
        let items_while_perm = subscribe_and_read_first_sessions_summary(
            Arc::clone(&app),
            Arc::clone(&registry),
            &trust,
            shutdown.clone(),
            None,
        )
        .await;
        assert_eq!(
            items_while_perm
                .iter()
                .find(|s| s.session_id == sid)
                .expect("sum")
                .idle_warning,
            None
        );

        // 撤销审批后重新触发，再验证 ElicitationRequested 与 TurnFinished 清零
        let _ = watch_rx.borrow_and_update();
        event_tx
            .send(HarnessStreamEvent::PermissionCancelled {
                approval_id: "appr-424".to_owned(),
            })
            .await
            .expect("cancel perm");
        tokio::time::timeout(Duration::from_secs(2), watch_rx.changed())
            .await
            .expect("watch changed on perm cancel")
            .expect("watch open");

        let _ = watch_rx.borrow_and_update();
        event_tx
            .send(HarnessStreamEvent::TurnIdleWarning { warning })
            .await
            .expect("send warning 3");
        tokio::time::timeout(Duration::from_secs(2), watch_rx.changed())
            .await
            .expect("watch changed 3")
            .expect("watch open");

        let (el_tx, _el_rx) = oneshot::channel::<HarnessElicitationDecision>();
        let (_el_commit_tx, el_commit_rx) = oneshot::channel::<bool>();
        let _ = watch_rx.borrow_and_update();
        event_tx
            .send(HarnessStreamEvent::ElicitationRequested(
                HarnessElicitationRequest {
                    elicitation_id: "el-424".to_owned(),
                    subagent_session_id: None,
                    questions: vec![ElicitationQuestionWire {
                        id: "q1".to_owned(),
                        short_stem: Some("Choice".to_owned()),
                        prompt: "Pick".to_owned(),
                        multi_select: false,
                        options: Vec::new(),
                    }],
                    allow_custom_input: true,
                    url_auth: None,
                    responder: el_tx,
                    response_committed: el_commit_rx,
                },
            ))
            .await
            .expect("send elicitation");
        tokio::time::timeout(Duration::from_secs(2), watch_rx.changed())
            .await
            .expect("watch changed on elicitation")
            .expect("watch open");
        event_tx
            .send(HarnessStreamEvent::ElicitationCancelled {
                elicitation_id: "el-424".to_owned(),
            })
            .await
            .expect("cancel el");
        tokio::time::sleep(Duration::from_millis(20)).await;

        let _ = watch_rx.borrow_and_update();
        event_tx
            .send(HarnessStreamEvent::TurnIdleWarning { warning })
            .await
            .expect("send warning 4");
        tokio::time::timeout(Duration::from_secs(2), watch_rx.changed())
            .await
            .expect("watch changed 4")
            .expect("watch open");
        let _ = watch_rx.borrow_and_update();
        event_tx
            .send(HarnessStreamEvent::TurnIdleWarningCleared)
            .await
            .expect("send idle warning cleared");
        tokio::time::timeout(Duration::from_secs(2), watch_rx.changed())
            .await
            .expect("watch changed on warning cleared")
            .expect("watch open");
        let after_cleared = subscribe_and_read_first_sessions_summary(
            Arc::clone(&app),
            Arc::clone(&registry),
            &trust,
            shutdown.clone(),
            None,
        )
        .await;
        assert_eq!(
            after_cleared
                .iter()
                .find(|s| s.session_id == sid)
                .expect("sum")
                .idle_warning,
            None
        );

        let _ = watch_rx.borrow_and_update();
        event_tx
            .send(HarnessStreamEvent::TurnIdleWarning { warning })
            .await
            .expect("send warning 5");
        tokio::time::timeout(Duration::from_secs(2), watch_rx.changed())
            .await
            .expect("watch changed 5")
            .expect("watch open");
        let _ = watch_rx.borrow_and_update();
        event_tx
            .send(HarnessStreamEvent::TurnFinished {
                stop_reason: "end_turn".to_owned(),
            })
            .await
            .expect("send turn finished");
        tokio::time::timeout(Duration::from_secs(2), watch_rx.changed())
            .await
            .expect("watch changed on turn finished")
            .expect("watch open");
        // 回合结束后迟到的 TurnIdleWarning 也不得置位
        event_tx
            .send(HarnessStreamEvent::TurnIdleWarning { warning })
            .await
            .expect("send warning after finish");
        tokio::time::sleep(Duration::from_millis(20)).await;
        let final_items = subscribe_and_read_first_sessions_summary(
            Arc::clone(&app),
            Arc::clone(&registry),
            &trust,
            shutdown.clone(),
            None,
        )
        .await;
        assert_eq!(
            final_items
                .iter()
                .find(|s| s.session_id == sid)
                .expect("sum")
                .idle_warning,
            None
        );

        shutdown.cancel();
        app.shutdown_sessions().await;
    }

    #[tokio::test]
    #[allow(clippy::too_many_lines)]
    async fn p3_cp1_d9_ops_metadata_and_harness_reload_env_rbac_and_passthrough() {
        let reload_all_cmd =
            CommandPayload::HarnessReloadEnv(HarnessReloadEnvParams { harness_id: None });
        let reload_meta = command_operation_meta(&reload_all_cmd);
        assert_eq!(reload_meta.action, "harness_reload_env");
        assert_eq!(reload_meta.durability, CommandDurability::Ephemeral);
        assert_eq!(reload_meta.auth, CommandAuthRequirement::LocalAdminOnly);
        assert_eq!(command_durability(&reload_all_cmd), reload_meta.durability);

        let remove_cmd =
            CommandPayload::HarnessConfigRemove(auriga_protocol::HarnessConfigRemoveParams {
                harness_id: "custom".to_owned(),
            });
        assert_eq!(
            command_operation_meta(&remove_cmd).auth,
            CommandAuthRequirement::LocalAdminOnly
        );
        let create_cmd = CommandPayload::SessionCreate(SessionCreateParams {
            workspace_path: "D:/repo".to_owned(),
            harness_id: "codex".to_owned(),
            title: None,
            model: None,
            permission_mode: None,
            use_worktree: None,
            base_branch: None,
            new_branch: None,
            session_options: std::collections::BTreeMap::new(),
        });
        assert_eq!(
            command_operation_meta(&create_cmd).durability,
            CommandDurability::Persistent
        );
        assert_eq!(
            command_operation_meta(&create_cmd).auth,
            CommandAuthRequirement::SessionWrite
        );

        let state = Arc::new(Cp1TestHarnessState::default());
        let (app, trust) = build_424_app(
            AppConfig::new("node-424-d9"),
            Arc::clone(&state),
            Arc::new(CountingSnapshotSink::default()),
        );
        let owner = owner_grant(&trust);
        let admin = trust
            .admit_local(
                &HelloFrame::current(ClientKind::LocalAdminCli),
                &LocalPeerEvidence::OsPeerCredential(super::owner()),
            )
            .expect("admin grant");
        trust
            .approve_pairing(
                owner.admin_token().expect("adm"),
                PairedDevice {
                    device_id: "rem-cli".to_owned(),
                    kind: PairedDeviceKind::Client,
                    public_key: vec![1, 2, 3],
                },
            )
            .expect("pair client");
        trust
            .approve_pairing(
                owner.admin_token().expect("adm"),
                PairedDevice {
                    device_id: "rem-not".to_owned(),
                    kind: PairedDeviceKind::Notifier {
                        notifier_scope_id: 1,
                    },
                    public_key: vec![4, 5, 6],
                },
            )
            .expect("pair notifier");
        let remote = trust
            .admit_remote(
                &HelloFrame::current(ClientKind::RemoteSessionClient),
                &super::assertion("rem-cli", "valid-jws"),
            )
            .expect("remote");
        let notifier = trust
            .admit_remote(
                &HelloFrame::current(ClientKind::RemoteNotifierRelay),
                &super::assertion("rem-not", "valid-jws"),
            )
            .expect("notifier");

        // 1. 远程端严格拒绝 Unauthorized 且零透传
        for (tag, grant) in [("rem", &remote), ("not", &notifier)] {
            assert!(matches!(
                app.execute_idempotent_command(grant, &format!("d9-{tag}"), reload_all_cmd.clone())
                    .await,
                CommandOutcome::Err {
                    category: ContractErrorCategory::Unauthorized,
                    ..
                }
            ));
        }
        assert!(state.reload_env_calls.lock().expect("calls").is_empty());

        // 2. 空白 harness_id 返回 InvalidRequest 且零透传
        assert!(matches!(
            app.execute_idempotent_command(
                &owner,
                "d9-blank",
                CommandPayload::HarnessReloadEnv(HarnessReloadEnvParams {
                    harness_id: Some("   ".to_owned()),
                }),
            )
            .await,
            CommandOutcome::Err {
                category: ContractErrorCategory::InvalidRequest,
                ..
            }
        ));
        assert!(state.reload_env_calls.lock().expect("calls").is_empty());

        // 3. LocalOwner 与 LocalAdmin 均成功透传（并规范化裁剪空白）
        let owner_res = app
            .execute_idempotent_command(&owner, "d9-owner-all", reload_all_cmd)
            .await;
        match owner_res {
            CommandOutcome::Ok {
                response: CommandResponse::HarnessReloadEnv(res),
            } => {
                assert_eq!(res.env_revision, 42);
                assert_eq!(res.reloaded_harness_ids, vec!["codex".to_owned()]);
            }
            other => panic!("expected owner reload_env Ok, got {other:?}"),
        }
        let admin_res = app
            .execute_idempotent_command(
                &admin,
                "d9-admin-one",
                CommandPayload::HarnessReloadEnv(HarnessReloadEnvParams {
                    harness_id: Some("  codex  ".to_owned()),
                }),
            )
            .await;
        match admin_res {
            CommandOutcome::Ok {
                response: CommandResponse::HarnessReloadEnv(res),
            } => {
                assert_eq!(res.env_revision, 42);
                assert_eq!(res.reloaded_harness_ids, vec!["codex".to_owned()]);
            }
            other => panic!("expected admin reload_env Ok, got {other:?}"),
        }
        assert_eq!(
            state.reload_env_calls.lock().expect("calls").as_slice(),
            &[None, Some("codex".to_owned())]
        );
        app.shutdown_sessions().await;
    }

    #[tokio::test]
    #[allow(clippy::too_many_lines)]
    async fn p3_cp1_d2_cold_lazy_session_wakes_and_refreshes_capabilities_before_effort_review_and_fork()
     {
        let store = Arc::new(InMemoryControlStore::default());
        let trust = Arc::new(TrustGate::new(
            0x424B,
            super::owner(),
            Box::new(super::FixedJwsVerifier),
        ));
        let owner = owner_grant(&trust);

        let state = Arc::new(Cp1TestHarnessState::default());
        let unprobed_acp = HarnessCapabilities {
            driver_track: DriverTrackWire::StandardAcp,
            ..HarnessCapabilities::default()
        };
        let rich_caps = HarnessCapabilities {
            driver_track: DriverTrackWire::StandardAcp,
            supports_effort: true,
            supported_efforts: vec!["low".to_owned(), "high".to_owned()],
            supports_review: true,
            supports_fork: true,
            ..HarnessCapabilities::default()
        };
        state
            .caps_by_harness
            .lock()
            .expect("caps")
            .insert("acp-lazy".to_owned(), unprobed_acp.clone());
        *state.opened_session_caps.lock().expect("open caps") = Some(rich_caps);

        let app = Arc::new(ControlPlaneApp::new(
            AppConfig::new("node-424-lazy"),
            Arc::clone(&trust),
            Arc::clone(&store) as Arc<dyn crate::ports::control_store::ControlStore>,
            Arc::new(CleanRecovery),
            Arc::new(CountingSnapshotSink::default()),
            Arc::new(Cp1TestHarnessPort {
                state: Arc::clone(&state),
            }),
        ));

        // 1. 冷态新会话首轮带合法 effort 发消息：先按需唤醒刷新真实能力，再通过校验且仅建连一次。
        let effort_sid =
            create_session_id(&app, &owner, "lazy-mk-effort", "acp-lazy", None, None).await;
        assert_eq!(
            state.start_with_config_calls.lock().expect("starts").len(),
            0
        );
        assert!(matches!(
            app.execute_idempotent_command(
                &owner,
                "lazy-effort-ok",
                CommandPayload::SessionPrompt(SessionPromptParams {
                    session_id: effort_sid.clone(),
                    text: "use high effort".to_owned(),
                    attachment_blob_ids: Vec::new(),
                    effort: Some(" high ".to_owned()),
                    turn_options: std::collections::BTreeMap::new(),
                }),
            )
            .await,
            CommandOutcome::Ok { .. }
        ));
        assert_eq!(
            state.start_with_config_calls.lock().expect("starts").len(),
            1
        );
        assert_eq!(
            state.effort_prompts.lock().expect("efforts").as_slice(),
            &[Some("high".to_owned())]
        );

        // 2. 冷态新会话携带不在握手后 supported_efforts 中的值：唤醒刷新真实能力后返回 InvalidRequest。
        let bad_effort_sid =
            create_session_id(&app, &owner, "lazy-mk-bad-effort", "acp-lazy", None, None).await;
        assert!(matches!(
            app.execute_idempotent_command(
                &owner,
                "lazy-effort-oob",
                CommandPayload::SessionPrompt(SessionPromptParams {
                    session_id: bad_effort_sid,
                    text: "bad effort".to_owned(),
                    attachment_blob_ids: Vec::new(),
                    effort: Some("ultra".to_owned()),
                    turn_options: std::collections::BTreeMap::new(),
                }),
            )
            .await,
            CommandOutcome::Err {
                category: ContractErrorCategory::InvalidRequest,
                ..
            }
        ));
        assert_eq!(
            state.start_with_config_calls.lock().expect("starts").len(),
            2
        );

        // 3. 冷态新会话直接触发 session_review：先按需唤醒刷新真实能力再启动审查。
        let review_sid =
            create_session_id(&app, &owner, "lazy-mk-review", "acp-lazy", None, None).await;
        assert!(matches!(
            app.execute_idempotent_command(
                &owner,
                "lazy-review-ok",
                CommandPayload::SessionReview(SessionReviewParams {
                    session_id: review_sid,
                    target: ReviewTargetWire::UncommittedChanges,
                }),
            )
            .await,
            CommandOutcome::Ok { .. }
        ));
        assert_eq!(
            state.start_with_config_calls.lock().expect("starts").len(),
            3
        );
        assert_eq!(state.review_calls.load(Ordering::SeqCst), 1);

        // 4. 纯空白冷态会话（尚无 native_session_id）调用 session_fork：直接返回 InvalidRequest 且零唤醒底层。
        let blank_fork_sid =
            create_session_id(&app, &owner, "lazy-mk-blank-fork", "acp-lazy", None, None).await;
        let starts_before_blank_fork = state.start_with_config_calls.lock().expect("starts").len();
        let resumes_before_blank_fork = state.resume_calls.load(Ordering::SeqCst);
        assert!(matches!(
            app.execute_idempotent_command(
                &owner,
                "lazy-blank-fork",
                CommandPayload::SessionFork(SessionForkParams {
                    session_id: blank_fork_sid,
                    use_worktree: None,
                    base_branch: None,
                    new_branch: None,
                }),
            )
            .await,
            CommandOutcome::Err {
                category: ContractErrorCategory::InvalidRequest,
                ..
            }
        ));
        assert_eq!(
            state.start_with_config_calls.lock().expect("starts").len(),
            starts_before_blank_fork
        );
        assert_eq!(
            state.resume_calls.load(Ordering::SeqCst),
            resumes_before_blank_fork
        );

        app.shutdown_sessions().await;

        // 5. 模拟宿主重启后冷态恢复（effort_sid 已绑定 native_session_id，新 app 内存无缓存能力）调用 session_fork：
        //    先经 resume_session 唤醒握手刷新真实能力，再通过校验并派生。
        let restarted_trust = Arc::new(TrustGate::new(
            0x424C,
            super::owner(),
            Box::new(super::FixedJwsVerifier),
        ));
        let restarted_owner = owner_grant(&restarted_trust);
        let restarted_app = Arc::new(ControlPlaneApp::new(
            AppConfig::new("node-424-lazy-restarted"),
            Arc::clone(&restarted_trust),
            Arc::clone(&store) as Arc<dyn crate::ports::control_store::ControlStore>,
            Arc::new(CleanRecovery),
            Arc::new(CountingSnapshotSink::default()),
            Arc::new(Cp1TestHarnessPort {
                state: Arc::clone(&state),
            }),
        ));
        let resumes_before_fork = state.resume_calls.load(Ordering::SeqCst);
        match restarted_app
            .execute_idempotent_command(
                &restarted_owner,
                "lazy-cold-fork-ok",
                CommandPayload::SessionFork(SessionForkParams {
                    session_id: effort_sid.clone(),
                    use_worktree: None,
                    base_branch: None,
                    new_branch: None,
                }),
            )
            .await
        {
            CommandOutcome::Ok {
                response: CommandResponse::SessionFork(res),
            } => {
                assert_eq!(res.source_session_id, effort_sid);
                assert_ne!(res.forked_session_id, effort_sid);
            }
            other => panic!("expected cold lazy SessionFork Ok, got {other:?}"),
        }
        assert_eq!(
            state.resume_calls.load(Ordering::SeqCst),
            resumes_before_fork + 1
        );
        assert_eq!(state.fork_calls.load(Ordering::SeqCst), 1);
        restarted_app.shutdown_sessions().await;

        // 6. 握手后真实能力仍声明不支持时，effort / review / fork 均准确返回 CapabilityUnsupported。
        *state.opened_session_caps.lock().expect("open caps") = Some(unprobed_acp);
        let unsup_trust = Arc::new(TrustGate::new(
            0x424D,
            super::owner(),
            Box::new(super::FixedJwsVerifier),
        ));
        let unsup_owner = owner_grant(&unsup_trust);
        let unsup_app = Arc::new(ControlPlaneApp::new(
            AppConfig::new("node-424-lazy-unsup"),
            Arc::clone(&unsup_trust),
            Arc::clone(&store) as Arc<dyn crate::ports::control_store::ControlStore>,
            Arc::new(CleanRecovery),
            Arc::new(CountingSnapshotSink::default()),
            Arc::new(Cp1TestHarnessPort {
                state: Arc::clone(&state),
            }),
        ));
        let unsup_sid = create_session_id(
            &unsup_app,
            &unsup_owner,
            "lazy-mk-unsup",
            "acp-lazy",
            None,
            None,
        )
        .await;
        assert!(matches!(
            unsup_app
                .execute_idempotent_command(
                    &unsup_owner,
                    "lazy-effort-unsup",
                    CommandPayload::SessionPrompt(SessionPromptParams {
                        session_id: unsup_sid.clone(),
                        text: "hello".to_owned(),
                        attachment_blob_ids: Vec::new(),
                        effort: Some("high".to_owned()),
                        turn_options: std::collections::BTreeMap::new(),
                    }),
                )
                .await,
            CommandOutcome::Err {
                category: ContractErrorCategory::CapabilityUnsupported,
                ..
            }
        ));
        assert!(matches!(
            unsup_app
                .execute_idempotent_command(
                    &unsup_owner,
                    "lazy-review-unsup",
                    CommandPayload::SessionReview(SessionReviewParams {
                        session_id: unsup_sid,
                        target: ReviewTargetWire::UncommittedChanges,
                    }),
                )
                .await,
            CommandOutcome::Err {
                category: ContractErrorCategory::CapabilityUnsupported,
                ..
            }
        ));
        assert!(matches!(
            unsup_app
                .execute_idempotent_command(
                    &unsup_owner,
                    "lazy-fork-unsup",
                    CommandPayload::SessionFork(SessionForkParams {
                        session_id: effort_sid,
                        use_worktree: None,
                        base_branch: None,
                        new_branch: None,
                    }),
                )
                .await,
            CommandOutcome::Err {
                category: ContractErrorCategory::CapabilityUnsupported,
                ..
            }
        ));
        unsup_app.shutdown_sessions().await;
    }

    #[tokio::test]
    async fn sess_047_archive_waits_for_inflight_config_and_resume_uses_observed_model() {
        let state = Arc::new(Cp1TestHarnessState::default());
        state.reapply_on_resume.store(true, Ordering::SeqCst);
        let mut caps = codex_like_caps();
        caps.models.push("gpt-5.4-mini".into());
        state
            .caps_by_harness
            .lock()
            .unwrap()
            .insert("codex".into(), caps);
        let (app, trust) = build_424_app(
            AppConfig::new("archive-config"),
            state.clone(),
            Arc::new(CountingSnapshotSink::default()),
        );
        let owner = owner_grant(&trust);
        let sid = create_session_id(&app, &owner, "new", "codex", None, None).await;
        let hub = app.session_hub();
        hub.prompt_session(&sid, "first".into(), vec![], "owner".into())
            .await
            .unwrap();
        let instance = hub.active_instance(&sid).unwrap();
        assert!(state.set_config_payloads.lock().unwrap().is_empty());

        let (entered, received) = oneshot::channel();
        let (release, blocked) = oneshot::channel();
        *state.pause_config_reply.lock().unwrap() = Some((entered, blocked));
        let update = hub.update_session_config(SessionConfigUpdateParams {
            session_id: sid.clone(),
            model: Some("gpt-5.4-mini".into()),
            permission_mode: None,
            session_options: std::collections::BTreeMap::new(),
        });
        let archive = |archived| {
            app.session_archive(
                owner.write_token().unwrap(),
                SessionArchiveParams {
                    session_id: sid.clone(),
                    archived,
                    cleanup_worktree: false,
                },
            )
        };
        let overlap = async {
            received.await.unwrap();
            let mut revisions = app.subscribe_watch_revisions();
            let cleanup = archive(true);
            tokio::pin!(cleanup);
            // 唯一执行体正等驱动回执。归档写库后通知 Watch，同一次轮询会继续
            // 投递清理命令并等待邮箱回复，返回 Pending 后本任务才可放行驱动。
            tokio::select! {
                biased;
                result = &mut cleanup => panic!("archive returned before config reply: {result:?}"),
                changed = revisions.changed() => changed.unwrap(),
            }
            assert_eq!(hub.active_instance(&sid), Some(instance));
            assert_eq!(
                *state.set_config_payloads.lock().unwrap(),
                [(Some("gpt-5.4-mini".into()), None)]
            );
            release.send(()).unwrap();
            cleanup.await
        };
        let (updated, archived) = tokio::time::timeout(Duration::from_secs(5), async {
            tokio::join!(update, overlap)
        })
        .await
        .expect("update and archive finish");
        updated.unwrap();
        assert!(archived.unwrap().archived);
        assert!(!hub.session_configs().contains_key(&sid));
        assert_eq!(hub.active_instance(&sid), Some(instance));

        assert!(!archive(false).await.unwrap().archived);
        app.unload_session(&sid).await;
        assert_eq!(state.resume_calls.load(Ordering::SeqCst), 0);
        assert_eq!(state.set_config_calls.load(Ordering::SeqCst), 1);
        *state.opened_initial_model.lock().unwrap() = Some("gpt-5.4".into());
        hub.prompt_session(&sid, "after archive".into(), vec![], "owner".into())
            .await
            .unwrap();
        assert_ne!(hub.active_instance(&sid).unwrap(), instance);
        assert_eq!(state.resume_calls.load(Ordering::SeqCst), 1);
        assert_eq!(state.set_config_calls.load(Ordering::SeqCst), 1);
        let summaries = app
            .session_list(
                owner.read_token().unwrap(),
                SessionListParams {
                    include_archived: false,
                },
            )
            .await
            .unwrap();
        let summary = summaries
            .sessions
            .iter()
            .find(|s| s.session_id == sid)
            .unwrap();
        assert_eq!(summary.model.as_deref(), Some("gpt-5.4"));
        app.shutdown_sessions().await;
    }

    #[tokio::test]
    #[allow(clippy::too_many_lines)]
    async fn codex_runtime_config_reapply_retains_only_changed_dimension_and_clears_on_archive_delete()
     {
        let state = Arc::new(Cp1TestHarnessState::default());
        state.reapply_on_resume.store(true, Ordering::SeqCst);
        state.caps_by_harness.lock().expect("caps").insert(
            "codex".to_owned(),
            HarnessCapabilities {
                driver_track: DriverTrackWire::Native,
                models: vec!["gpt-5.4".to_owned(), "gpt-5.4-mini".to_owned()],
                default_model: Some("gpt-5.4".to_owned()),
                permission_modes: vec![
                    HarnessPermissionModeWire {
                        id: "read-only".to_owned(),
                        label: "read-only".to_owned(),
                        description: None,
                        dangerous: false,
                    },
                    HarnessPermissionModeWire {
                        id: "workspace-write".to_owned(),
                        label: "workspace-write".to_owned(),
                        description: None,
                        dangerous: false,
                    },
                ],
                default_permission_mode: Some("workspace-write".to_owned()),
                ..HarnessCapabilities::default()
            },
        );
        let (app, trust) = build_424_app(
            AppConfig::new("node-461-retain"),
            Arc::clone(&state),
            Arc::new(CountingSnapshotSink::default()),
        );
        let owner = owner_grant(&trust);

        // 1. 运行期仅切换 model（不改 permission_mode），未发回合即卸载 -> resume 时仅重放 model，permission_mode 严格为 None。
        let sid_changed =
            create_session_id(&app, &owner, "461-mk-changed", "codex", None, None).await;
        assert!(matches!(
            app.execute_idempotent_command(
                &owner,
                "461-p1",
                CommandPayload::SessionPrompt(SessionPromptParams {
                    session_id: sid_changed.clone(),
                    text: "init".to_owned(),
                    attachment_blob_ids: Vec::new(),
                    effort: None,
                    turn_options: std::collections::BTreeMap::new(),
                }),
            )
            .await,
            CommandOutcome::Ok { .. }
        ));
        assert!(matches!(
            app.execute_idempotent_command(
                &owner,
                "461-upd-model",
                CommandPayload::SessionConfigUpdate(SessionConfigUpdateParams {
                    session_id: sid_changed.clone(),
                    model: Some("gpt-5.4-mini".to_owned()),
                    permission_mode: None,
                    session_options: std::collections::BTreeMap::new(),
                }),
            )
            .await,
            CommandOutcome::Ok { .. }
        ));
        state.set_config_payloads.lock().expect("p").clear();

        app.unload_session(&sid_changed).await;
        *state.opened_initial_model.lock().expect("im") = Some("gpt-5.4".to_owned());
        *state.opened_initial_mode.lock().expect("ipm") = Some("workspace-write".to_owned());

        assert!(matches!(
            app.execute_idempotent_command(
                &owner,
                "461-p2",
                CommandPayload::SessionPrompt(SessionPromptParams {
                    session_id: sid_changed.clone(),
                    text: "after-unload".to_owned(),
                    attachment_blob_ids: Vec::new(),
                    effort: None,
                    turn_options: std::collections::BTreeMap::new(),
                }),
            )
            .await,
            CommandOutcome::Ok { .. }
        ));
        assert_eq!(
            *state.set_config_payloads.lock().expect("p"),
            vec![(Some("gpt-5.4-mini".to_owned()), None)]
        );

        // 校验 SessionSummary 展示保留的新模型与未改的观测权限模式。
        let CommandOutcome::Ok {
            response: CommandResponse::SessionList(list1),
        } = app
            .execute_idempotent_command(
                &owner,
                "461-list-1",
                CommandPayload::SessionList(SessionListParams {
                    include_archived: false,
                }),
            )
            .await
        else {
            panic!("expected SessionList");
        };
        let sum_changed = list1
            .sessions
            .iter()
            .find(|s| s.session_id == sid_changed)
            .expect("changed summary");
        assert_eq!(sum_changed.model.as_deref(), Some("gpt-5.4-mini"));
        assert_eq!(
            sum_changed.permission_mode.as_deref(),
            Some("workspace-write")
        );

        // 2. 对照组：纯未修改会话卸载后 resume，即使原生返回模型/权限，也绝不触发 set_session_config。
        let sid_clean = create_session_id(&app, &owner, "461-mk-clean", "codex", None, None).await;
        assert!(matches!(
            app.execute_idempotent_command(
                &owner,
                "461-clean-p1",
                CommandPayload::SessionPrompt(SessionPromptParams {
                    session_id: sid_clean.clone(),
                    text: "init".to_owned(),
                    attachment_blob_ids: Vec::new(),
                    effort: None,
                    turn_options: std::collections::BTreeMap::new(),
                }),
            )
            .await,
            CommandOutcome::Ok { .. }
        ));
        state.set_config_payloads.lock().expect("p").clear();
        app.unload_session(&sid_clean).await;
        assert!(matches!(
            app.execute_idempotent_command(
                &owner,
                "461-clean-p2",
                CommandPayload::SessionPrompt(SessionPromptParams {
                    session_id: sid_clean.clone(),
                    text: "after-clean-unload".to_owned(),
                    attachment_blob_ids: Vec::new(),
                    effort: None,
                    turn_options: std::collections::BTreeMap::new(),
                }),
            )
            .await,
            CommandOutcome::Ok { .. }
        ));
        assert!(state.set_config_payloads.lock().expect("p").is_empty());

        // 3. 归档后彻底清除内存保留覆写与活跃 Actor。
        assert!(
            app.session_hub()
                .session_configs()
                .contains_key(&sid_changed)
        );
        assert!(matches!(
            app.execute_idempotent_command(
                &owner,
                "461-arch",
                CommandPayload::SessionArchive(SessionArchiveParams {
                    session_id: sid_changed.clone(),
                    archived: true,
                    cleanup_worktree: false,
                }),
            )
            .await,
            CommandOutcome::Ok { .. }
        ));
        assert!(
            !app.session_hub()
                .session_configs()
                .contains_key(&sid_changed)
        );
        assert!(matches!(
            app.execute_idempotent_command(
                &owner,
                "461-unarch",
                CommandPayload::SessionArchive(SessionArchiveParams {
                    session_id: sid_changed.clone(),
                    archived: false,
                    cleanup_worktree: false,
                }),
            )
            .await,
            CommandOutcome::Ok { .. }
        ));
        state.set_config_payloads.lock().expect("p").clear();
        app.unload_session(&sid_changed).await;
        assert!(matches!(
            app.execute_idempotent_command(
                &owner,
                "461-p3-after-unarch",
                CommandPayload::SessionPrompt(SessionPromptParams {
                    session_id: sid_changed.clone(),
                    text: "after-unarchive".to_owned(),
                    attachment_blob_ids: Vec::new(),
                    effort: None,
                    turn_options: std::collections::BTreeMap::new(),
                }),
            )
            .await,
            CommandOutcome::Ok { .. }
        ));
        assert!(
            state.set_config_payloads.lock().expect("p").is_empty(),
            "归档再恢复后不应残留已清理的内存保留覆写"
        );

        // 4. 硬删除同样彻底清理内存配置。
        assert!(matches!(
            app.execute_idempotent_command(
                &owner,
                "461-upd-clean",
                CommandPayload::SessionConfigUpdate(SessionConfigUpdateParams {
                    session_id: sid_clean.clone(),
                    model: Some("gpt-5.4-mini".to_owned()),
                    permission_mode: Some("read-only".to_owned()),
                    session_options: std::collections::BTreeMap::new(),
                }),
            )
            .await,
            CommandOutcome::Ok { .. }
        ));
        assert!(app.session_hub().session_configs().contains_key(&sid_clean));
        assert!(matches!(
            app.execute_idempotent_command(
                &owner,
                "461-del",
                CommandPayload::SessionDeleteHard(SessionDeleteHardParams {
                    session_id: sid_clean.clone(),
                    cleanup_worktree: false,
                }),
            )
            .await,
            CommandOutcome::Ok { .. }
        ));
        assert!(!app.session_hub().session_configs().contains_key(&sid_clean));

        app.shutdown_sessions().await;
    }

    #[tokio::test]
    #[allow(clippy::too_many_lines)]
    async fn d10b_elicitation_open_url_and_url_respond_local_owner_rbac_and_diagnostic_notice() {
        use crate::domain::ops::command_operation_meta;
        use crate::ports::browser::ExternalBrowserPort;
        use crate::ports::harness::HarnessElicitationUrlAuth;
        use auriga_protocol::{
            DiagnosticNoticeKind, ElicitationCardStatus, ElicitationDecisionInput, ElicitationMode,
            ElicitationOpenUrlParams, ElicitationOpenUrlResult, ElicitationRespondParams,
            ElicitationRespondedResult, ElicitationUrlAuthWire,
        };

        #[derive(Default)]
        struct RecordingBrowserPort {
            opened_urls: Mutex<Vec<String>>,
        }
        impl ExternalBrowserPort for RecordingBrowserPort {
            fn open_external_url(&self, raw_url: &str) -> Result<(), ContractErrorCategory> {
                self.opened_urls
                    .lock()
                    .expect("lock browser")
                    .push(raw_url.to_owned());
                Ok(())
            }
        }

        let dummy_open_cmd = CommandPayload::ElicitationOpenUrl(ElicitationOpenUrlParams {
            session_id: "s".to_owned(),
            elicitation_id: "e".to_owned(),
        });
        let open_meta = command_operation_meta(&dummy_open_cmd);
        assert_eq!(open_meta.action, "elicitation_open_url");
        assert_eq!(open_meta.durability, CommandDurability::Ephemeral);
        assert_eq!(open_meta.auth, CommandAuthRequirement::LocalOwnerOnly);

        let browser_port = Arc::new(RecordingBrowserPort::default());
        let state = Arc::new(Cp1TestHarnessState::default());
        let mut cfg = AppConfig::new("node-d10b");
        cfg.external_browser_port = Arc::clone(&browser_port) as Arc<dyn ExternalBrowserPort>;
        let (app, trust) = build_424_app(
            cfg,
            Arc::clone(&state),
            Arc::new(CountingSnapshotSink::default()),
        );
        let owner = owner_grant(&trust);
        let admin = trust
            .admit_local(
                &HelloFrame::current(ClientKind::LocalAdminCli),
                &LocalPeerEvidence::OsPeerCredential(super::owner()),
            )
            .expect("admin grant");
        trust
            .approve_pairing(
                owner.admin_token().expect("adm"),
                PairedDevice {
                    device_id: "rem-d10b".to_owned(),
                    kind: PairedDeviceKind::Client,
                    public_key: vec![7, 8, 9],
                },
            )
            .expect("pair remote");
        let remote = trust
            .admit_remote(
                &HelloFrame::current(ClientKind::RemoteSessionClient),
                &super::assertion("rem-d10b", "valid-jws"),
            )
            .expect("remote grant");
        trust
            .approve_pairing(
                owner.admin_token().expect("adm-not"),
                PairedDevice {
                    device_id: "not-d10b".to_owned(),
                    kind: PairedDeviceKind::Notifier {
                        notifier_scope_id: 0xD10B,
                    },
                    public_key: vec![1, 2, 3],
                },
            )
            .expect("pair notifier");
        let notifier = trust
            .admit_remote(
                &HelloFrame::current(ClientKind::RemoteNotifierRelay),
                &super::assertion("not-d10b", "valid-jws"),
            )
            .expect("notifier grant");

        let sid = match app
            .execute_idempotent_command(
                &owner,
                "d10b-create",
                CommandPayload::SessionCreate(SessionCreateParams {
                    workspace_path: "D:/repo".to_owned(),
                    harness_id: "codex".to_owned(),
                    title: None,
                    model: None,
                    permission_mode: None,
                    use_worktree: None,
                    base_branch: None,
                    new_branch: None,
                    session_options: std::collections::BTreeMap::new(),
                }),
            )
            .await
        {
            CommandOutcome::Ok {
                response: CommandResponse::SessionCreate(res),
            } => res.session_id,
            other => panic!("create failed: {other:?}"),
        };

        let mut stream_sub = app
            .subscribe_cursor_stream(owner.read_token().expect("read"), sid.clone(), None)
            .await
            .expect("subscribe");
        assert!(matches!(
            app.execute_idempotent_command(
                &owner,
                "d10b-prompt",
                CommandPayload::SessionPrompt(SessionPromptParams {
                    session_id: sid.clone(),
                    text: "auth".to_owned(),
                    attachment_blob_ids: Vec::new(),
                    effort: None,
                    turn_options: std::collections::BTreeMap::new(),
                }),
            )
            .await,
            CommandOutcome::Ok { .. }
        ));
        let event_tx = state
            .event_senders
            .lock()
            .expect("senders")
            .first()
            .cloned()
            .expect("sender");

        // 1. 未知反向请求与拦截 URL 通知产出 DiagnosticNotice 且不计入 AttentionTracker
        event_tx
            .send(HarnessStreamEvent::UnsupportedReverseRequest {
                subagent_session_id: None,
                method: "experimental/fooBar".to_owned(),
            })
            .await
            .expect("send unknown notice");
        event_tx
            .send(HarnessStreamEvent::BlockedExternalUrlAuth {
                subagent_session_id: None,
                summary: "已拦截非安全协议的外部授权跳转请求。".to_owned(),
            })
            .await
            .expect("send blocked notice");

        let mut notices = Vec::new();
        let deadline = tokio::time::Instant::now() + Duration::from_secs(2);
        while notices.len() < 2 && tokio::time::Instant::now() < deadline {
            if let Some(crate::domain::session_hub::SessionStreamEvent::Delta(frame)) =
                stream_sub.events.recv().await
                && frame.delta.kind == TimelineItemKind::DiagnosticNotice
                && let Some(notice) = frame.delta.diagnostic_notice
            {
                notices.push(notice);
            }
        }
        assert_eq!(notices.len(), 2);
        assert_eq!(
            notices[0].kind,
            DiagnosticNoticeKind::UnsupportedReverseRequest
        );
        assert_eq!(notices[0].method.as_deref(), Some("experimental/fooBar"));
        assert_eq!(
            notices[1].kind,
            DiagnosticNoticeKind::BlockedExternalUrlAuth
        );
        assert_eq!(app.attention_tracker().current_snapshot().total_count, 0);

        // 2. url 模式授权请求下发后，非 LocalOwner 全部 Unauthorized 且绝不消费待决条目
        let (resp_tx, mut resp_rx) = oneshot::channel::<HarnessElicitationDecision>();
        let (commit_tx, commit_rx) = oneshot::channel::<bool>();
        let secret_url = "https://oauth.example.com/auth?code=TOP_SECRET_AUTH_CODE&state=xyz";
        event_tx
            .send(HarnessStreamEvent::ElicitationRequested(
                HarnessElicitationRequest {
                    elicitation_id: "el-url-d10b".to_owned(),
                    subagent_session_id: None,
                    questions: Vec::new(),
                    allow_custom_input: false,
                    url_auth: Some(HarnessElicitationUrlAuth {
                        wire: ElicitationUrlAuthWire {
                            scheme: "https".to_owned(),
                            display_origin: "https://oauth.example.com".to_owned(),
                            display_host: "oauth.example.com".to_owned(),
                            display_path: "/auth".to_owned(),
                            has_query_params: true,
                            message: Some("请在浏览器完成登录".to_owned()),
                            browser_opened: false,
                        },
                        raw_url: secret_url.to_owned(),
                    }),
                    responder: resp_tx,
                    response_committed: commit_rx,
                },
            ))
            .await
            .expect("send url elicitation");

        let mut pending_seen = false;
        let wait_pending = tokio::time::Instant::now() + Duration::from_secs(2);
        while !pending_seen && tokio::time::Instant::now() < wait_pending {
            if let Some(crate::domain::session_hub::SessionStreamEvent::Delta(frame)) =
                stream_sub.events.recv().await
                && frame.delta.kind == TimelineItemKind::ElicitationCard
            {
                let serialized = serde_json::to_string(&frame.delta).expect("ser");
                assert!(!serialized.contains("TOP_SECRET_AUTH_CODE"));
                assert_eq!(
                    frame.delta.elicitation_card.as_ref().map(|c| c.mode),
                    Some(ElicitationMode::Url)
                );
                pending_seen = true;
            }
        }
        assert!(pending_seen);

        let open_payload = CommandPayload::ElicitationOpenUrl(ElicitationOpenUrlParams {
            session_id: sid.clone(),
            elicitation_id: "el-url-d10b".to_owned(),
        });
        for (tag, grant) in [
            ("remote", &remote),
            ("admin", &admin),
            ("notifier", &notifier),
        ] {
            assert!(matches!(
                app.execute_idempotent_command(
                    grant,
                    &format!("open-{tag}"),
                    open_payload.clone(),
                )
                .await,
                CommandOutcome::Err {
                    category: ContractErrorCategory::Unauthorized,
                    ..
                }
            ));
        }
        for (role_tag, grant) in [
            ("remote", &remote),
            ("admin", &admin),
            ("notifier", &notifier),
        ] {
            for (tag, dec) in [
                ("complete", ElicitationDecisionInput::UrlAuthCompleted),
                ("cancel", ElicitationDecisionInput::Cancelled),
            ] {
                assert!(matches!(
                    app.execute_idempotent_command(
                        grant,
                        &format!("resp-{role_tag}-{tag}"),
                        CommandPayload::ElicitationRespond(ElicitationRespondParams {
                            session_id: sid.clone(),
                            elicitation_id: "el-url-d10b".to_owned(),
                            decision: dec,
                        }),
                    )
                    .await,
                    CommandOutcome::Err {
                        category: ContractErrorCategory::Unauthorized,
                        ..
                    }
                ));
            }
        }
        assert!(browser_port.opened_urls.lock().expect("lock").is_empty());
        assert_eq!(app.attention_tracker().current_snapshot().total_count, 1);

        // 3. LocalOwner 可拉起外部浏览器，并推进 browser_opened=true 及完成裁决
        assert!(matches!(
            app.execute_idempotent_command(&owner, "open-owner", open_payload)
                .await,
            CommandOutcome::Ok {
                response: CommandResponse::ElicitationOpenUrl(ElicitationOpenUrlResult {
                    opened: true,
                    ..
                }),
            }
        ));
        assert_eq!(
            browser_port.opened_urls.lock().expect("lock").as_slice(),
            &[secret_url.to_owned()]
        );

        let mut opened_seen = false;
        let wait_opened = tokio::time::Instant::now() + Duration::from_secs(2);
        while !opened_seen && tokio::time::Instant::now() < wait_opened {
            if let Some(crate::domain::session_hub::SessionStreamEvent::Delta(frame)) =
                stream_sub.events.recv().await
                && let Some(ref card) = frame.delta.elicitation_card
                && card.url_auth.as_ref().is_some_and(|u| u.browser_opened)
            {
                let serialized = serde_json::to_string(&frame.delta).expect("ser opened");
                assert!(!serialized.contains("TOP_SECRET_AUTH_CODE"));
                opened_seen = true;
            }
        }
        assert!(opened_seen);

        let _ = commit_tx.send(true);
        let resp_outcome = app
            .execute_idempotent_command(
                &owner,
                "resp-owner",
                CommandPayload::ElicitationRespond(ElicitationRespondParams {
                    session_id: sid.clone(),
                    elicitation_id: "el-url-d10b".to_owned(),
                    decision: ElicitationDecisionInput::UrlAuthCompleted,
                }),
            )
            .await;
        assert!(matches!(
            resp_outcome,
            CommandOutcome::Ok {
                response: CommandResponse::ElicitationRespond(ElicitationRespondedResult {
                    status: ElicitationCardStatus::Submitted,
                    ..
                }),
            }
        ));
        assert_eq!(
            resp_rx.try_recv().expect("harness decision"),
            HarnessElicitationDecision::UrlAuthCompleted
        );
        assert_eq!(app.attention_tracker().current_snapshot().total_count, 0);

        app.shutdown_sessions().await;

        // 4. 默认未装配 ExternalBrowserPort 时 LocalOwner 调用 elicitation_open_url 返回 CapabilityUnsupported，且卡片仍可完成
        let unsupported_state = Arc::new(Cp1TestHarnessState::default());
        let (unsupported_app, unsupported_trust) = build_424_app(
            AppConfig::new("node-d10b-no-browser"),
            Arc::clone(&unsupported_state),
            Arc::new(CountingSnapshotSink::default()),
        );
        let unsupported_owner = owner_grant(&unsupported_trust);
        let unsup_sid = match unsupported_app
            .execute_idempotent_command(
                &unsupported_owner,
                "unsup-create",
                CommandPayload::SessionCreate(SessionCreateParams {
                    workspace_path: "D:/repo".to_owned(),
                    harness_id: "codex".to_owned(),
                    title: None,
                    model: None,
                    permission_mode: None,
                    use_worktree: None,
                    base_branch: None,
                    new_branch: None,
                    session_options: std::collections::BTreeMap::new(),
                }),
            )
            .await
        {
            CommandOutcome::Ok {
                response: CommandResponse::SessionCreate(res),
            } => res.session_id,
            other => panic!("unsup create failed: {other:?}"),
        };
        let mut unsup_sub = unsupported_app
            .subscribe_cursor_stream(
                unsupported_owner.read_token().expect("unsup read"),
                unsup_sid.clone(),
                None,
            )
            .await
            .expect("unsup subscribe");
        assert!(matches!(
            unsupported_app
                .execute_idempotent_command(
                    &unsupported_owner,
                    "unsup-prompt",
                    CommandPayload::SessionPrompt(SessionPromptParams {
                        session_id: unsup_sid.clone(),
                        text: "auth".to_owned(),
                        attachment_blob_ids: Vec::new(),
                        effort: None,
                        turn_options: std::collections::BTreeMap::new(),
                    }),
                )
                .await,
            CommandOutcome::Ok { .. }
        ));
        let unsup_tx = unsupported_state
            .event_senders
            .lock()
            .expect("unsup senders")
            .first()
            .cloned()
            .expect("unsup sender");
        let (u_resp_tx, mut u_resp_rx) = oneshot::channel::<HarnessElicitationDecision>();
        let (u_commit_tx, u_commit_rx) = oneshot::channel::<bool>();
        unsup_tx
            .send(HarnessStreamEvent::ElicitationRequested(
                HarnessElicitationRequest {
                    elicitation_id: "el-url-unsup".to_owned(),
                    subagent_session_id: None,
                    questions: Vec::new(),
                    allow_custom_input: false,
                    url_auth: Some(HarnessElicitationUrlAuth {
                        wire: ElicitationUrlAuthWire {
                            scheme: "https".to_owned(),
                            display_origin: "https://oauth.example.com".to_owned(),
                            display_host: "oauth.example.com".to_owned(),
                            display_path: "/auth".to_owned(),
                            has_query_params: false,
                            message: None,
                            browser_opened: false,
                        },
                        raw_url: "https://oauth.example.com/auth".to_owned(),
                    }),
                    responder: u_resp_tx,
                    response_committed: u_commit_rx,
                },
            ))
            .await
            .expect("send unsup url");

        let mut unsup_pending_seen = false;
        let unsup_deadline = tokio::time::Instant::now() + Duration::from_secs(2);
        while !unsup_pending_seen && tokio::time::Instant::now() < unsup_deadline {
            if let Some(crate::domain::session_hub::SessionStreamEvent::Delta(frame)) =
                unsup_sub.events.recv().await
                && frame.delta.kind == TimelineItemKind::ElicitationCard
            {
                unsup_pending_seen = true;
            }
        }
        assert!(unsup_pending_seen);

        let unsup_open = unsupported_app
            .execute_idempotent_command(
                &unsupported_owner,
                "unsup-open-1",
                CommandPayload::ElicitationOpenUrl(ElicitationOpenUrlParams {
                    session_id: unsup_sid.clone(),
                    elicitation_id: "el-url-unsup".to_owned(),
                }),
            )
            .await;
        assert!(matches!(
            unsup_open,
            CommandOutcome::Err {
                category: ContractErrorCategory::CapabilityUnsupported,
                ..
            }
        ));
        assert_eq!(
            unsupported_app
                .attention_tracker()
                .current_snapshot()
                .total_count,
            1
        );

        let _ = u_commit_tx.send(true);
        let unsup_done = unsupported_app
            .execute_idempotent_command(
                &unsupported_owner,
                "unsup-done-1",
                CommandPayload::ElicitationRespond(ElicitationRespondParams {
                    session_id: unsup_sid,
                    elicitation_id: "el-url-unsup".to_owned(),
                    decision: ElicitationDecisionInput::UrlAuthCompleted,
                }),
            )
            .await;
        assert!(matches!(
            unsup_done,
            CommandOutcome::Ok {
                response: CommandResponse::ElicitationRespond(ElicitationRespondedResult {
                    status: ElicitationCardStatus::Submitted,
                    ..
                }),
            }
        ));
        assert_eq!(
            u_resp_rx.try_recv().expect("unsup url decision"),
            HarnessElicitationDecision::UrlAuthCompleted
        );
        unsupported_app.shutdown_sessions().await;
    }

    fn option_descriptor_fixture(
        key: &str,
        scope: auriga_protocol::SessionOptionScopeWire,
        choices: &[(&str, &str)],
        default_value: &str,
    ) -> auriga_protocol::SessionOptionDescriptorWire {
        auriga_protocol::SessionOptionDescriptorWire {
            key: key.to_owned(),
            label: key.to_owned(),
            description: None,
            scope,
            choices: choices
                .iter()
                .map(|(value, label)| auriga_protocol::SessionOptionChoiceWire {
                    value: (*value).to_owned(),
                    label: (*label).to_owned(),
                    description: None,
                })
                .collect(),
            default_value: Some(default_value.to_owned()),
        }
    }

    fn rich_acp_caps_fixture() -> HarnessCapabilities {
        use auriga_protocol::SessionOptionScopeWire;

        HarnessCapabilities {
            models: vec!["claude-sonnet".to_owned()],
            default_model: Some("claude-sonnet".to_owned()),
            permission_modes: vec![HarnessPermissionModeWire {
                id: "read-only".to_owned(),
                label: "只读".to_owned(),
                description: None,
                dangerous: false,
            }],
            default_permission_mode: Some("read-only".to_owned()),
            option_descriptors: vec![
                option_descriptor_fixture(
                    "context_window",
                    SessionOptionScopeWire::Session,
                    &[("200k", "200k"), ("1m", "1M")],
                    "200k",
                ),
                option_descriptor_fixture(
                    "thinking_mode",
                    SessionOptionScopeWire::Turn,
                    &[("balanced", "Balanced"), ("deep", "Deep")],
                    "balanced",
                ),
            ],
            ..HarnessCapabilities::default()
        }
    }

    fn partial_fail_caps_fixture() -> HarnessCapabilities {
        use auriga_protocol::SessionOptionScopeWire;

        HarnessCapabilities {
            models: vec!["m-v1".to_owned(), "m-v2".to_owned()],
            default_model: Some("m-v1".to_owned()),
            permission_modes: vec![
                HarnessPermissionModeWire {
                    id: "read-only".to_owned(),
                    label: "只读".to_owned(),
                    description: None,
                    dangerous: false,
                },
                HarnessPermissionModeWire {
                    id: "workspace-write".to_owned(),
                    label: "工作区可写".to_owned(),
                    description: None,
                    dangerous: false,
                },
            ],
            default_permission_mode: Some("read-only".to_owned()),
            option_descriptors: vec![option_descriptor_fixture(
                "sandbox_tier",
                SessionOptionScopeWire::Session,
                &[("std", "Std"), ("strict", "Strict")],
                "std",
            )],
            ..HarnessCapabilities::default()
        }
    }

    async fn create_session_with_options(
        app: &ControlPlaneApp,
        owner: &crate::domain::trust::ConnectionGrant,
        idempotency_key: &str,
        harness_id: &str,
        model: Option<&str>,
        permission_mode: Option<&str>,
        session_options: std::collections::BTreeMap<String, String>,
    ) -> String {
        match app
            .execute_idempotent_command(
                owner,
                idempotency_key,
                CommandPayload::SessionCreate(SessionCreateParams {
                    workspace_path: "D:/repo".to_owned(),
                    harness_id: harness_id.to_owned(),
                    title: None,
                    model: model.map(str::to_owned),
                    permission_mode: permission_mode.map(str::to_owned),
                    use_worktree: None,
                    base_branch: None,
                    new_branch: None,
                    session_options,
                }),
            )
            .await
        {
            CommandOutcome::Ok {
                response: CommandResponse::SessionCreate(res),
            } => res.session_id,
            other => panic!("create session failed: {other:?}"),
        }
    }

    async fn prompt_with_turn_options(
        app: &ControlPlaneApp,
        owner: &crate::domain::trust::ConnectionGrant,
        idempotency_key: &str,
        session_id: &str,
        text: &str,
        turn_options: std::collections::BTreeMap<String, String>,
    ) -> CommandOutcome {
        app.execute_idempotent_command(
            owner,
            idempotency_key,
            CommandPayload::SessionPrompt(SessionPromptParams {
                session_id: session_id.to_owned(),
                text: text.to_owned(),
                attachment_blob_ids: Vec::new(),
                effort: None,
                turn_options,
            }),
        )
        .await
    }

    #[tokio::test]
    async fn sess_040_session_and_turn_options_validation_default_stripping_and_zero_override_e2e()
    {
        use std::collections::BTreeMap;

        let state = Arc::new(Cp1TestHarnessState::default());
        state
            .caps_by_harness
            .lock()
            .expect("caps")
            .insert("rich-acp".to_owned(), rich_acp_caps_fixture());
        state
            .caps_by_harness
            .lock()
            .expect("caps")
            .insert("plain-acp".to_owned(), HarnessCapabilities::default());

        let (app, trust) = build_424_app(
            AppConfig::new("node-sess-040"),
            Arc::clone(&state),
            Arc::new(CountingSnapshotSink::default()),
        );
        let owner = owner_grant(&trust);

        // 1. 传入与 defaultValue 相等的 session_options/turn_options 时均被控制面剥离，实现零覆写。
        let sid_default = create_session_with_options(
            &app,
            &owner,
            "s40-create-default",
            "rich-acp",
            Some("claude-sonnet"),
            Some("read-only"),
            BTreeMap::from([("context_window".to_owned(), "200k".to_owned())]),
        )
        .await;
        assert!(matches!(
            prompt_with_turn_options(
                &app,
                &owner,
                "s40-prompt-default-turn",
                &sid_default,
                "hello",
                BTreeMap::from([("thinking_mode".to_owned(), "balanced".to_owned())]),
            )
            .await,
            CommandOutcome::Ok { .. }
        ));
        {
            let calls = state.start_with_config_calls.lock().expect("starts");
            assert_eq!(calls.len(), 1);
            assert!(calls[0].1.model.is_none());
            assert!(calls[0].1.permission_mode.is_none());
            assert!(calls[0].1.session_options.is_empty());
            let turns = state.turn_option_prompts.lock().expect("turns");
            assert_eq!(turns.len(), 1);
            assert!(turns[0].is_empty());
        }

        // 2. 非默认值进入初始配置与 turnOptions 透传；卸载后再 prompt(无选项) 不产生二轮 set_session_config。
        assert_sess_040_custom_override_and_resume(&app, &owner, &state).await;

        // 3. 拒绝未声明驱动与作用域错误，以及冷态未探测/未声明会话上的非法或未声明 turnOptions 前置零唤醒拦截。
        let calls_before_cold = state.start_with_config_calls.lock().expect("starts").len();
        let sid_cold_plain =
            create_session_id(&app, &owner, "s40-cold-plain", "plain-acp", None, None).await;
        assert_sess_040_option_rejections(&app, &owner, &sid_default, &sid_cold_plain).await;
        assert_eq!(
            state.start_with_config_calls.lock().expect("starts").len(),
            calls_before_cold,
            "冷态非法或未声明 turnOptions 必须前置直拒，绝不唤醒底层子进程"
        );
        app.shutdown_sessions().await;
    }

    async fn assert_sess_040_custom_override_and_resume(
        app: &ControlPlaneApp,
        owner: &crate::domain::trust::ConnectionGrant,
        state: &Cp1TestHarnessState,
    ) {
        use std::collections::BTreeMap;

        let sid_custom = create_session_with_options(
            app,
            owner,
            "s40-create-custom",
            "rich-acp",
            None,
            None,
            BTreeMap::from([("context_window".to_owned(), "1m".to_owned())]),
        )
        .await;
        assert!(matches!(
            prompt_with_turn_options(
                app,
                owner,
                "s40-prompt-deep",
                &sid_custom,
                "deep think",
                BTreeMap::from([("thinking_mode".to_owned(), "deep".to_owned())]),
            )
            .await,
            CommandOutcome::Ok { .. }
        ));
        {
            let calls = state.start_with_config_calls.lock().expect("starts");
            assert_eq!(
                calls[1].1.session_options,
                BTreeMap::from([("context_window".to_owned(), "1m".to_owned())])
            );
            let turns = state.turn_option_prompts.lock().expect("turns");
            assert_eq!(
                turns.last().expect("deep turn"),
                &BTreeMap::from([("thinking_mode".to_owned(), "deep".to_owned())])
            );
        }
        app.unload_session(&sid_custom).await;
        assert!(matches!(
            prompt_with_turn_options(
                app,
                owner,
                "s40-prompt-resumed",
                &sid_custom,
                "after resume",
                BTreeMap::new(),
            )
            .await,
            CommandOutcome::Ok { .. }
        ));
        assert_eq!(state.set_config_calls.load(Ordering::SeqCst), 0);
    }

    async fn assert_sess_040_option_rejections(
        app: &ControlPlaneApp,
        owner: &crate::domain::trust::ConnectionGrant,
        sid_default: &str,
        sid_cold_plain: &str,
    ) {
        use std::collections::BTreeMap;

        let bad_ext = app
            .execute_idempotent_command(
                owner,
                "s40-bad-ext-turn",
                CommandPayload::ExternalSessionPrompt(
                    auriga_protocol::ExternalSessionPromptParams {
                        workspace_path: "D:/repo".to_owned(),
                        harness_id: "plain-acp".to_owned(),
                        native_session_id: "nat-ext-40".to_owned(),
                        title: None,
                        text: Some("probe".to_owned()),
                        attachment_blob_ids: Vec::new(),
                        effort: None,
                        turn_options: BTreeMap::from([(
                            "thinking_mode".to_owned(),
                            "deep".to_owned(),
                        )]),
                    },
                ),
            )
            .await;
        assert!(matches!(
            bad_ext,
            CommandOutcome::Err {
                category: ContractErrorCategory::CapabilityUnsupported,
                ..
            }
        ));
        let bad_scope = prompt_with_turn_options(
            app,
            owner,
            "s40-bad-scope",
            sid_default,
            "wrong scope",
            BTreeMap::from([("context_window".to_owned(), "1m".to_owned())]),
        )
        .await;
        assert!(matches!(
            bad_scope,
            CommandOutcome::Err {
                category: ContractErrorCategory::InvalidRequest,
                ..
            }
        ));
        let bad_undeclared = prompt_with_turn_options(
            app,
            owner,
            "s40-bad-undeclared",
            sid_default,
            "undeclared opt",
            BTreeMap::from([("unknown_turn_key".to_owned(), "v".to_owned())]),
        )
        .await;
        assert!(matches!(
            bad_undeclared,
            CommandOutcome::Err {
                category: ContractErrorCategory::CapabilityUnsupported,
                ..
            }
        ));
        let cold_reserved = prompt_with_turn_options(
            app,
            owner,
            "s40-cold-reserved",
            sid_cold_plain,
            "reserved cold",
            BTreeMap::from([("model".to_owned(), "spoof".to_owned())]),
        )
        .await;
        assert!(matches!(
            cold_reserved,
            CommandOutcome::Err {
                category: ContractErrorCategory::InvalidRequest,
                ..
            }
        ));
        let cold_undeclared = prompt_with_turn_options(
            app,
            owner,
            "s40-cold-undeclared",
            sid_cold_plain,
            "undeclared cold",
            BTreeMap::from([("unknown_cold".to_owned(), "x".to_owned())]),
        )
        .await;
        assert!(matches!(
            cold_undeclared,
            CommandOutcome::Err {
                category: ContractErrorCategory::CapabilityUnsupported,
                ..
            }
        ));
    }

    async fn assert_partial_watch_and_list_sync(
        app: &ControlPlaneApp,
        owner: &crate::domain::trust::ConnectionGrant,
        watch_rx: &mut tokio::sync::watch::Receiver<u64>,
        rev_before: u64,
        session_id: &str,
    ) {
        let mut saw_partial = false;
        let deadline = tokio::time::Instant::now() + Duration::from_secs(2);
        while tokio::time::Instant::now() < deadline {
            if *watch_rx.borrow_and_update() > rev_before
                && let WatchState::SessionsSummary(items) = app
                    .read_watch_snapshot(owner, WatchTopic::SessionsSummary)
                    .await
                    .expect("watch read")
                && let Some(sum) = items.iter().find(|s| s.session_id == session_id)
                && sum.permission_mode.as_deref() == Some("workspace-write")
            {
                assert_eq!(sum.model.as_deref(), Some("m-v1"));
                assert_eq!(
                    sum.session_options.get("sandbox_tier").map(String::as_str),
                    Some("strict")
                );
                saw_partial = true;
                break;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        assert!(
            saw_partial,
            "局部生效字段未及时推送到 SessionsSummary Watch"
        );

        let CommandOutcome::Ok {
            response: CommandResponse::SessionList(list),
        } = app
            .execute_idempotent_command(
                owner,
                "s41-list",
                CommandPayload::SessionList(SessionListParams {
                    include_archived: false,
                }),
            )
            .await
        else {
            panic!("expected SessionList");
        };
        let sum = list
            .sessions
            .iter()
            .find(|s| s.session_id == session_id)
            .expect("summary");
        assert_eq!(sum.model.as_deref(), Some("m-v1"));
        assert_eq!(sum.permission_mode.as_deref(), Some("workspace-write"));
        assert_eq!(
            sum.session_options.get("sandbox_tier").map(String::as_str),
            Some("strict")
        );
    }

    #[tokio::test]
    async fn sess_041_partial_config_apply_error_syncs_applied_patch_snapshot_and_watch() {
        use std::collections::BTreeMap;

        let state = Arc::new(Cp1TestHarnessState::default());
        state
            .caps_by_harness
            .lock()
            .expect("caps")
            .insert("acp-partial".to_owned(), partial_fail_caps_fixture());
        *state.opened_initial_model.lock().expect("m") = Some("m-v1".to_owned());
        *state.opened_initial_mode.lock().expect("pm") = Some("read-only".to_owned());

        let (app, trust) = build_424_app(
            AppConfig::new("node-sess-041"),
            Arc::clone(&state),
            Arc::new(CountingSnapshotSink::default()),
        );
        let owner = owner_grant(&trust);
        let sid = create_session_id(&app, &owner, "s41-create", "acp-partial", None, None).await;
        assert!(matches!(
            prompt_with_turn_options(&app, &owner, "s41-warmup", &sid, "warmup", BTreeMap::new())
                .await,
            CommandOutcome::Ok { .. }
        ));

        let mut watch_rx = app.subscribe_watch_revisions();
        let rev_before = *watch_rx.borrow_and_update();
        *state.partial_set_config_error.lock().expect("inject") = Some(
            crate::ports::harness::SessionConfigApplyError::with_applied_patch(
                ContractErrorCategory::CapabilityUnsupported,
                crate::ports::harness::SessionOptionPatch {
                    model: None,
                    permission_mode: Some("workspace-write".to_owned()),
                    session_options: BTreeMap::from([(
                        "sandbox_tier".to_owned(),
                        "strict".to_owned(),
                    )]),
                },
            ),
        );

        let upd = app
            .execute_idempotent_command(
                &owner,
                "s41-partial-upd",
                CommandPayload::SessionConfigUpdate(SessionConfigUpdateParams {
                    session_id: sid.clone(),
                    model: Some("m-v2".to_owned()),
                    permission_mode: Some("workspace-write".to_owned()),
                    session_options: BTreeMap::from([(
                        "sandbox_tier".to_owned(),
                        "strict".to_owned(),
                    )]),
                }),
            )
            .await;
        assert!(matches!(
            upd,
            CommandOutcome::Err {
                category: ContractErrorCategory::CapabilityUnsupported,
                ..
            }
        ));

        assert_partial_watch_and_list_sync(&app, &owner, &mut watch_rx, rev_before, &sid).await;
        assert_sess_041_full_fail_and_resume_consistency(&app, &owner, &state, &mut watch_rx, &sid)
            .await;
        app.shutdown_sessions().await;
    }

    async fn assert_sess_041_full_fail_and_resume_consistency(
        app: &ControlPlaneApp,
        owner: &crate::domain::trust::ConnectionGrant,
        state: &Cp1TestHarnessState,
        watch_rx: &mut tokio::sync::watch::Receiver<u64>,
        sid: &str,
    ) {
        use std::collections::BTreeMap;

        // 空 applied_patch 全失败对照组：原 model / permissionMode / sessionOptions 不发生任何漂移。
        *state.partial_set_config_error.lock().expect("inject full") =
            Some(crate::ports::harness::SessionConfigApplyError::new(
                ContractErrorCategory::CapabilityUnsupported,
            ));
        let full_fail = app
            .execute_idempotent_command(
                owner,
                "s41-full-fail",
                CommandPayload::SessionConfigUpdate(SessionConfigUpdateParams {
                    session_id: sid.to_owned(),
                    model: Some("m-v2".to_owned()),
                    permission_mode: Some("read-only".to_owned()),
                    session_options: BTreeMap::new(),
                }),
            )
            .await;
        assert!(matches!(
            full_fail,
            CommandOutcome::Err {
                category: ContractErrorCategory::CapabilityUnsupported,
                ..
            }
        ));

        // 卸载后执行 resume（无选项 prompt）：同步 mock 远端已局部落地的持久化态，保持 workspace-write + strict，不触发二次 set_session_config 覆写。
        *state.opened_initial_mode.lock().expect("pm") = Some("workspace-write".to_owned());
        *state.opened_initial_session_options.lock().expect("opts") =
            BTreeMap::from([("sandbox_tier".to_owned(), "strict".to_owned())]);
        app.unload_session(sid).await;
        let rev_before_resume = *watch_rx.borrow_and_update();
        let sets_before_resume = state.set_config_calls.load(Ordering::SeqCst);
        assert!(matches!(
            prompt_with_turn_options(
                app,
                owner,
                "s41-resume",
                sid,
                "resume check",
                BTreeMap::new()
            )
            .await,
            CommandOutcome::Ok { .. }
        ));
        assert_eq!(
            state.set_config_calls.load(Ordering::SeqCst),
            sets_before_resume
        );
        assert_partial_watch_and_list_sync(app, owner, watch_rx, rev_before_resume, sid).await;
    }
}
