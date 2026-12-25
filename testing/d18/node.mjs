import { release } from "node:os";
// Windows independent foreground daemon. All writes go through normal owner commands.
import { spawn, spawnSync } from "node:child_process";
import { createHash, randomUUID } from "node:crypto";
import { once } from "node:events";
import { existsSync, mkdirSync, mkdtempSync, lstatSync, rmSync, readFileSync, realpathSync, writeFileSync } from "node:fs";
import { createInterface } from "node:readline";
import { dirname, join, resolve } from "node:path";
import { setTimeout as delay } from "node:timers/promises";
import { DatabaseSync } from "node:sqlite";
import { seed } from "./seed.mjs";

function check(value, code) { if (!value) throw Error(code); }
const sha = b => createHash("sha256").update(b).digest("hex");
const now = () => new Date().toISOString();
const base = realpathSync(resolve(process.argv[2]));
const cli = realpathSync(join(base, "target/debug/auri.exe"));
check(process.platform === "win32" && /[\\/]d18[^\\/]*$/i.test(base) && cli.startsWith(base + "\\"), "use a separate D18 root");
const build = JSON.parse(readFileSync(join(base, "target/d18-observer.json"), "utf8"));
check(build.qaOnly && build.cli === sha(readFileSync(cli)), "unmatched QA pair");
const root = mkdtempSync(join(base, "run-"));
console.log(root);
const identity = lstatSync(root, { bigint: true });
const data = join(root, "data");
const workspace = join(root, "workspace");
const args = ["--data-dir", data, "--log-dir", join(root, "logs")];
const env = {};
for (const k of ["SystemRoot", "WINDIR", "COMSPEC", "SYSTEMDRIVE", "PATHEXT", "ProgramFiles", "ProgramFiles(x86)", "ProgramData", "PROCESSOR_ARCHITECTURE", "NUMBER_OF_PROCESSORS", "PATH", "LANG"]) {
  if (process.env[k]) env[k] = process.env[k];
}
for (const k of ["HOME", "USERPROFILE", "LOCALAPPDATA", "APPDATA", "TEMP", "TMP"]) {
  env[k] = join(root, k);
  mkdirSync(env[k]);
}
mkdirSync(workspace);
mkdirSync(data);
const opt = { windowsHide: true, env, cwd: root, stdio: "ignore" };
const receipt = {
  build, start: now(), windows: release(), arch: process.arch,
  nodeSha256: sha(readFileSync(cli)), processes: [], fields: [], state: "FAILED"
};
const save = () => writeFileSync(join(root, "node.json"), JSON.stringify(receipt, null, 2) + "\n");
const acp = join(root, "d18-acp.jsonl");

