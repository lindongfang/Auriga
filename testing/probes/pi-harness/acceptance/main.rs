use acp_remote::adapters::acp::node_configuration_profile::parse_profile;
use acp_remote::platform::process_owner::{OwnedProcess, ProcessSpec};
use serde_json::{Value, json};
use std::{env, error::Error, time::Duration};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::time::{Instant, timeout};

#[tokio::main]
async fn main() -> Result<(), Box<dyn Error>> {
    let mut args = env::args_os().skip(1);
    let profile = args.next().ok_or("missing profile")?;
    if profile == "supervise" {
        let spec = args.next().ok_or("missing spec")?;
        let ready = args.next().ok_or("missing ready path")?;
        // Tokio console reads can remain blocked after cancellation. Exit after the
        // Job owner and control socket have been dropped and the report flushed.
        let result = supervise(spec.into(), ready.into()).await;
        if result.is_err() {
            eprintln!("supervision failed");
        }
        std::process::exit(if result.is_ok() { 0 } else { 1 });
    }
    let bytes = std::fs::read(profile)?;
    let draft = parse_profile(bytes.clone()).map_err(|_| "profile rejected")?;
    if draft.document() != bytes {
        return Err("profile document changed".into());
    }
    let spec = ProcessSpec {
        executable: args.next().ok_or("missing node")?.into(),
        args: vec![args.next().ok_or("missing adapter")?],
        cwd: env::current_dir()?,
        env: Vec::new(),
    };
    let mut child = OwnedProcess::spawn(spec, Instant::now() + Duration::from_secs(10)).await?;
    let mut io = child.take_io()?;
    let exchange = timeout(Duration::from_secs(30), async {
        let mut lines = BufReader::new(io.stdout).lines();
        for (id, method, params) in [
            (
                1,
                "initialize",
                json!({"protocolVersion":1,"clientCapabilities":{}}),
            ),
            (
                2,
                "session/new",
                json!({"cwd":env::current_dir()?,"mcpServers":[]}),
            ),
        ] {
            let msg = json!({"jsonrpc":"2.0","id":id,"method":method,"params":params});
            io.stdin.write_all(format!("{msg}\n").as_bytes()).await?;
            let reply: Value = serde_json::from_str(&lines.next_line().await?.ok_or("early EOF")?)?;
            if reply["id"] != id
                || (id == 1 && reply["result"]["protocolVersion"] != 1)
                || (id == 2 && reply["error"]["code"] != -32000)
            {
                return Err::<(), Box<dyn Error>>("unexpected ACP response".into());
            }
        }
        Ok(())
    })
    .await;
    drop(io.stdin);
    let report = child
        .shutdown(Instant::now() + Duration::from_secs(3))
        .await?;
    println!(
        "{}",
        json!({"active_processes":report.active_processes,"shutdown":format!("{:?}", report.disposition)})
    );
    if report.active_processes != 0 {
        return Err("Job still active".into());
    }
    exchange??;
    Ok(())
}

async fn supervise(
    spec_path: std::path::PathBuf,
    ready: std::path::PathBuf,
) -> Result<(), Box<dyn Error>> {
    use tokio::{io, net::TcpListener};
    let v: Value = serde_json::from_slice(&std::fs::read(spec_path)?)?;
    let spec = ProcessSpec {
        executable: v["executable"].as_str().ok_or("missing executable")?.into(),
        cwd: v["cwd"].as_str().ok_or("missing cwd")?.into(),
        args: serde_json::from_value::<Vec<String>>(v["args"].clone())?
            .into_iter()
            .map(Into::into)
            .collect(),
        env: serde_json::from_value::<std::collections::BTreeMap<String, String>>(
            v["env"].clone(),
        )?
        .into_iter()
        .map(|(k, v)| (k.into(), v.into()))
        .collect(),
    };
    let listener = TcpListener::bind(("127.0.0.1", 0)).await?;
    let mut child = OwnedProcess::spawn(spec, Instant::now() + Duration::from_secs(15)).await?;
    let mut pipes = child.take_io()?;
    let (eof_signal, eof) = tokio::sync::oneshot::channel();
    let input = tokio::spawn(async move {
        let result = io::copy(&mut io::stdin(), &mut pipes.stdin).await;
        drop(pipes.stdin);
        if result.is_ok() {
            let _ = eof_signal.send(());
        }
    });
    let forward = v["inheritStdio"].as_bool().ok_or("missing stdio flag")?;
    let output = tokio::spawn(async move {
        if forward {
            io::copy(&mut pipes.stdout, &mut io::stdout()).await
        } else {
            io::copy(&mut pipes.stdout, &mut io::sink()).await
        }
    });
    let errors = tokio::spawn(async move { io::copy(&mut pipes.stderr, &mut io::sink()).await });
    let temp = ready.with_extension("tmp");
    std::fs::write(
        &temp,
        json!({"pid": child.id(), "controlPort":listener.local_addr()?.port()}).to_string(),
    )?;
    std::fs::rename(temp, &ready)?;
    // Poll complete Job accounting through shutdown's grace period. Cancellation
    // preserves ownership when the control request supplies a shorter deadline.
    let (report, socket) = tokio::select! {
        result = child.shutdown(Instant::now()+Duration::from_secs(86400)) => (result?,None),
        _ = async {
            if eof.await.is_err() { std::future::pending::<()>().await; }
            // Give a client closing stdin time to submit its explicit grace period.
            tokio::time::sleep(Duration::from_secs(1)).await;
        } => {
            output.abort(); errors.abort();
            (child.shutdown(Instant::now()+Duration::from_secs(5)).await?, None)
        },
        connection = listener.accept() => {
            let mut stream = BufReader::new(connection?.0);
            let mut line = String::new();
            timeout(Duration::from_secs(2),stream.read_line(&mut line)).await??;
            let ms = serde_json::from_str::<Value>(&line)?["timeoutMs"].as_u64().ok_or("missing timeout")?.min(30000);
            input.abort(); output.abort(); errors.abort();
            (child.shutdown(Instant::now()+Duration::from_millis(ms)).await?,Some(stream.into_inner()))
        }
    };
    input.abort();
    errors.abort();
    if !output.is_finished() && socket.is_none() {
        let _ = timeout(Duration::from_secs(1), output).await;
    }
    let line = format!(
        "{}\n",
        json!({"disposition": format!("{:?}",report.disposition),"active_processes":report.active_processes,"root_exit_code":report.root_exit_code})
    );
    std::fs::write(ready.with_extension("report"), &line)?;
    if let Some(mut stream) = socket {
        stream.write_all(line.as_bytes()).await?;
        stream.flush().await?;
    }
    if report.active_processes != 0 {
        return Err("Job still active".into());
    }
    Ok(())
}
