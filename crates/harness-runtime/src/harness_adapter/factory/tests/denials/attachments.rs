//! 通过工厂交付的实际读取器验证调用边界，避免仅凭外层错误判断文件是否已打开。
use super::*;
use std::{fs::File, io::Write, path::PathBuf};

const BODY: &str = "  原文\n";
const BYTES: [u8; 4] = [1, 2, 3, 4];

struct Guard {
    file: PathBuf,
    opens: AtomicUsize,
}

impl Guard {
    fn new() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let file = std::env::temp_dir().join(format!(
            "auriga-binding-{}-{}.dat",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        File::create_new(&file).unwrap().write_all(&BYTES).unwrap();
        Self {
            file,
            opens: AtomicUsize::new(0),
        }
    }
}

impl Drop for Guard {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.file);
    }
}

impl AttachmentAccessGuard for Guard {
    fn open(
        &self,
        root: &str,
        id: &str,
    ) -> Result<(PathBuf, File, u64, &'static str), DriverError> {
        assert_eq!(root, "root");
        self.opens.fetch_add(1, Ordering::Relaxed);
        if id == "other-session" {
            return Err(DriverError::Unauthorized);
        }
        assert!(matches!(id, "too-large" | "ok" | "next"));
        Ok((
            self.file.clone(),
            File::open(&self.file).unwrap(),
            4,
            "image/png",
        ))
    }
    fn verify_claimed_attachment(&self, _: &str, _: &str) -> Result<bool, DriverError> {
        unreachable!()
    }
}

struct ReadingSession {
    reader: Arc<Mutex<Option<Arc<dyn AttachmentReader>>>>,
    calls: AtomicUsize,
    reads: AtomicUsize,
}

impl ReadingSession {
    fn input(&self, text: &str, ids: &[String]) -> Result<(), DriverError> {
        self.calls.fetch_add(1, Ordering::Relaxed);
        assert_eq!(text, BODY);
        for id in ids {
            self.reads.fetch_add(1, Ordering::Relaxed);
            let reader = self.reader.lock().unwrap().clone().unwrap();
            let blob = reader.read(id, if id == "too-large" { 3 } else { 4 })?;
            assert_eq!(blob.bytes, BYTES);
            assert_eq!(blob.media_type, "image/png");
        }
        Ok(())
    }
}

impl HarnessSessionHandle for ReadingSession {
    fn prompt(&self, text: &str, ids: &[String]) -> BoxFuture<'_, Result<(), DriverError>> {
        let result = self.input(text, ids);
        Box::pin(async move { result })
    }
    fn prompt_with_effort<'a>(
        &'a self,
        text: &'a str,
        ids: &'a [String],
        effort: Option<&'a str>,
    ) -> BoxFuture<'a, Result<(), DriverError>> {
        assert!(effort.is_none());
        Box::pin(async move {
            self.input(text, ids)?;
            Err(NO)
        })
    }
    fn prompt_with_options<'a>(
        &'a self,
        text: &'a str,
        ids: &'a [String],
        _: &'a TurnPromptOptions,
    ) -> BoxFuture<'a, Result<(), DriverError>> {
        self.prompt(text, ids)
    }
    fn steer<'a>(
        &'a self,
        _: &'a str,
        _: &'a [String],
        _: &'a str,
    ) -> BoxFuture<'a, Result<String, DriverError>> {
        panic!("denied attachment reached steer")
    }
    fn structured(&self) -> Option<&dyn StructuredSession> {
        Some(self)
    }
    fn cancel(&self) -> BoxFuture<'_, Result<(), DriverError>> {
        Box::pin(async { Ok(()) })
    }
    fn shutdown(&self) -> BoxFuture<'_, Result<(), DriverError>> {
        Box::pin(async { Ok(()) })
    }
}

impl StructuredSession for ReadingSession {
    fn prompt_content<'a>(
        &'a self,
        _: &'a [ContentBlock],
        _: &'a TurnPromptOptions,
        _: mpsc::Sender<ContentDelta>,
    ) -> BoxFuture<'a, Result<(), DriverError>> {
        panic!("denied attachment reached structured input")
    }
}

#[tokio::test]
async fn dbnd_r1_scoped_reader_stops_before_all_retries() {
    for resume in [false, true] {
        let (registry, fixture, _) = rig(sample(), D::Fixed);
        let guard = Arc::new(Guard::new());
        let mut cfg = runtime(&fixture);
        cfg.attachment_guard = Some(guard.clone());
        let inner = Arc::new(ReadingSession {
            reader: fixture.reader.clone(),
            calls: AtomicUsize::new(0),
            reads: AtomicUsize::new(0),
        });
        *fixture.session_handle.lock().unwrap() = Some(inner.clone());
        let backend = registry.backend_for("fixture").unwrap();
        let handle = if resume {
            backend
                .resume_session(spec(), "yes".into(), cfg)
                .await
                .unwrap()
                .handle
        } else {
            backend
                .start_session_with_config(spec(), Patch::default(), cfg)
                .await
                .unwrap()
                .session
                .handle
        };
        let counts = || {
            (
                inner.calls.load(Ordering::Relaxed),
                inner.reads.load(Ordering::Relaxed),
                guard.opens.load(Ordering::Relaxed),
            )
        };
        let view = handle.structured().unwrap();
        for (id, cause, n) in [
            ("other-session", DriverError::Unauthorized, 1),
            ("too-large", BAD, 2),
        ] {
            assert_eq!(handle.prompt(BODY, &[id.into()]).await, Err(cause));
            assert!(
                handle
                    .effective_capabilities()
                    .unwrap()
                    .supports_image_attachments
            );
            assert_eq!(counts(), (n, n, n));
        }
        handle.prompt(BODY, &["ok".into()]).await.unwrap();
        assert_eq!(counts(), (3, 3, 3));
        assert_eq!(
            handle.prompt_with_effort(BODY, &["ok".into()], None).await,
            Err(NO)
        );
        assert_eq!(counts(), (4, 4, 4));
        let ids = ["next".into()];
        let options = TurnPromptOptions::default();
        assert_eq!(handle.prompt(BODY, &ids).await, Err(NO));
        assert_eq!(
            handle.prompt_with_options(BODY, &ids, &options).await,
            Err(NO)
        );
        assert_eq!(handle.steer(BODY, &ids, "turn").await, Err(NO));
        let (tx, mut rx) = mpsc::channel(1);
        let blocks = [ContentBlock::Attachment {
            blob_id: "next".into(),
        }];
        assert_eq!(view.prompt_content(&blocks, &options, tx).await, Err(NO));
        assert!(rx.recv().await.is_none());
        assert_eq!(counts(), (4, 4, 4));
        handle.prompt(BODY, &[]).await.unwrap();
        assert_eq!(counts(), (5, 4, 4));
    }
}
