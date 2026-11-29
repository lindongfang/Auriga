import assert from 'node:assert/strict'
import test from 'node:test'
import path from 'node:path'
import * as fs from 'node:fs/promises'
import { createHash } from "node:crypto"
import { link, mkdir, mkdtemp, readFile, rm, symlink, writeFile } from 'node:fs/promises'
import { setTimeout as delay } from 'node:timers/promises'
import { resolveState, snapshot, compareState } from './startup.mjs'
import { handshake, startJob } from './handshake.mjs'
import { cleanupBrowserRun } from '../acceptance/browser.mjs'

async function workspace(t) {
  const base = path.resolve('.tmp')
  await mkdir(base, {recursive:true})
  const dir = await mkdtemp(path.join(base, 'pi-regression-'))
  t.after(() => rm(dir, {recursive:true,force:true,maxRetries:5,retryDelay:100}))
  return dir
}

test('missing state and fallback; root and nested junctions cover target changes', async t => {
  const dir = await workspace(t)
  const root = path.join(dir,'state')
  const target = path.join(dir,'target')
  const entry = path.join(root,'bin','pi.cmd')
  const env = {USERPROFILE:path.join(dir,'profile')}
  const absent = await resolveState(env,entry)
  assert.equal((await compareState(absent,null)).state,'unverified')
  await mkdir(target)
  await symlink(target,root,'junction')
  assert.equal((await compareState(absent,null)).state,'changed')
  const selection = await resolveState(env,entry)
  assert.equal(selection.resolvedState,root)
  const nested = path.join(dir,'nested')
  await mkdir(nested)
  await symlink(nested,path.join(root,'link'),'junction')
  await symlink(root,path.join(nested,'cycle'),'junction')
  await writeFile(path.join(target,'auth.json'),'fixture')
  const before = await snapshot(root)
  const auth = JSON.parse(before).find(row => row[0] === 'auth.json')
  assert.equal(auth[1],'auth-file')
  assert.equal(auth.length,4)
  assert.deepEqual(await compareState(selection,before), {state:'unchanged',authComparison:'metadata-only',authContentIntegrity:'unverified'})
  await writeFile(path.join(target,'auth.json'),'longer fixture')
  assert.equal((await compareState(selection,before)).state,'changed')
  const afterAuth = await snapshot(root)
  await writeFile(path.join(nested,'child'),'new')
  assert.equal((await compareState(selection,afterAuth)).state,'changed')
  const baseline = await snapshot(root)
  await writeFile(path.join(target,'direct'),'edit')
  assert.equal((await compareState(selection,baseline)).state,'changed')
})

const fixture = `const {spawn}=require('node:child_process')
const p=spawn(process.execPath,['-e','setInterval(()=>{},1000)'],{detached:true,stdio:['ignore','inherit','ignore']})
require('node:fs').writeFileSync(process.argv[1],String(p.pid))
if(process.argv[2]==='exit') process.exit(0)
setInterval(()=>{},1000)`

async function assertDead(file) {
  const pid = Number(await readFile(file,'utf8'))
  assert.throws(() => process.kill(pid,0), {code:'ESRCH'})
}

test('early root exit with inherited stdout times out and empties Job', async t => {
  const dir = await workspace(t)
  const file = path.join(dir,'pid')
  const start = Date.now()
  await assert.rejects(handshake(null,dir,process.env,1,{}, {timeoutMs:1500,args:['-e',fixture,file,'exit']}), error =>
    error.message === 'handshake timeout' && error.shutdownReport?.active_processes === 0)
  assert.ok(Date.now()-start < 10000)
  await assertDead(file)
})

test('cleanup errors preserve shutdown of every live Job', async t => {
  const dir = await workspace(t)
  const jobs = []
  t.after(() => Promise.all(jobs.map(job => job.shutdown(1000))))
  for (const name of ['first','second']) {
    const file = path.join(dir,name)
    jobs.push(await startJob(process.execPath,['-e',fixture,file],dir,process.env))
    for (let i=0; i<100; i++) {
      if (await readFile(file).catch(() => null)) break
      await delay(20)
    }
  }
  await assert.rejects(cleanupBrowserRun({controlled:true,holdPromptPath:dir,
    socket:{close(){ throw new Error('close fixture') }},ownedJobs:jobs}),
    error => error instanceof AggregateError && error.errors.length === 2)
  for (const job of jobs) assert.equal((await job.shutdown(1000)).active_processes,0)
  for (const name of ['first','second']) await assertDead(path.join(dir,name))
})

function guardReads(handle, check) {
  return {
    stat: options => handle.stat(options),
    close: () => handle.close(),
    async read(...args) {
      check(await handle.stat({ bigint: true }))
      return handle.read(...args)
    }
  }
}

for (const credential of ['auth.json', 'models.json', 'models-store.json']) {
  test(credential + ' hardlinked aliases are metadata-only', async t => {
    const dir = await workspace(t)
    const store = path.join(dir,'store.json')
    await writeFile(store,'secret sentinel')
    for (const name of ['alias.json',credential]) await link(store,path.join(dir,name))
    await writeFile(path.join(dir,'public.json'),'public')
    const identity = await fs.stat(store,{bigint:true})
    let reads = 0
    const before = await snapshot(dir,{fs:{async open(name,flags) {
      return guardReads(await fs.open(name,flags), id => {
        assert.ok(id.dev !== identity.dev || id.ino !== identity.ino)
        assert.equal(path.basename(name),'public.json')
        reads++
      })
    }}})
    assert.ok(reads > 0)
    for (const [name,kind,...metadata] of JSON.parse(before)) {
      if (!name) continue
      if (name === 'public.json') assert.equal(metadata.at(-1),createHash('sha256').update('public').digest('hex'))
      else { assert.equal(kind,'auth-file'); assert.equal(metadata.length,2) }
    }
    await writeFile(store,'longer secret sentinel')
    assert.equal((await compareState({resolvedState:dir,missing:[]},before)).state,'changed')
  })
}

