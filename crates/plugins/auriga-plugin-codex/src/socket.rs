//! 官方 daemon 在 AF_UNIX 上使用 RFC 6455 文本帧。
use std::env;
use std::io::{self, BufReader, Read, Write};
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use auriga_platform::ipc::{LocalStream, connect_local, validate_af_unix_socket_path};
use base64::{Engine, engine::general_purpose::STANDARD};
use sha1::{Digest, Sha1};

pub const TIMEOUT: Duration = Duration::from_secs(25);
const MAX_MESSAGE: usize = 32 * 1024 * 1024;

fn invalid(detail: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, detail)
}

fn random<const N: usize>() -> io::Result<[u8; N]> {
    let mut bytes = [0; N];
    getrandom::fill(&mut bytes).map_err(|_| io::Error::other("IPC random source unavailable"))?;
    Ok(bytes)
}

fn connect() -> io::Result<LocalStream> {
    static START: Mutex<()> = Mutex::new(());
    let home = env::var_os("CODEX_HOME")
        .filter(|path| !path.is_empty())
        .map(PathBuf::from)
        .or_else(|| env::home_dir().map(|path| path.join(".codex")))
        .filter(|p| p.is_absolute())
        .ok_or_else(|| invalid("CODEX_HOME must be absolute"))?;
    let path = home
        .join("app-server-control")
        .join("app-server-control.sock");
    validate_af_unix_socket_path(path.to_str().unwrap_or_default())
        .map_err(|err| invalid(&format!("CODEX_HOME socket path: {err:?}")))?;
    let _guard = START.lock().unwrap_or_else(|err| err.into_inner());
    if let Ok(stream) = connect_local(&path, TIMEOUT) {
        return Ok(stream);
    }
    let mut launch = Command::new("codex.exe")
        .args(["app-server", "daemon", "start"])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()?;
    let deadline = Instant::now() + TIMEOUT;
    loop {
        if let Some(status) = launch.try_wait()? {
            if !status.success() {
                return Err(io::Error::other(format!(
                    "codex app-server daemon start: {status}"
                )));
            }
            return connect_local(&path, TIMEOUT);
        }
        if Instant::now() > deadline {
            return Err(io::Error::new(
                io::ErrorKind::TimedOut,
                "codex daemon start timed out",
            ));
        }
        std::thread::sleep(Duration::from_millis(50));
    }
}

pub fn open() -> io::Result<(BufReader<LocalStream>, LocalStream)> {
    let mut socket = connect()?;
    let key = STANDARD.encode(random::<16>()?);
    write!(
        socket,
        "GET / HTTP/1.1\r\nHost: localhost\r\nConnection: Upgrade\r\nUpgrade: websocket\r\nSec-WebSocket-Key: {key}\r\nSec-WebSocket-Version: 13\r\n\r\n"
    )?;
    let mut reader = BufReader::new(socket.try_clone()?);
    let mut response = Vec::new();
    while !response.ends_with(b"\r\n\r\n") {
        if response.len() >= 8192 {
            return Err(invalid("daemon handshake exceeds 8 KiB"));
        }
        response.push(read_bytes::<1>(&mut reader)?[0]);
    }
    let accept = STANDARD.encode(Sha1::digest(format!(
        "{key}258EAFA5-E914-47DA-95CA-C5AB0DC85B11"
    )));
    let text = std::str::from_utf8(&response).map_err(|_| invalid("bad daemon handshake"))?;
    let contains = |name: &str, value: &str| {
        text.lines().any(|line| {
            line.split_once(':').is_some_and(|(k, v)| {
                k.eq_ignore_ascii_case(name) && v.trim().eq_ignore_ascii_case(value)
            })
        })
    };
    if !text.starts_with("HTTP/1.1 101 ")
        || !contains("Upgrade", "websocket")
        || !contains("Connection", "upgrade")
        || !text.lines().any(|line| {
            line.split_once(':').is_some_and(|(name, val)| {
                name.eq_ignore_ascii_case("Sec-WebSocket-Accept") && val.trim() == accept
            })
        })
    {
        return Err(invalid("Codex daemon rejected the local WebSocket upgrade"));
    }
    Ok((reader, socket))
}