async function owner(run, task) {
  const desktop = join(base, "target/debug/auri-desktop.exe");
  run.desktopSha256 = sha(readFileSync(desktop));
  check(run.desktopSha256 === build.shell && run.desktopSha256 === receipt.processes[0].desktopSha256, "desktop version");
  const profile = join(data, "webview-profile");
  const child = spawn(desktop, args, { ...opt, env: { ...env, WEBVIEW2_USER_DATA_FOLDER: profile } });
  run.desktopPid = child.pid;
  const done = once(child, "exit");
  const deadline = setTimeout(() => { run.desktopTimeout = true; child.kill(); }, 145000);
  const ps = join(env.SystemRoot, "System32/WindowsPowerShell/v1.0/powershell.exe");
  const controls = spawn(ps, ["-NonInteractive", "-NoProfile", "-File", resolve("testing/d18/controls.ps1"), String(child.pid), desktop], { windowsHide: true, stdio: ["pipe", "pipe", "pipe"] });
  const result = createInterface({ input: controls.stdout })[Symbol.asyncIterator]();
  let n = 0;
  controls.stderr.on("data", b => { run.uiaError = (run.uiaError || "") + b.toString().split(/\r?\n/)[0].slice(0, 90) });
  try {
    check((await result.next()).value === "ready", "UI Automation not ready");
    const send = async frame => {
      if (frame !== "next") n++;
      controls.stdin.write(Buffer.from(JSON.stringify({ n, frame })).toString("base64") + "\n");
      const input = await result.next();
      check(!input.done, "lost observer");
      let reply;
      try { reply = JSON.parse(Buffer.from(input.value, "base64")) } catch { throw Error("observer transport " + input.value.length) }
      check(reply.n === n, "observer sequence");
      if (reply.report) run.ui = reply.report;
      check(!reply.failed, reply.failed);
      return reply;
    };
    const command = async (action, payload, deny = false) => {
      const requestId = randomUUID();
      run.actions[action] = (run.actions[action] || 0) + 1;
      const { response: msg } = await send({ type: "command", requestId, command: { action, payload } });
      check(msg.requestId === requestId, "request binding");
      const bytes = Buffer.byteLength(JSON.stringify(msg)) + 4;
      check(bytes <= 262144, "frame bound");
      run.maxFrame = Math.max(run.maxFrame || 0, bytes);
      if (deny) {
        check(msg.outcome.status === "err", "accepted invalid detail");
        return msg.outcome.category;
      }
      check(msg.outcome.status === "ok", action + " " + msg.outcome.category);
      check(msg.outcome.response.action === action, "response " + action + " got " + msg.outcome.response.action);
      return msg.outcome.response.data;
    };
    await task(command, run, send);
  } finally {
    controls.stdin.end();
    if (child.exitCode === null) {
      const closed = spawnSync(ps, ["-NoProfile", "-NonInteractive", "-Command",
        "$p=Get-Process -Id " + child.pid + "; if($p.Path -eq $env:D18_GUI){$p.PeakWorkingSet64;$p.CloseMainWindow()}"], { ...opt, env: { ...env, D18_GUI: desktop }, stdio: ["ignore", "pipe", "ignore"], timeout: 4000 });
      run.shellPeakBytes = Number(closed.stdout?.toString().split(/\r?\n/)[0]) || null;
    }
    const kill = setTimeout(() => { run.forced = true; child.kill(); }, 10000);
    [run.desktopExit] = await done;
    clearTimeout(kill); clearTimeout(deadline);
  }
  check(run.desktopExit === 0 && !run.forced && !run.desktopTimeout, "desktop shutdown");
}
async function daemon(phase, task) {
  check(sha(readFileSync(cli)) === receipt.nodeSha256, "binary changed");
  const child = spawn(cli, ["daemon", "start", "--foreground", ...args], opt);
  const run = { phase, pid: child.pid, started: now(), actions: {} };
  receipt.processes.push(run);
  const exit = once(child, "exit").then(([code]) => { run.exit = code; run.exited = now(); });
  const deadline = setTimeout(() => { run.timeout = true; child.kill(); }, 420000);
  let ready = false;

  try {
    for (const ms of [120, 250, 500, 1000, 2000, 4000, 8000]) {
      await delay(ms);
      check(child.exitCode === null, "daemon startup " + child.exitCode);
      if (!existsSync(join(data, "host.lock"))) continue;
      const status = spawnSync(cli, ["status", "--json", ...args], { ...opt, stdio: ["ignore", "pipe", "ignore"], timeout: 6000 });
      if (status.status === 0) {
        const { remoteGatewayEnabled, activeSessions, protocolVersion } = JSON.parse(status.stdout);
        check(!remoteGatewayEnabled && !activeSessions && protocolVersion === 1, "unsafe initial status");
        ready = true; break;
      }
    }
    check(ready && child.exitCode === null, "no isolated daemon");
    await owner(run, task);
    if (run.phase === 'cold' && process.argv.includes('--desktop')) await native();
  } finally {

    if (ready && child.exitCode === null) {
      const stat = spawnSync(join(env.SystemRoot, "System32/WindowsPowerShell/v1.0/powershell.exe"), ["-NoProfile", "-NonInteractive", "-Command",
        "$p=Get-Process -Id " + child.pid + "; if($p.Path -eq $env:D18_CLI){$p.PeakWorkingSet64}"], { ...opt, env: { ...env, D18_CLI: cli }, stdio: ["ignore", "pipe", "ignore"], timeout: 4000 });
      run.nodePeakBytes = Number(stat.stdout) || null;
      run.stop = spawnSync(cli, ["stop", ...args], { ...opt, timeout: 20000 }).status;
    }
    const force = setTimeout(() => { run.forced = true; child.kill(); }, 15000);
    await exit;
    clearTimeout(force); clearTimeout(deadline);
    save();
  }
  check(run.stop === 0 && run.exit === 0 && !run.timeout && !run.forced, "unclean stop");
}
// Read-only observer of the two synthetic databases. No session data is obtained for the protocol reader here.
function snapshot() {
  const result = {};
  for (const file of ["transcript.db", "control.db"]) {
    const db = new DatabaseSync(join(data, file), { readOnly: true });
    try {
      db.exec("BEGIN");
      const tables = db.prepare("SELECT name FROM sqlite_schema WHERE type='table' AND name NOT LIKE 'sqlite_%' ORDER BY name").all();
      for (const { name } of tables) {
        check(/^[a-zA-Z_0-9]+$/.test(name), "unexpected schema");
        const query = db.prepare('SELECT * FROM "' + name + '"');
        query.setReadBigInts(true);
        const h = createHash("sha256");
        for (const row of query.iterate()) h.update(JSON.stringify(row, (_, v) => typeof v === "bigint" ? v.toString() : v));
        result[file + "/" + name] = h.digest("hex");
      }
    } finally { db.close(); }
  }
  return result;
}

