import assert from 'node:assert/strict'
import { seedLivePiEnvironment } from '../discovery/startup.mjs'
import { seedPersistedLiveSession, installGate } from '../discovery/live.mjs'
import { startJob } from '../discovery/handshake.mjs'
import { randomUUID } from 'node:crypto'
import { once } from 'node:events'
import { mkdir, readFile, writeFile, unlink } from 'node:fs/promises'
import path from 'node:path'
import { createInterface } from 'node:readline'
import { setTimeout as delay } from 'node:timers/promises'
import { fileURLToPath } from 'node:url'

export async function cleanupBrowserRun({controlled, holdPromptPath, socket, ownedJobs}) {
  const errors = []
  try { if (controlled && holdPromptPath) await unlink(holdPromptPath) } catch (error) { if (error.code !== 'ENOENT') errors.push(error) }
  try { socket?.close() } catch (error) { errors.push(error) }
  for (const job of [...ownedJobs].reverse()) {
    try { assert.equal((await job.shutdown(10000)).active_processes, 0) } catch (error) { errors.push(error) }
  }
  if (errors.length) throw new AggregateError(errors, 'browser cleanup failed')
}

function isTransientNavigationError(error) {
  return typeof error?.cdpMessage === 'string' &&
    /Execution context was destroyed|Cannot find context with specified id|Inspected target navigated or closed/i.test(error.cdpMessage)
}

