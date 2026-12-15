//! 对照包格式、原始载荷、安装前目标、暂存清理结果与首次重新分发。
use super::*;
use layouts::count;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Identity {
    Same,
    Other,
    Missing,
}

pub(super) fn bundle(src: &Source, path: &Path, output: &Path, version: u32) {
    let data = fs::read(path).unwrap();
    let manifest = BackupManifest {
        format_version: 1,
        product_version: env!("CARGO_PKG_VERSION").into(),
        created_at_ms: now(),
        node_id: src.node.clone(),
        identity_fingerprint: src.fingerprint.clone(),
        control_schema_version: version,
        control_db_sha256: format!("{:x}", Sha256::digest(&data)),
        control_db_bytes: u64::try_from(data.len()).unwrap(),
        excludes_transcript_db: true,
    };
    let encoded = serde_json::to_vec(&manifest).unwrap();
    let mut bytes = backup::BACKUP_MAGIC.to_vec();
    bytes.extend_from_slice(&u32::try_from(encoded.len()).unwrap().to_be_bytes());
    bytes.extend_from_slice(&encoded);
    bytes.extend_from_slice(&data);
    fs::write(output, bytes).unwrap();
}

fn hash(path: &Path) -> Vec<u8> {
    Sha256::digest(fs::read(path).unwrap()).to_vec()
}

impl Source {
    pub(super) fn pack(&self) {
        // create_offline_backup 会先迁移。保留与 daem_011 相同的历史包入口。
        bundle(self, &self.raw(), &self.package(), self.layout.version());
        let raw = fs::read(self.package()).unwrap();
        assert!(raw.starts_with(backup::BACKUP_MAGIC));
        let start = backup::BACKUP_MAGIC.len();
        let len = u32::from_be_bytes(raw[start..start + 4].try_into().unwrap());
        let from = start + 4 + usize::try_from(len).unwrap();
        let manifest: BackupManifest = serde_json::from_slice(&raw[start + 4..from]).unwrap();
        let checked = backup::verify_backup(&self.package()).unwrap();
        let verify = Command::new(auri_bin_path())
            .args(["backup", "verify", "--input"])
            .arg(self.package())
            .stdin(Stdio::null())
            .output()
            .unwrap();
        assert!(verify.status.success(), "historic backup verify");
        assert!(checked.manifest.eq(&manifest));
        assert_eq!(manifest.format_version, 1);
        assert_eq!(manifest.control_schema_version, self.layout.version());
        assert!(manifest.excludes_transcript_db);
        let payload = &raw[from..];
        assert!(payload.eq(&fs::read(self.raw()).unwrap()));
        assert!(format!("{:x}", Sha256::digest(payload)).eq(&manifest.control_db_sha256));
        let unpacked = self.root.sub("unpacked.db");
        fs::write(&unpacked, payload).unwrap();
        let db = read(&unpacked);
        self.check_old(&db);
        for table in ["transcript_events", "transcript_sessions", "blobs"] {
            assert!(!db.table_exists(None, table).unwrap());
        }
    }

    pub(super) async fn restores(&self) {
        let before = hash(&self.package());
        let other = TempTestDir::new("other");
        start(&other).shutdown().await;
        let missing = TempTestDir::new("missing");
        let data = missing.sub("data");
        fs::create_dir(&data).unwrap();
        SqliteControlStore::open(data.join("control.db"), ControlStoreConfig::default())
            .unwrap()
            .shutdown()
            .unwrap();
        for (root, identity) in [
            (&self.root, Identity::Same),
            (&other, Identity::Other),
            (&missing, Identity::Missing),
        ] {
            self.install(root, identity).await;
            assert!(hash(&self.package()).eq(&before));
        }
    }

