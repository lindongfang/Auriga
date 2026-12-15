import assert from 'node:assert/strict'
import { createHash } from 'node:crypto'
import { readFileSync } from 'node:fs'
import test from 'node:test'
import { verifyInput } from './verify-input.mjs'

const file = import.meta.filename
const sha = createHash('sha256').update(readFileSync(file)).digest('hex')
const time = '2026-01-01T00:00:00.000Z'
const now = () => Date.parse(time)
const dynamic = [file, sha, time, '24']

test('固定输入核对可信摘要，拒绝不匹配的内容和目录', async () => {
  assert.equal((await verifyInput([file, sha.toUpperCase(), 'fixed'])).sha256, sha)
  await assert.rejects(verifyInput([file, '0'.repeat(64), 'fixed']), /摘要不符/)
  await assert.rejects(verifyInput([import.meta.dirname, sha, 'fixed']), /普通文件/)
})

test('动态输入从原核实时间计时，到期即失效', async () => {
  assert.equal((await verifyInput(dynamic, now)).expiresAt, '2026-01-02T00:00:00.000Z')
  await assert.rejects(verifyInput(dynamic, () => now() + 86400000), /已过期/)
  await assert.rejects(verifyInput(dynamic, () => now() - 1), /未来/)
})

test('不把缺失或错误的时效参数视为固定输入', async () => {
  for (const args of [[], [time], ['invalid', '24'], [time, '0'], [time, '-1'], ['fixed', '24']]) {
    await assert.rejects(verifyInput([file, sha, ...args], now))
  }
})