async function main() {
  const [work, origin, pin, pairExe, mode] = process.argv.slice(2)
  const live = mode === 'live'
  const controlled = mode === 'controlled'
  const profile = path.join(work, 'browser')
  const edge = path.join(process.env['ProgramFiles(x86)'], 'Microsoft/Edge/Application/msedge.exe')
  const owned = []
  async function launch(exe, args, inheritStdio) {
    const job = await startJob(exe, args, work, process.env, inheritStdio)
    owned.push(job)
    return job.proc
  }
  async function until(label, fn) {
    const end = Date.now() + (live ? 150000 : 45000)
    do {
      try {
        const result = await fn()
        if (result) return result
      } catch (error) { if (!isTransientNavigationError(error)) throw error }
      await delay(200)
    } while (Date.now() < end)
    throw new Error(label + ' timed out')
  }
  let primary, socket
  try {
    const browser = await launch(edge, ['--headless=new', '--disable-gpu', '--no-first-run',
      '--disable-background-networking', '--remote-debugging-port=0', '--user-data-dir=' + profile,
      '--ignore-certificate-errors-spki-list=' + pin, origin], false)
    const port = await until('isolated browser startup', async () => {
      if (browser.exitCode !== null) throw new Error('browser exited')
      try { return (await readFile(path.join(profile, 'DevToolsActivePort'), 'utf8')).split(/\r?\n/)[0] }
      catch (error) { if (error.code !== 'ENOENT') throw error }
    })
    const page = await until('same-origin page', async () =>
      (await (await fetch('http://127.0.0.1:' + port + '/json/list')).json())
        .find(tab => tab.type === 'page' && tab.url.startsWith(origin + '/')))
    socket = new WebSocket(page.webSocketDebuggerUrl)
    await once(socket, 'open')
    let id = 0
    const pending = new Map()
    let loaded
    socket.addEventListener('message', ({ data }) => {
      const msg = JSON.parse(data)
      if (msg.method === 'Page.loadEventFired') loaded?.()
      if (!msg.id) return
      pending.get(msg.id)?.(msg)
      pending.delete(msg.id)
    })
    async function cdp(method, params = {}, timeoutMs = 8000) {
      const key = ++id
      const reply = new Promise(resolve => pending.set(key, resolve))
      try {
        socket.send(JSON.stringify({ id: key, method, params }))
        const msg = await Promise.race([reply, delay(timeoutMs, null, {ref:false})])
        if (!msg) throw new Error(method + ' timeout')
        if (msg.error) throw Object.assign(new Error(method + ' failed'), {
          cdpCode: msg.error.code, cdpMessage: msg.error.message
        })
        return msg.result
      } finally { pending.delete(key) }
    }
    async function evaluate(expression) {
      const result = await cdp('Runtime.evaluate', { expression, returnByValue: true })
      if (result.exceptionDetails) throw new Error('browser evaluation failed')
      return result.result.value
    }
    const set = async (field, value) => until(field, () => evaluate(`(() => {
      const el = document.getElementById(${JSON.stringify(field)}); if (!el) return false;
      el.value = ${JSON.stringify(value)}; el.dispatchEvent(new Event(el.tagName === 'SELECT' ? 'change' : 'input',{bubbles:true})); return true;
    })()`))
    const click = async label => until(label, () => evaluate(`(() => {
      const el = [...document.querySelectorAll('button')].find(b => b.textContent.trim() === ${JSON.stringify(label)} && !b.disabled);
      if (!el) return false; el.click(); return true;
    })()`))
    async function execute(label) {
      await click(label)
      await click('执行操作')
      await until(label + ' result', async () => {
        if (await evaluate("[...document.querySelectorAll('button')].some(b => b.textContent === '读取结果')")) return true
        await click('刷新状态')
      })
      await click('读取结果')
    }
    const name = 'Pi probe ' + randomUUID()
    const pair = await launch(pairExe, [path.join(work, 'data'), name], true)
    const done = once(pair, 'exit')
    const lines = createInterface({input: pair.stdout})
    const [code] = await Promise.race([once(lines, 'line'), done.then(() => {throw new Error('pair session exited')}),
      delay(15000, null, {ref:false}).then(() => {throw new Error('pair code timeout')})])
    await set('pairing-code', code)
    await set('display-name', name)
    await click('认领这台浏览器')
    if ((await Promise.race([done, delay(45000, [], {ref:false})]))[0] !== 0 ||
        (await owned.at(-1).shutdown(10000)).root_exit_code !== 0) throw new Error('pairing failed')
    const workspace = path.join(work, 'workspace')
    await mkdir(workspace)
    await set('catalog-workspace-path', workspace)
    await click('登记工作目录')
    await click('填入 Target / Source 表单')
    if (live) {
      await set('source-launch-path', workspace)
      await set('catalog-bind-launch-path', workspace)
    }
    const adapter = fileURLToPath(new URL(controlled
      ? '../../../../clients/web/tests/e2e/controlled-acp-v2-peer.mjs'
      : '../discovery/node_modules/pi-acp/dist/index.js', import.meta.url))
    const env = []
    let liveState
    if (live) {
      liveState = await seedLivePiEnvironment(process.env.PI_PROBE_REAL_STATE_DIR, path.join(work,'live'), process.env)
      assert.ok(liveState.seeded,'Missing live configuration')
      await installGate(workspace,liveState.env.PI_CODING_AGENT_DIR)
      for (const [key,value] of Object.entries(liveState.env)) env.push(key+'='+value)
    } else for (const key of ['HOME','USERPROFILE','APPDATA','LOCALAPPDATA','TEMP','TMP','PI_CODING_AGENT_DIR','PI_CODING_AGENT_SESSION_DIR']) {
      const dir = path.join(work, key)
      await mkdir(dir, {recursive:true})
      env.push(key + '=' + dir)
    }
    await set('catalog-harness-name', live ? 'Pi live probe' : 'Pi probe')
    await set('catalog-source-name', 'Pi probe source')
    await set('catalog-launch-executable', process.execPath)
    await set('catalog-launch-args', controlled ? [adapter, '--state-dir', workspace].join('\n') : adapter)
    await set('catalog-launch-env', env.join('\n'))
    await set('catalog-recipe-wire', controlled ? '2' : '1')
    await click('上传并安装 Harness')
    await click('填入 Harness/Profile')
    let nativeId = 'missing-probe-session'
    if (controlled || live) {
      await execute('登记新建')
      nativeId = await until('created native session', () => evaluate("[...document.querySelectorAll('.detail-block')].find(el => el.querySelector('.detail-label')?.textContent === '已创建原生会话 ID')?.querySelector('code')?.textContent"))
    }
    let freshSessionListed
    let discoveredPersistedSession = false
    if (live) {
      await click('清除来源操作')
      await execute('登记发现')
      const discovery = await until('discovery result', () => evaluate(`(() => {
        const result = document.querySelector('.source-session-result')
        if (!result) return false
        if (result.textContent.includes('来源未返回任何原生会话。')) return 'empty'
        return [...result.querySelectorAll('.detail-block')].some(el =>
          el.querySelector('.detail-label')?.textContent === '原生会话 ID' &&
          el.querySelector('code')?.textContent === ${JSON.stringify(nativeId)}) ? 'found' : 'absent'
      })()`))
      freshSessionListed = discovery === 'found'
      assert.equal(freshSessionListed, false, 'Empty Pi session unexpectedly persisted before first turn')
      const persistedId = await seedPersistedLiveSession(adapter, workspace, liveState.env)
      await click('清除来源操作')
      await execute('登记发现')
      const persistedDiscovery = await until('persisted discovery result', () => evaluate(`(() => {
        const result = document.querySelector('.source-session-result')
        if (!result) return false
        if (result.textContent.includes('来源未返回任何原生会话。')) return 'empty'
        return [...result.querySelectorAll('.detail-block')].some(el =>
          el.querySelector('.detail-label')?.textContent === '原生会话 ID' &&
          el.querySelector('code')?.textContent === ${JSON.stringify(persistedId)}) ? 'found' : 'absent'
      })()`))
      discoveredPersistedSession = persistedDiscovery === 'found'
      assert.ok(discoveredPersistedSession, 'Persisted Pi session absent from Web discovery')
      nativeId = persistedId
      console.log(JSON.stringify({liveDiscovery:true,freshSessionListed,discoveredPersistedSession}))
    }
    if (live) {
      await until('take control checkbox', () => evaluate(`(() => {
        const box = document.getElementById('source-import-take-control'); if (!box) return false;
        if (!box.checked) { box.checked = true; box.dispatchEvent(new Event('change', {bubbles:true})); }
        return box.checked;
      })()`))
      await until('explicit import click', () => evaluate(`(() => {
        const result = document.querySelector('.source-session-result'); if (!result) return false;
        const card = [...result.querySelectorAll('article.device-card')].find(el => el.textContent.includes(${JSON.stringify(nativeId)}));
        const btn = card ? [...card.querySelectorAll('button')].find(b => b.textContent.trim() === '显式纳管' && !b.disabled) : null;
        if (!btn) return false; btn.click(); return true;
      })()`))
      const imported = await until('native import result', () => evaluate(`(() => {
        const card = document.querySelector('[data-panel="native-import-result"]');
        if (!card || !card.textContent.includes(${JSON.stringify(nativeId)})) return false;
        return { loadState: card.dataset.loadState, controlOwner: card.dataset.controlOwner };
      })()`))
      assert.equal(imported.loadState, 'loaded_replayable', 'Unexpected loadState after Pi import')
      assert.equal(imported.controlOwner, 'self', 'Expected self control ownership after Pi import')
      await until('open imported target', () => evaluate(`(() => {
        const btn = document.querySelector('[data-import-action="open-target"]');
        if (!btn || btn.disabled) return false; btn.click(); return true;
      })()`))
      await until('live session control', () => evaluate("[...document.querySelectorAll('button')].some(b => b.textContent === '上传并提交' && !b.disabled)"))
      await writeFile(path.join(workspace,'.trigger-confirm'),'1')
      await writeFile(path.join(workspace,'web-live-note.txt'),'ORIGINAL_LINE')
      await set('session-input-body','Use the read tool to read web-live-note.txt, then reply READ_DONE.')
      await click('上传并提交')
    } else {
      await set('catalog-target-native-id', nativeId)
      await click('登记并绑定 Target')
      await click('载入队列')
    }
    if (controlled || live) {
      if (!live) {
        await click('打开共享视图')
        await writeFile(path.join(workspace, 'hold-prompt'), '1')
        await writeFile(path.join(workspace, 'emit-approval'), '1')
        await set('session-input-body', 'controlled WSS approval')
        await click('上传并提交')
        await until('controlled peer response', () => evaluate("document.body.innerText.includes('E2E回复:')"))
      }
      async function readApproval() {
        await until('pending approval card', async () => {
          if (await evaluate("[...document.querySelectorAll('button')].some(b => b.textContent.trim() === '读取此审批' && !b.disabled)")) return true
          await click('刷新审批列表')
        })
        await click('读取此审批')
        const details = await until('审批详情', () => evaluate(`(() => {
          const pre = document.querySelector('pre[aria-label="审批原始载荷"]')
          if (!pre) return false
          const fields = Object.fromEntries([...pre.closest('article').querySelectorAll('.detail-block')].map(el =>
            [el.querySelector('.detail-label')?.textContent, el.querySelector('code')?.textContent]))
          const request = JSON.parse(pre.textContent)
          if (request.method !== 'session/request_permission') throw new Error('unexpected approval method')
          const raw = request.params
          return { approvalId:fields['审批'], instanceId:fields['来源实例'], connectionEpoch:fields['连接代际'],
            context:fields['关联'], rawSessionId:raw.sessionId, allowOnce:raw.options?.some(o => o.kind === 'allow_once') }
        })()`))
        if (!['approvalId','instanceId','connectionEpoch','context','allowOnce'].every(key => details[key]) || details.rawSessionId !== nativeId) throw new Error('approval identity or options missing')
        return details
      }
      async function reconnectApproval() {
        const beforeReload = await readApproval()
        const originalPage = await evaluate('performance.timeOrigin')
        await cdp('Page.enable')
        const load = new Promise(resolve => { loaded = resolve })
        try {
          await cdp('Page.reload', { ignoreCache: false })
          if (!await Promise.race([load.then(() => true), delay(8000, false, {ref:false})])) throw new Error('page load timeout')
        } finally { loaded = undefined }
        await until('new document', async () => {
          const state = await evaluate('({ origin: performance.timeOrigin, ready: document.readyState })')
          return state && state.origin !== originalPage && state.ready === 'complete'
        })
        await click('载入队列')
        await click('打开共享视图')
        const afterReload = await readApproval()
        assert.deepEqual(afterReload, beforeReload)
        return afterReload
      }
      const afterReload = await reconnectApproval()
      if (live) {
        await click('0. allow_once (yes)')
        await click('提交已登记决定')
        await until('approved turn finished', async () => {
          if (await evaluate("document.body.innerText.includes('READ_DONE') && document.body.innerText.includes('当前没有待继续的已停止队列。') && [...document.querySelectorAll('section')].some(s => s.querySelector('h4')?.textContent === '正在执行' && s.querySelector('.empty-state')?.textContent === '无')")) return true
          await evaluate("[...document.querySelectorAll('button')].find(b => b.textContent.trim() === '刷新此队列' && !b.disabled)?.click()")
        })
        assert.ok(await readFile(path.join(workspace,'gate-result'),'utf8') === 'approved')
        await set('session-input-body','Use the edit tool to replace ORIGINAL_LINE in web-live-note.txt with WEB_LIVE_77. Reply WEB_LIVE_OK.')
        await click('上传并提交')
        await until('live file edit', async () => (await readFile(path.join(workspace,'web-live-note.txt'),'utf8')).includes('WEB_LIVE_77'))
        await until('live response', async () => {
          if (await evaluate("document.body.innerText.includes('WEB_LIVE_OK') && document.body.innerText.includes('当前没有待继续的已停止队列。') && [...document.querySelectorAll('section')].some(s => s.querySelector('h4')?.textContent === '正在执行' && s.querySelector('.empty-state')?.textContent === '无')")) return true
          await evaluate("[...document.querySelectorAll('button')].find(b => b.textContent.trim() === '刷新此队列' && !b.disabled)?.click()")
        })
        console.log(JSON.stringify({liveWeb:true,freshSessionListed,discoveredPersistedSession,imported:true,reconnected:true,approved:true,fileEdited:true}))
        return
      }
      await unlink(path.join(workspace, 'hold-prompt'))
      const events = (await readFile(path.join(workspace, 'peer-events.ndjson'), 'utf8')).trim().split('\n').map(JSON.parse)
      if (events.filter(event => event.method === 'session/prompt' && 'rawPrompt' in event).length !== 1) throw new Error('unexpected prompt replay')
      console.log(JSON.stringify({source:'controlled', reconnected:true, pendingPermission:true, approval:afterReload, prompts:1}))
    } else {
      await execute('登记发现')
      await until('empty native session list', () => evaluate("document.body.innerText.includes('来源未返回任何原生会话。')"))
      await click('清除来源操作')
      await execute('登记新建')
      await click('查看结果原始结构')
      await until('session/new authentication error', () => evaluate("document.body.innerText.includes('-32000')"))
      await click('清除来源操作')
      async function rejectedSetup(name, wire, extraDirectory) {
        await set('catalog-harness-name', name)
        await set('catalog-source-name', name + ' source')
        await set('catalog-recipe-wire', wire)
        await set('catalog-additional-dirs', extraDirectory)
        await click('上传并安装 Harness')
        await until('installed profile', () => evaluate(`(() => {
          const card = [...document.querySelectorAll('article.device-card')].find(el => el.textContent.includes(${JSON.stringify(name)}));
          const btn = card?.querySelector('button'); if (!btn) return false; btn.click(); return true
        })()`))
        await click('登记新建')
        await click('执行操作')
        return until('setup rejection', async () => {
          const fact = await evaluate("[...document.querySelectorAll('.detail-block')].find(el => el.querySelector('.detail-label')?.textContent === '操作状态')?.querySelector('code')?.textContent")
          if (fact?.startsWith('terminal / refused /')) return fact
          await evaluate("[...document.querySelectorAll('button')].find(b => b.textContent === '刷新状态' && !b.disabled)?.click()")
        })
      }
      const wire2 = await rejectedSetup('Pi wire 2 probe', '2', '')
      if (wire2 !== 'terminal / refused / protocol') throw new Error('wire mismatch error classification changed')
      await click('清除来源操作')
      const workspaceId = await evaluate("document.getElementById('source-workspace-id').value")
      if (!workspaceId) throw new Error('missing registered workspace')
      const additionalDirectories = await rejectedSetup('Pi directory probe', '1', workspaceId)
      if (additionalDirectories !== 'terminal / refused / protocol') throw new Error('additionalDirectories error classification changed: ' + additionalDirectories)
      console.log(JSON.stringify({paired:true, workspaceRegistered:true, profileInstalled:true, targetBound:true, sessionList:[], newError:-32000, wire2, additionalDirectories}))
    }
  } catch (error) {
    primary = error
    if (live) console.log(JSON.stringify({liveWeb:false, pendingApprovalTimeout:error.message === 'pending approval card timed out', errorMessage:String(error?.message ?? error)}))
    throw error
  } finally {
    try { await cleanupBrowserRun({controlled, holdPromptPath:path.join(work,'workspace','hold-prompt'),socket,ownedJobs:owned}) }
    catch (error) { if (primary) primary.cleanupErrors = error.errors; else throw error }
  }
}

if (process.argv[1] && path.resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  try { await main() } catch (error) {
    console.error(JSON.stringify({browserFailure:true,cleanupFailed:Boolean(error.cleanupErrors?.length || error instanceof AggregateError)}))
    process.exitCode = 1
  }
}