async function read(command, id, run) {
  const manifest = readFileSync(new URL("../fixtures/d18/fulltext-positive-v1.json", import.meta.url));
  receipt.fixtureSha256 = sha(manifest);
  const { specimens } = JSON.parse(manifest);
  const page = await command("session_history_page", { sessionId: id.sessionId, turnsPerPage: 1 });
  check(!page.hasWriteGap && page.sessionId === id.sessionId && page.generation && !page.nextContinuation, "page binding");
  receipt.generation = page.generation;
  receipt.listBytes = Buffer.byteLength(JSON.stringify(page));
  receipt.watermark = page.persistedWatermarkSeq;
  const fields = specimens.map(({ kind, field, nBytes }) => {
    const rows = page.items.filter(x => x.kind === kind);
    check(rows.length === 1, "unexpected kind count " + kind);
    const [{ itemKey, stamp, details, compactedAtMs, subagentSessionId }] = rows;
    const refs = details.filter(d => d.field === field);
    const rev = [stamp.anchorSeq, stamp.eventSeq, compactedAtMs ?? 0].join("-");
    check(!subagentSessionId && stamp.generation === page.generation && stamp.eventSeq <= receipt.watermark, "scope");
    check(refs.length === 1 && refs[0].status === "available" && refs[0].rawBytes === nBytes && refs[0].revision === rev, "field metadata " + kind + "/" + field + " " + refs[0]?.rawBytes);
    const param = { sessionId: id.sessionId, generation: page.generation, itemKey, field, revision: rev };
    const result = { kind, ...param, pages: [] };
    receipt.fields.push(result);
    return { param, result, parts: [], offset: 0 };
  });
  check(receipt.listBytes < 65536, "oversized preview");
  for (let remaining = 4; remaining > 0;) {
    for (const f of fields) {
      if (f.done) continue;
      const p = await command("history_detail", { ...f.param, offset: f.offset });
      const bytes = Buffer.from(p.dataBase64, "base64");
      const end = f.offset + bytes.length;
      check(bytes.toString("base64") === p.dataBase64 && p.status === "complete" && bytes.length > 0 && bytes.length <= 65536, "page bounds");
      check(end <= 700022 && (end === 700022 ? !("nextOffset" in p) : p.nextOffset === end), "continuation");
      f.parts.push(bytes);
      f.result.pages.push([f.offset, bytes.length, p.nextOffset ?? null]);
      f.offset = end;
      if (p.nextOffset === undefined) { f.done = true; remaining--; }
    }
  }
  receipt.total = 0;
  for (const [i, f] of fields.entries()) {
    const s = specimens[i];
    const bytes = Buffer.concat(f.parts);
    const tail = Buffer.from(s.label + ":EOF\t  ");
    const unit = Buffer.from(s.label + "|字|🚀\r\n");
    const full = Buffer.alloc(s.nBytes - tail.length, s.fillAscii);
    for (let n = 0; n + unit.length <= full.length; n += unit.length) unit.copy(full, n);
    Object.assign(f.result, { bytes: bytes.length, sha256: sha(bytes), tail: bytes.subarray(-tail.length).equals(tail), identical: bytes.equals(Buffer.concat([full, tail])) });
    check(f.result.identical && f.result.tail && f.result.sha256 === s.sha256, "byte comparison");
    receipt.total += bytes.length;
  }
  const wrong = { ...fields[0].param, offset: 0 };
  receipt.rejected = [];
  for (const patch of [{ sessionId: id.otherSessionId }, { revision: "1-1-0" }, { field: "reasoning" }, { offset: 700023 }]) {
    receipt.rejected.push(await command("history_detail", { ...wrong, ...patch }, true));
  }
  const after = await command("session_history_page", { sessionId: id.sessionId, turnsPerPage: 1 });
  check(after.persistedWatermarkSeq === receipt.watermark && after.generation === receipt.generation && !after.hasWriteGap, "watermark");
  check((await command("host_status", {})).activeSessions === 0, "unexpected active session");
  check(run.actions.history_detail === receipt.fields.reduce((n, f) => n + f.pages.length, 4), "page count");
}

