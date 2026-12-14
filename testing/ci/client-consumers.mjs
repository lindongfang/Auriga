// Exercise each feature set as a separate Cargo root, without workspace feature unification.
import { spawnSync } from 'node:child_process'
import { copyFileSync, mkdirSync, mkdtempSync, rmSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { fileURLToPath } from 'node:url'
import assert from 'node:assert/strict'

const root = fileURLToPath(new URL('../../', import.meta.url))
const temp = mkdtempSync(join(tmpdir(), 'auriga-consumer-'))
const client = JSON.stringify(join(root, 'crates/client'))
function cargo(cwd, args, missing) {
  const run = spawnSync('cargo', [...args, '--offline', '--manifest-path', join(cwd, 'Cargo.toml')], {
    cwd: root, encoding: 'utf8', timeout: 600000,
    env: { ...process.env, CARGO_TARGET_DIR: join(temp, 'target') },
  })
  if (run.error) throw run.error
  if (missing) {
    assert.equal(run.status, 101, run.stderr)
    if (missing === 'private-wire') {
      assert.match(run.stderr, /error\[E0616\].*inner.*private/)
      return
    }
    assert.match(run.stderr, /error\[E0432\]/)
    assert.ok(run.stderr.includes('auriga_client::' + missing), run.stderr)
  } else assert.equal(run.status, 0, run.stderr)
  return run.stdout
}

try {
  for (const features of [[], ['local'], ['remote'], ['local', 'remote'], ['native'], null]) {
    const name = features?.join('-') || (features ? 'core' : 'default')
    const cwd = join(temp, name)
    mkdirSync(join(cwd, 'src'), { recursive: true })
    copyFileSync(join(root, 'Cargo.lock'), join(cwd, 'Cargo.lock'))
    writeFileSync(join(cwd, 'Cargo.toml'), `[workspace]
[package]
name = "probe-${name}"
version = "0.0.0"
edition = "2024"
[dependencies]
auriga-client = { path = ${client}, default-features = ${features === null}, features = ${JSON.stringify(features ?? [])} }
`)
    const enabled = f => !features || features.includes('native') || features.includes(f)
    const local = enabled('local')
    const remote = enabled('remote')
    const main = join(cwd, 'src/main.rs')
    writeFileSync(main, `use auriga_client::Client;
fn main() {
    let _ = Client::connect_in_process;
    let _ = Client::command;
    let _ = Client::set_identifier_budget;
    let _ = Client::identifier_usage;
    ${local ? 'let _ = auriga_client::local::handshake; let _ = auriga_client::blob_ingress::upload_ephemeral_blob_via_ingress;' : ''}
    ${remote ? 'use auriga_client::remote::{RemoteConnection,Socket}; let _: fn(Socket)->RemoteConnection = |s| s; let _ = RemoteConnection::send; let _ = RemoteConnection::receive; let _ = RemoteConnection::close; let _ = auriga_client::Connected::<Socket>::into_parts; drop(auriga_client::remote::connect("", "", "", "", auriga_client::protocol::ClientKind::RemoteSessionClient, || None)); let _ = auriga_client::remote::https::send_https_request;' : ''}
    ${remote ? `use auriga_client::remote::access::{self, BlobAccess, Scope};
    let _ = access::parse_and_normalize_remote_url("https://localhost");
    if let Ok(code) = access::parse_pairing_code("") {
        drop(code.submit("device", "public"));
    }
    drop(access::poll_pairing("localhost:443", "localhost", "pin", "request", "token"));
    let _ = Scope::Ws;
    for download in [true, false] {
        if let Ok(assertion) = access::assertion("device","node","pin",Scope::Blob, |_| Err::<[u8;64],_>(())) {
            let blob = BlobAccess {authority:"localhost:443", server_host:"localhost", spki_sha256:"pin", assertion};
            match download {
                true => drop(blob.download("example-blob-0001",None)),
                false => drop(blob.stage("example-blob-0001","text/plain",Default::default())),
            }
        }
    }` : ''}
    ${name === 'native' ? 'let _ = auriga_client::logging::init_host_logging; let _ = auriga_client::keyvault::build_keyvault_policy;' : ''}
}
`)
    cargo(cwd, ['build'])
    const tree = cargo(cwd, ['tree', '-e', 'normal', '--prefix', 'none', '--locked'])
    assert.doesNotMatch(tree, /^auriga-(node|desktop|control-store|transcript-store) /m)
    if (!remote) assert.doesNotMatch(tree, /^(tokio-)?(rustls|tungstenite) /m)
    if (!local) assert.doesNotMatch(tree, /^auriga-platform /m)
    for (const mod of ['host_paths', 'blob_read', ...(!local ? ['local','blob_ingress'] : []), ...(!remote ? ['remote'] : [])]) {
      writeFileSync(main, 'use auriga_client::' + mod + '; fn main() {}\n')
      cargo(cwd, ['check', '--locked'], mod)
    }
    if (remote) {
      writeFileSync(main, 'fn leak(c: auriga_client::remote::RemoteConnection) { let _ = c.inner; } fn main() {}')
      cargo(cwd, ['check', '--locked'], 'private-wire')
    }
    console.log('client consumer passed', name)
  }
} finally {
  rmSync(temp, { recursive: true, force: true })
}