test('chained credential symlinks are metadata-only', async t => {
  const dir = await workspace(t)
  const file = name => path.join(dir,name)
  await writeFile(file('store.json'),'secret sentinel')
  await link(file('store.json'),file('alias.json'))
  const links = new Map([['auth.json','store.json'],['first-link','alias.json'],['second-link','first-link']])
  function resolve(name) {
    const target = links.get(path.basename(name))
    return target ? resolve(file(target)) : name
  }
  const rows = JSON.parse(await snapshot(dir,{fs:{
    readdir: async name => [...await fs.readdir(name),...links.keys()],
    lstat: name => links.has(path.basename(name)) ? {isSymbolicLink: () => true} : fs.lstat(name),
    readlink: name => links.get(path.basename(name)),
    stat: (name,options) => fs.stat(resolve(name),options),
    realpath: name => fs.realpath(resolve(name)),
    open: async (name,flags) => guardReads(await fs.open(resolve(name),flags), () => assert.fail('credential read'))
  }}))
  for (const name of links.keys()) {
    const row = rows.find(entry => entry[0] === name)
    assert.equal(row[1],'file-link-auth')
    assert.equal(row.slice(2).length,3)
  }
})

test('file replaced by a credential hardlink at open is metadata-only', async t => {
  const dir = await workspace(t)
  const store = path.join(dir,'store.json')
  const swapped = path.join(dir,'swapped.json')
  await writeFile(store,'secret sentinel')
  await link(store,path.join(dir,'auth.json'))
  await writeFile(swapped,'non-secret')
  const rows = JSON.parse(await snapshot(dir,{fs:{async open(name,flags) {
    if (name === swapped) {
      await fs.unlink(swapped)
      await link(store,swapped)
    }
    return guardReads(await fs.open(name,flags), () => assert.fail('credential read'))
  }}}))
  const row = rows.find(entry => entry[0] === 'swapped.json')
  assert.equal(row[1],'auth-file')
  assert.equal(row.length,4)
})

function failingClean(message) {
  return { async clean(dir, defaultClean) { await defaultClean(); throw new Error(message) } }
}

test('snapshot bounds stat calls and protects a credential created at open', async t => {
  const root = await workspace(t)
  const lateDir = path.join(root, 'late')
  const target = path.join(lateDir, 'late-target.json')
  await mkdir(lateDir)
  await writeFile(target, 'new secret')
  const cross = path.join(root, 'cross-target')
  await writeFile(cross, 'cross-directory secret')
  for (let i = 0; i < 100; i++) {
    const dir = path.join(root, String(i))
    await mkdir(dir)
    await writeFile(path.join(dir, 'first'), 'public')
    await writeFile(path.join(dir, 'second'), 'public')
  }
  let statCount = 0
  const rows = JSON.parse(await snapshot(root, { fs: {
    stat(...args) {
      statCount++
      return fs.stat(...args)
    },
    async open(name, flags) {
      if (name === cross) {
        await link(cross, path.join(root, '99', 'auth.json'))
        return guardReads(await fs.open(name, flags), () => assert.fail('cross-directory credential read'))
      }
      if (name !== target) return fs.open(name, flags)
      await link(target, path.join(lateDir, 'auth.json'))
      return guardReads(await fs.open(name, flags), () => assert.fail('credential read'))
    }
  } }))
  assert.equal(rows.find(row => row[0] === path.relative(root, target))?.[1], 'auth-file')
  assert.equal(rows.find(row => row[0] === 'cross-target')?.[1], 'auth-file')
  assert.ok(statCount < 1500, `snapshot used ${statCount} stat calls`)
})

test('handshake timeout survives simultaneous clean failure', async t => {
  const dir = await workspace(t)
  const file = path.join(dir,'pid')
  await assert.rejects(handshake(null,dir,process.env,1,{}, {
    timeoutMs:800,args:['-e',fixture,file,'exit'],jobHooks:failingClean('clean failure')
  }), error => error.message === 'handshake timeout' && error.shutdownReport?.active_processes === 0 &&
    error.cleanupErrors.some(e => e.message === 'clean failure'))
  await assertDead(file)
})

test('successful shutdown reports isolated clean failure', async t => {
  const dir = await workspace(t)
  const file = path.join(dir,'pid')
  const job = await startJob(process.execPath,['-e',fixture,file],dir,process.env,true,failingClean('clean only failure'))
  t.after(() => job.shutdown(3000).catch(() => {}))
  for (let i=0; i<150; i++) {
    if ((await readFile(file).catch(() => null))?.length) break
    await delay(20)
  }
  assert.ok((await readFile(file)).length)
  await assert.rejects(job.shutdown(3000),error => error instanceof AggregateError &&
    error.shutdownReport?.active_processes === 0 && error.errors.some(e => e.message === 'clean only failure'))
  await assertDead(file)
})
