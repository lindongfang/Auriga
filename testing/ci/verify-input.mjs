// Check bytes and age against independently obtained evidence. This never grants acceptance.
import { createHash } from 'node:crypto'
import { createReadStream } from 'node:fs'
import { lstat } from 'node:fs/promises'
import { pathToFileURL } from 'node:url'

export async function verifyInput(args, now = Date.now) {
  const [file, expected, verified, hours] = args
  const fixed = args.length === 3 && verified === 'fixed'
  if (!file || !/^[a-f\d]{64}$/i.test(expected) || (!fixed && args.length !== 4)) {
    throw new Error('用法：verify-input.mjs <文件> <可信 SHA-256> fixed 或 <文件> <可信 SHA-256> <核实时间 UTC> <有效小时数>')
  }
  let expiresAt
  if (!fixed) {
    const start = Date.parse(verified)
    if (!Number.isFinite(start) || new Date(start).toISOString() !== verified ||
        !/^[1-9]\d*$/.test(hours)) {
      throw new Error('请提供含毫秒的 ISO UTC 时间和正整数小时数')
    }
    const end = start + Number(hours) * 3600000
    if (start > now() || !Number.isFinite(new Date(end).getTime())) {
      throw new Error('核实时间在未来或有效期超出范围')
    }
    expiresAt = new Date(end).toISOString()
  }
  if (!(await lstat(file)).isFile()) throw new Error('只接受普通文件')
  const hash = createHash('sha256')
  for await (const chunk of createReadStream(file)) hash.update(chunk)
  const sha256 = hash.digest('hex')
  if (sha256 !== expected.toLowerCase()) throw new Error('文件摘要不符')
  if (!fixed && now() >= Date.parse(expiresAt)) throw new Error('输入已过期')
  return { sha256, verified, expiresAt }
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  try {
    console.log(JSON.stringify(await verifyInput(process.argv.slice(2))))
  } catch (error) {
    console.error(error.code || error.message)
    process.exitCode = 1
  }
}
