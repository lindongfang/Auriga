// PROT-050：工作区外独立消费者仅路径依赖 crates/protocol 编解码往返与四类异常流校验。
import { spawnSync } from 'node:child_process'
import { copyFileSync, mkdirSync, mkdtempSync, rmSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { fileURLToPath } from 'node:url'
import assert from 'node:assert/strict'

const root = fileURLToPath(new URL('../../', import.meta.url))
const temp = mkdtempSync(join(tmpdir(), 'auriga-prot050-'))
const protocolPath = JSON.stringify(join(root, 'crates/protocol'))

try {
  const pkgDir = join(temp, 'consumer')
  mkdirSync(join(pkgDir, 'src'), { recursive: true })
  copyFileSync(join(root, 'Cargo.lock'), join(pkgDir, 'Cargo.lock'))
  writeFileSync(
    join(pkgDir, 'Cargo.toml'),
    `[workspace]
[package]
name = "prot050-external-consumer"
version = "0.0.0"
edition = "2024"

[dependencies]
auriga-protocol = { path = ${protocolPath} }
`,
  )
  writeFileSync(
    join(pkgDir, 'src/lib.rs'),
    `#[cfg(test)]
mod tests {
    use std::io::Cursor;
    use auriga_protocol::MAX_CONTROL_FRAME_BYTES;
    use auriga_protocol::codec::{FrameCodecError, encode_frame_bytes, read_frame};

    #[test]
    fn prot_050_external_roundtrip_and_error_streams() {
        let sample = "你好 Auriga 🦀 — line1\\n\\\"quoted\\\" & utf8-边界".to_owned();
        let encoded = encode_frame_bytes(&sample).expect("encode_frame_bytes 必须成功");
        assert!(encoded.len() > 4);
        let declared_len = u32::from_be_bytes([encoded[0], encoded[1], encoded[2], encoded[3]]) as usize;
        assert_eq!(declared_len, encoded.len() - 4, "长度头必须精确等于 JSON 字节数");

        let mut cursor = Cursor::new(encoded.clone());
        let decoded: String = read_frame(&mut cursor).expect("read_frame 必须无损还原");
        assert_eq!(decoded, sample);
        assert_eq!(cursor.position() as usize, encoded.len());

        // 1) 四字节大端长度 0 -> EmptyFrame
        let mut empty_stream = Cursor::new(0_u32.to_be_bytes().to_vec());
        assert!(matches!(
            read_frame::<_, String>(&mut empty_stream),
            Err(FrameCodecError::EmptyFrame)
        ));

        // 2) MAX_CONTROL_FRAME_BYTES + 1 空载荷头 -> FrameTooLarge
        let over_len = u32::try_from(MAX_CONTROL_FRAME_BYTES + 1).expect("u32");
        let mut over_stream = Cursor::new(over_len.to_be_bytes().to_vec());
        assert!(matches!(
            read_frame::<_, String>(&mut over_stream),
            Err(FrameCodecError::FrameTooLarge { size, limit })
                if size == MAX_CONTROL_FRAME_BYTES + 1 && limit == MAX_CONTROL_FRAME_BYTES
        ));

        // 3) 长度 1 接单字节左花括号 -> Json
        let mut bad_json_bytes = 1_u32.to_be_bytes().to_vec();
        bad_json_bytes.push(b'{');
        let mut bad_json_stream = Cursor::new(bad_json_bytes);
        assert!(matches!(
            read_frame::<_, String>(&mut bad_json_stream),
            Err(FrameCodecError::Json(_))
        ));

        // 4) 合法帧截去最后一字节提前结束 -> Io
        let truncated = encoded[..encoded.len() - 1].to_vec();
        let mut trunc_stream = Cursor::new(truncated);
        assert!(matches!(
            read_frame::<_, String>(&mut trunc_stream),
            Err(FrameCodecError::Io(_))
        ));
    }
}
`,
  )

  const targetDir = process.env.CARGO_TARGET_DIR || join(temp, 'target')
  // 新建工作区外独立消费者工程，离线解析并测试（无需网络）
  const run = spawnSync(
    'cargo',
    ['test', '--offline', '--manifest-path', join(pkgDir, 'Cargo.toml')],
    {
      cwd: root,
      encoding: 'utf8',
      timeout: 300000,
      env: { ...process.env, CARGO_TARGET_DIR: targetDir },
    },
  )
  if (run.error) throw run.error
  if (run.stdout) process.stdout.write(run.stdout)
  if (run.stderr) process.stderr.write(run.stderr)
  assert.equal(run.status, 0, 'PROT-050 external consumer cargo test failed')
  console.log('PROT-050 external protocol consumer passed')
} finally {
  rmSync(temp, { recursive: true, force: true })
}
