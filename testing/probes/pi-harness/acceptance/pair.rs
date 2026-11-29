use acp_remote::ipc::{LocalIpcAddress, begin_pairing};
use std::{
    env,
    error::Error,
    io::{self, Write},
    path::Path,
};

#[tokio::main]
async fn main() -> Result<(), Box<dyn Error>> {
    let dir = env::args()
        .nth(1)
        .ok_or("missing temporary data directory")?;
    let expected = env::args().nth(2).ok_or("missing browser name")?;
    let address = LocalIpcAddress::for_data_directory(Path::new(&dir))?;
    let (mut session, start) = begin_pairing(&address).await?;
    // Private pipe to the isolated browser driver.
    println!("{}", start.code);
    io::stdout().flush()?;
    let claim = session.next_event().await?;
    if claim.event != "pending_confirmation" || claim.display_name.as_deref() != Some(&expected) {
        session.reject().await?;
        return Err("unexpected pairing claim".into());
    }
    session.approve().await?;
    if session.next_event().await?.event != "approved" {
        return Err("approval failed".into());
    }
    Ok(())
}