fn read_bytes<const N: usize>(reader: &mut impl Read) -> io::Result<[u8; N]> {
    let mut bytes = [0; N];
    reader.read_exact(&mut bytes)?;
    Ok(bytes)
}

pub fn send(writer: &mut impl Write, op: u8, body: &[u8]) -> io::Result<()> {
    if body.len() > MAX_MESSAGE {
        return Err(invalid("Codex request too large"));
    }
    let mask = random::<4>()?;
    let mut frame = Vec::with_capacity(body.len() + 14);
    frame.push(0x80 | op);
    match body.len() {
        n @ 0..=125 => frame.push(0x80 | n as u8),
        n @ 126..=65535 => {
            frame.push(0xfe);
            frame.extend_from_slice(&(n as u16).to_be_bytes());
        }
        n => {
            frame.push(0xff);
            frame.extend_from_slice(&(n as u64).to_be_bytes());
        }
    }
    frame.extend_from_slice(&mask);
    frame.extend(body.iter().enumerate().map(|(i, byte)| byte ^ mask[i % 4]));
    writer.write_all(&frame)
}

pub fn read(reader: &mut impl Read, writer: &Mutex<impl Write>) -> io::Result<serde_json::Value> {
    let mut data = Vec::new();
    let mut continued = false;
    loop {
        let [head, size] = read_bytes(reader)?;
        let op = head & 0xf;
        let end = head & 0x80 != 0;
        if head & 0x70 != 0 || size >= 128 || (op >= 8 && (!end || size > 125)) {
            return Err(invalid(
                "unexpected compressed, masked or split control frame",
            ));
        }
        let n = match size {
            126 => u16::from_be_bytes(read_bytes(reader)?) as u64,
            127 => u64::from_be_bytes(read_bytes(reader)?),
            n => n as u64,
        };
        if (size == 126 && n < 126) || (size == 127 && n < 65536) {
            return Err(invalid("non-minimal payload length"));
        }
        if n > (MAX_MESSAGE - data.len()) as u64 {
            return Err(invalid("Codex event too large"));
        }
        let offset = data.len();
        data.resize(offset + n as usize, 0);
        reader.read_exact(&mut data[offset..])?;
        match op {
            8 => {
                return Err(io::Error::new(
                    io::ErrorKind::ConnectionAborted,
                    "Codex daemon disconnected",
                ));
            }
            9 | 10 => {
                if op == 9 {
                    send(&mut *writer.lock().unwrap(), 10, &data[offset..])?;
                }
                data.truncate(offset);
            }
            1 if !continued => continued = true,
            0 if continued => (),
            _ => return Err(invalid("unexpected Codex frame type")),
        }
        if op < 8 && end {
            return serde_json::from_slice(&data).map_err(io::Error::from);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn split_text_keeps_unicode_separators_and_answers_interleaved_ping() {
        let text = "\"line\u{2028}paragraph\u{2029}\"";
        let mut wire = vec![1, 6];
        wire.extend_from_slice(&text.as_bytes()[..6]);
        wire.extend_from_slice(&[0x89, 1, 0x7f, 0x80, (text.len() - 6) as u8]);
        wire.extend_from_slice(&text.as_bytes()[6..]);
        let written = Mutex::new(Vec::new());
        let message = read(&mut wire.as_slice(), &written).unwrap();
        assert_eq!(message, "line\u{2028}paragraph\u{2029}");
        let pong = written.into_inner().unwrap();
        assert_eq!(&pong[..2], &[0x8a, 0x81]);
        assert_eq!(pong[6] ^ pong[2], 0x7f);
    }

    #[test]
    fn oversized_and_invalid_frames_fail_before_body_allocation() {
        for packet in [
            &[0x81, 127, 0, 0, 0, 0, 2, 0, 0, 1][..],
            &[0x81, 126, 0, 1],
            &[0x81, 128],
            &[0x09, 0],
            &[0x80, 0],
        ] {
            let error = read(&mut &packet[..], &Mutex::new(Vec::new())).unwrap_err();
            assert_eq!(error.kind(), io::ErrorKind::InvalidData);
        }
    }
}