try {
  let id;
  await daemon("write", async command => { id = await seed(command, workspace, root) });
  receipt.driver = readFileSync(acp, "utf8").trim().split("\n").map(line => JSON.parse(line));
  for (const { pid } of receipt.driver.filter(e => e.event === "start")) {
    check(receipt.driver.filter(e => e.pid === pid && e.event !== "input").map(e => e.event).join(",") === "start,initialize,new,prompt,completed", "driver lifecycle");
  }
  const prior = sha(readFileSync(acp));
  const before = snapshot();
  await daemon("cold", async (command, run) => {
    await read(command, id, run);
    check(sha(readFileSync(acp)) === prior, "driver launched on read");
    receipt.coldRead = true;
    save();

  });
  const after = snapshot();
  receipt.tablesChecked = Object.keys(before).length;
  receipt.changedTables = Object.keys(before).filter(k => before[k] !== after[k]);
  receipt.tableHashes = { before, after };
  check(receipt.tablesChecked > 0 && receipt.tablesChecked === Object.keys(after).length, "schema changed");
  check(!receipt.changedTables.length, "business changes " + receipt.changedTables.join(","));
  receipt.noDriverRestart = sha(readFileSync(acp)) === prior;
  check(receipt.noDriverRestart, "new ACP activity");
  // 仅清理本次独占创建的目录。任何路径或身份变化均保留现场。
  const current = lstatSync(root, { bigint: true });
  check(current.isDirectory() && current.dev === identity.dev && current.ino === identity.ino &&
    realpathSync(root) === root && dirname(root) === base, "test root changed");
  const dirs = [data, workspace, join(root, "logs"), env.HOME, env.USERPROFILE, env.LOCALAPPDATA, env.APPDATA, env.TEMP, env.TMP];
  for (const path of dirs) {
    check(dirname(path) === root && lstatSync(path).isDirectory() && realpathSync(path) === path, "unsafe cleanup path");
  }
  for (const path of dirs) rmSync(path, { recursive: true, maxRetries: 4, retryDelay: 500 });
  receipt.cleaned = dirs.every(path => !existsSync(path));
  check(receipt.cleaned, "incomplete cleanup");
  receipt.state = "PASSED";
} catch (e) {
  receipt.error = e.message.slice(0, 180);
  receipt.location = e.stack?.match(/(node|seed)\.mjs:\d+:\d+/)?.[0];
  process.exitCode = 1;
} finally {
  receipt.end = now();
  save();
  console.log(receipt.state, receipt.error ?? "", receipt.location ?? "", receipt.total ?? 0);
}

async function native() {
  const prior = sha(readFileSync(acp));
  receipt.native = [];
  for (let i = 0; i < 2; i++) {
    const session = { start: now(), actions: {} };
    receipt.native.push(session);
    await owner(session, async (_cmd, run, send) => {
      const fields = Array.from({ length: 4 }, () => ({ parts: [], offset: 0 }));
      let reply = await send("ui");
      while (reply.chunk) {
        const { index, offset, dataBase64 } = reply.chunk;
        const bytes = Buffer.from(dataBase64, "base64");
        const f = fields[index];
        check(f && f.offset === offset && bytes.length > 0 && bytes.length <= 65540, "DOM position");
        f.parts.push(bytes);
        f.offset += bytes.length;
        reply = await send("next");
      }
      const { specimens } = JSON.parse(readFileSync(new URL("../fixtures/d18/fulltext-positive-v1.json", import.meta.url)));
      check(run.ui?.phase === "complete" && run.ui.repeatAndSwitch && run.ui.requestCount === 46 && run.ui.total === receipt.total && run.ui.fields.every((f, j) => f.revision === receipt.fields[j].revision && f.done && f.offsets.length === 11 && f.offsets.every((off, k) => off === receipt.fields[j].pages[k][0])), "UI coverage");
      run.compared = fields.map((f, j) => {
        const bytes = Buffer.concat(f.parts);
        const s = specimens[j];
        const tail = s.label + ":EOF\t  ";
        const expected = Buffer.from((s.label + "|字|🚀\r\n").repeat(s.unitRepeats) + String.fromCharCode(s.fillAscii).repeat(s.fillBytes) + tail);
        check(bytes.equals(expected) && sha(bytes) === s.sha256, "DOM mismatch " + j);
        const aligned = run.ui.fields[j].offsets.filter((off, k, a) => k > 0 && off - a[k - 1] < 65536 && (bytes[a[k - 1] + 65536] & 192) === 128);
        check(aligned.length > 0 || run.ui.fields[j].splitUtf8 > 0, "UTF-8 boundary coverage");
        return { adjustedUtf8Pages: aligned.length, kind: s.kind, field: s.field, bytes: bytes.length, sha256: sha(bytes), identical: true, tail: true };
      });
    });
    session.end = now();
    save();
  }
  receipt.desktopNoDriver = sha(readFileSync(acp)) === prior;
  check(receipt.desktopNoDriver, "unexpected desktop write");
}