    async fn install(&self, root: &TempTestDir, identity: Identity) {
        let data = root.sub("data");
        let path = data.join("control.db");
        let target = hash(&path);
        let transcript = data.join("transcript.db");
        let old_history = transcript.exists().then(|| hash(&transcript));
        let old = fingerprint(&data);
        match identity {
            Identity::Same => assert!(old.as_ref().eq(&Some(&self.fingerprint))),
            Identity::Other => assert!(old.as_ref().is_some_and(|fp| fp != &self.fingerprint)),
            Identity::Missing => {
                assert!(old.is_none());
                assert!(backup::read_node_anchor_if_exists(&data).unwrap().is_none());
            }
        }
        let keep = identity == Identity::Same;
        let mut output = Vec::new();
        let outcome = backup::restore_backup_with_policy_and_terminal(
            &data,
            &self.package(),
            true,
            &policy(&data),
            &mut Cursor::new(b"RESTORE\n"),
            &mut output,
        )
        .expect("synthetic terminal restore");
        let expected = if keep {
            RestoreIdentityMode::SameMachinePreserved
        } else {
            RestoreIdentityMode::CrossMachineRotated
        };
        assert_eq!(outcome.mode, expected);
        assert_eq!(outcome.paired_devices_count, if keep { 2 } else { 0 });
        assert!(std::str::from_utf8(&output).unwrap().contains(if keep {
            "同机恢复"
        } else {
            "跨机/缺失锚点恢复"
        }));
        let saved = fingerprint(&data).unwrap();
        assert!(saved.eq(&outcome.identity_fingerprint));
        assert_eq!(saved == self.fingerprint, keep);
        assert_eq!(old.as_ref() == Some(&saved), keep);
        assert_eq!(outcome.node_id == self.node, keep);
        assert!(hash(outcome.pre_restore_backup_path.as_ref().unwrap()).eq(&target));
        assert!(
            transcript
                .exists()
                .then(|| hash(&transcript))
                .eq(&old_history)
        );
        self.before_start(&path, keep);
        self.after_install(root, &outcome, keep).await;
        eprintln!(
            "DREG-011 layout={:?} format=1 terminal=synthetic target={identity:?} keep={keep} after_regrant=1",
            self.layout
        );
    }

    fn before_start(&self, path: &Path, keep: bool) {
        {
            let db = read(path);
            for name in [
                "extension_policy",
                "extension_grants",
                "extension_publication",
                "extension_delivery",
            ] {
                assert_eq!(count(&db, name), 0);
            }
            if keep {
                self.check_receipts(&db, true);
                assert_eq!(
                    count(&db, "command_idempotency"),
                    if self.layout.typed() { 3 } else { 4 }
                );
            } else {
                self.versions(&db, true);
                for name in ["command_idempotency", "paired_devices", "push_targets"] {
                    assert_eq!(count(&db, name), 0);
                }
            }
        }
        self.indexes(path, true, !keep);
    }

    async fn after_install(
        &self,
        root: &TempTestDir,
        outcome: &backup::RestoreOutcome,
        keep: bool,
    ) {
        let events = Arc::new(Events::default());
        observe_next_start(events.clone());
        let host = start(root);
        assert!(
            host.node_id() == outcome.node_id
                && host.identity_fingerprint() == outcome.identity_fingerprint
        );
        check_identity(&host, keep);
        if keep {
            self.replay(&host, true).await;
        }
        let mut o = owner(&host, true).await;
        let initial = o.status(COUNTER).await;
        assert!(!initial.enabled && initial.grants.is_empty());
        assert_eq!(initial.received + initial.pending, 0);
        o.change("enable", COUNTER, Op::Enable, None).await;
        o.change("grant", COUNTER, Op::Grant, GRANT).await;
        o.wait(COUNTER, 0).await;
        events.publish(&self.session);
        o.wait(COUNTER, 1).await;
        drop(o);
        host.shutdown().await;
        let db = read(&root.sub("data").join("control.db"));
        assert_eq!(count(&db, "extension_publication"), 1);
        assert_eq!(count(&db, "extension_delivery"), 1);
        let received = events.received.lock().unwrap();
        assert_eq!(received.len(), 1);
        assert!(received[0] != "a".repeat(64) && received[0] != "b".repeat(64));
        let published: String = db
            .query_row("SELECT event FROM extension_publication", [], |r| r.get(0))
            .unwrap();
        assert!(published.eq(&received[0]));
    }
}
