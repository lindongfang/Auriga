use super::*;
use std::{path::Path, time::Duration};

#[tokio::test(start_paused = true)]
async fn replaced_and_expired_codes_and_tickets_cannot_connect() -> anyhow::Result<()> {
    let target = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target");
    std::fs::create_dir_all(&target)?;
    let directory = tempfile::tempdir_in(target)?;
    let origins = Origins::new("127.0.0.1:8787".parse()?, None, &[])?;
    let node = Node::new(
        AccessStore::open(directory.path(), None)?,
        origins,
        crate::domains::direct::DirectChatDomain::new(crate::kernel::session::SessionService::new(
            crate::kernel::runtime::PluginRuntimeFacade::new(auriga_harness::PluginHost::new()),
        )),
        super::super::DirectPolicy {
            approval_timeout: 300,
            trusted: vec![],
        },
    );
    let first = node.run(|a| a.new_pairing()).await.unwrap();
    let second = node.run(|a| a.new_pairing()).await.unwrap();
    assert!(matches!(
        node.run(move |a| a.pair(&first, "old")).await,
        Err(Error::Rejected(StatusCode::UNAUTHORIZED))
    ));
    tokio::time::advance(Duration::from_secs(180)).await;
    assert!(matches!(
        node.run(move |a| a.pair(&second, "expired")).await,
        Err(Error::Rejected(StatusCode::UNAUTHORIZED))
    ));
    let ticket = node
        .run(|a| {
            let code = a.new_pairing()?;
            let device = a.pair(&code, "phone")?;
            a.issue_ticket(&device.access_token)
        })
        .await
        .unwrap();
    tokio::time::advance(Duration::from_secs(45)).await;
    assert!(matches!(
        node.run(move |a| a.redeem(&ticket)).await,
        Err(Error::Rejected(StatusCode::UNAUTHORIZED))
    ));
    Ok(())
}
