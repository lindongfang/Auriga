# Auriga 三阶段架构交叉复核

2027-01-01 · L3 · **FAIL**。现行设计有 7 项可复现的验收障碍。工程底座的 `npm run verify` 全部通过。此次只增加验证记录，所有发现均未修复。

## 审查意图与范围

检验一台 Windows 节点能否按同一套设计实现直接对话、多 Harness 协作和流程编排，尤其是终端切换、手机端操作与重启恢复。判据为[三阶段总纲](../requirements/000-auriga-product-roadmap.md)及[直聊](../requirements/002-direct-session-and-remote-approval.md)、[群聊](../requirements/003-multi-harness-collaboration.md)、[编排](../requirements/001-workflow-orchestration.md)三张验收表，结合 ADR 001、003、004 和三篇[现行架构](../architecture/README.md)。历史候选 `_arena/` 和已被取代的 ADR 002 不作为约束。

仓库没有远端和本地 `main`，唯一其他分支 `chore/project-initialization` 和当前 `docs/auriga-module-boundaries` 均在 `5aab16c`。以两者共同祖先为基线，纳入审查开始时 4 个已跟踪改动和 26 个未跟踪文件。本次记录不计入样本。三个独立审查工作树和一个主审复核工作树均在仓库内，逐一核对了 30 个文件的 SHA-256。

三路均继承当前模型。A 审查 Harness，B 审查协作和流程，C 审查客户端。主审逐项重跑 9 条候选，剔除 1 条、合并 1 对，得到下列 7 项。[上次记录](interrogate-2027-01-01.md)中 F2 声称已防止分叉并禁用 `switch_session`，总表后又称跨文档实质冲突清零。第 1、5 项说明这两项结论在当前快照上无法成立。

## 已复现的依赖行为

### 1. Pi 两端交替追加后，活动上下文缺一端的消息 · A

[运行时第 118 行](../architecture/auriga-harness-runtime.md#L118)给出写前检查、按需监听和重载，承诺终端切换时不会静默分叉。[需求 002 第 42、78 行](../requirements/002-direct-session-and-remote-approval.md#L42)要求能续接原生对话。

运行下方 Pi 探针。两份原生 `SessionManager` 打开同一文件。宿主检查通过后、追加前，终端插入一条消息。结果为 `preflight=true disk=seed,terminal,host active=seed,host`，重建给模型的上下文得到 `context=seed,host`。反向切换得到 `switch disk=seed,host,terminal active=seed,terminal`。

预期两次追加在同一条活动分支依次可见，或检测并明确报告冲突。对照组在终端写完后重新打开再追加，得到 `reload-first=seed,terminal,host`。原文件仍有全部记录，失去的是当前分支上的连续上下文。

### 2. 只读回看会原地改写旧版 Pi 文件 · A

[运行时第 117 行](../architecture/auriga-harness-runtime.md#L117)把 `SessionManager.open(file, sessionDir, fallbackCwd)` 描述为只读历史路径。Pi 探针对合成的 v2 会话只执行打开和读取，得到 `v2 read unchanged=false version=3`。再次读取已是 v3 的文件得到 `v3 read unchanged=true`。

只读回看应得到 `unchanged=true version=2`。本次观察到 SDK 在载入时迁移并重写源文件，无需发送消息。未接触用户会话。

### 3. Pi 的默认目录列表会返回其他工作区的会话 · A

[需求 002 第 16 行](../requirements/002-direct-session-and-remote-approval.md#L16)要求发现所选工作区的原生会话。[运行时第 117 行](../architecture/auriga-harness-runtime.md#L117)指定直接调用 `SessionManager.list(cwd, sessionDir)`。

Pi 探针在 `app-one` 和 `app/one` 各建一条会话，得到 `same-default-dir=true`、`app-one list=2 matching=1`。预期所选目录仅一条，`list=1 matching=1`。直接使用该 API 的返回值会把两个工作区混在一起。这里只验证列表结果，未验证任何客户端的数据展示或接管行为。

### 4. 普通 HTTP 页面没有架构指定的 Web Locks 接口 · C

[需求 002 第 62、79 行](../requirements/002-direct-session-and-remote-approval.md#L62)覆盖局域网明文 HTTP 普通页和同源多标签页续期。[ADR 004 第 61–62 行](../decisions/004-architecture-pruning-and-boundaries.md#L61)和[总架构第 97–98 行](../architecture/auriga-architecture.md#L97)指定用 `navigator.locks` 互斥。

下方 Edge 探针把普通域名映射到同一台回环 HTTP 服务。回环地址输出 `locks=object request=ok`，普通域名输出 `locks=undefined request=TypeError`。这里的 `ok` 只表示调用没有同步抛错，未等待 Promise 完成。预期降级页也能进入互斥回调，或有明确可用的等效路径。该探针只验证页面 API，未触发真实续期，也不能据此认定服务端宽限期会误吊销设备。

## 已复现的文档契约冲突和缺口

以下 PowerShell 命令从原文提取状态、操作或对象绑定。在仓库根目录或带有上述快照的独立工作树运行。

### 5. 阶段 3 把运行时禁用的 Pi 操作列为纠偏入口 · A、B

[编排设计第 67 行](../architecture/auriga-workflow-orchestration.md#L67)要求在审批或失败时打开对应的 Pi 会话。[运行时第 117 行](../architecture/auriga-harness-runtime.md#L117)明确禁用同一操作。预期流程给出允许调用的入口，`runtime_forbids=False`。

```powershell
rg -n --no-heading -o '(禁用 |Pi )\x60switch_session\x60' docs/architecture -g 'auriga-*.md'
$w=Get-Content -Raw -Encoding utf8 docs/architecture/auriga-workflow-orchestration.md; $h=Get-Content -Raw -Encoding utf8 docs/architecture/auriga-harness-runtime.md; $op=[regex]::Match($w,'Pi `([a-z_]+)`）打开').Groups[1].Value; "Pi correction=$op runtime_forbids=$($h.Contains('禁用 `'+$op+'`'))"
```

```text
docs/architecture\auriga-workflow-orchestration.md:67:Pi `switch_session`
docs/architecture\auriga-harness-runtime.md:117:禁用 `switch_session`
Pi correction=switch_session runtime_forbids=True
```

### 6. 群聊投递状态无法表示重启后的在途消息 · B

[需求 003 第 15、36 行](../requirements/003-multi-harness-collaboration.md#L36)给出投递状态。[第 64 行](../requirements/003-multi-harness-collaboration.md#L64)规定在途投递重启后要记为 `interrupted`，等待人工恢复。预期 `representable=True`。这里核对的是投递本身，成员回合另有状态。

```powershell
$d=Get-Content -Raw -Encoding utf8 docs/requirements/003-*.md; $s=[regex]::Match($d,'status = ([a-z|]+)').Groups[1].Value; $r=[regex]::Match($d,'在途投递诚实标记为 `([a-z_]+)`').Groups[1].Value; "allowed=$s restart=$r representable=$($r -in $s.Split('|'))"
```

```text
allowed=queued|delivered|acked|failed restart=interrupted representable=False
```

### 7. 两路并行后的审批示例无法确定要纠偏的会话 · B

[需求 001 第 50、59–61 行](../requirements/001-workflow-orchestration.md#L50)要求手机在并行分支到达审批点后，直接进入对应会话，查看修正后的差异。[架构示例第 28–34 行](../architecture/auriga-workflow-orchestration.md#L28)中，A、B 各自绑定不同的会话及工作树，C 只绑定审批请求。[第 61、67、97 行](../architecture/auriga-workflow-orchestration.md#L97)要求切入对应会话，但没有指定 C 如何选择 A 或 B。

预期在该示例中能确定目标会话，或有明确的人工选择规则。以下命令只证明示例中存在多个候选且没有直接绑定。复核同一文档的审批定义和验收步骤后，仍无间接选择规则。此项是设计缺口，尚无代码可验证实际路由。

```powershell
$w=Get-Content -Raw -Encoding UTF8 docs/architecture/auriga-workflow-orchestration.md; $rows=[regex]::Matches($w,'WorkItem (\w+) \((\w+)\).*?> (\w+)'); $need=[regex]::Match($w,'intervene -> 切入对应 (\w+)').Groups[1].Value; $targets=$rows | Where-Object {$_.Groups[3].Value -eq $need} | ForEach-Object {$_.Groups[1].Value}; $gate=$rows | Where-Object {$_.Groups[2].Value -eq 'approval'}; "gate=$($gate.Groups[1]) bound=$($gate.Groups[3]) need=$need direct=$($gate.Groups[3].Value -eq $need) candidates=$($targets -join ',')"
```

```text
gate=C bound=ApprovalRequest need=ManagedSession direct=False candidates=A,B
```

## 合并与剔除

| 审查者 | 提交 | 剔除 | 判定 |
| --- | --- | --- | --- |
| A | 4 | 0 | 第 1、2、3、5 项均复现 |
| B | 4 | 1 | 第 5 项与 A 合并，第 6、7 项保留。下方投递正文探针自己裁剪了字段，不能证明重启一定丢失正文 |
| C | 1 | 0 | 第 4 项复现，结论仅限浏览器 API |

B 的剔除项按文档列出的部分字段执行投影。原文没有规定此投影等于完整序列化格式，探针自身排除了 `text`，因此 `restored=False` 不足以判定消息丢失。

```powershell
$l=(Select-String -Encoding utf8 -Path docs/requirements/003-*.md -Pattern '显式投递状态').Line.Split('（')[0]; $keys=@([regex]::Matches($l,'`([a-z_/]+)`')|ForEach-Object {$_.Groups[1].Value})+@('idempotency_key','status'); $p=[PSCustomObject]@{room_sequence=1;from='human';'to/mentions'='busy';causation_id=0;idempotency_key='k';status='queued';text='fix A'} | Select-Object -Property $keys | ConvertTo-Json -Compress; $p; "restored=$((ConvertFrom-Json $p).text -eq 'fix A')"
```

```text
{"room_sequence":1,"from":"human","to/mentions":"busy","causation_id":0,"idempotency_key":"k","status":"queued"}
restored=False
```

## 可复跑的依赖探针

在 Windows 的独立临时工作树中用 PowerShell 运行。下列脚本把原先的 `node probe.mjs` 改为标准输入，便于直接复制。主审已用两种入口核对，另为 Pi 增加上下文、重载、v3 读取与默认目录对照。探针会在当前目录创建合成会话或独立 Edge 配置，不读取真实对话或登录信息。

### Pi 1.12.0

```powershell
$install=Join-Path (Split-Path (Split-Path (Get-Command pi).Source)) install
$v=(Get-Content "$install\current-version").Trim()
$env:SDK=Join-Path $install "releases\$v\node_modules\@earendil-works\pi-coding-agent\dist"
$v
@'
import {statSync,mkdtempSync,readFileSync,writeFileSync,mkdirSync} from 'node:fs';
import {resolve} from 'node:path';
import {pathToFileURL} from 'node:url';
const dir=mkdtempSync(resolve('probe-'));
process.env.PI_CODING_AGENT_DIR=dir;
const {SessionManager:S}=await import(pathToFileURL(resolve(process.env.SDK,'core/session-manager.js')));
const send=(s,content)=>s.appendMessage({role:'user',content,timestamp:Date.now()});
const terminal=S.create(process.cwd(),dir);
send(terminal,'seed');
const file=terminal.getSessionFile(), host=S.open(file);
const stamp=()=>{const s=statSync(file);return s.mtimeMs+':'+s.size};
const last=stamp();
const current=stamp()===last;
send(terminal,'terminal');
send(host,'host');
const fresh=S.open(file);
const text=rows=>rows.map(e=>e.message.content).join(',');
console.log('preflight='+current,'disk='+text(fresh.getEntries()),'active='+text(fresh.getBranch()));
const t=S.create(process.cwd(),dir);
send(t,'seed');
const h=S.open(t.getSessionFile());
send(h,'host');
send(t,'terminal');
const reload=S.open(t.getSessionFile());
console.log('switch disk='+text(reload.getEntries()),'active='+text(reload.getBranch()));
const old=resolve(dir,'old.jsonl');
const lines=readFileSync(file,'utf8').trim().split('\n').slice(0,2).map(JSON.parse);
lines[0].version=2;
const before=lines.map(x=>JSON.stringify(x)).join('\n')+'\n';
writeFileSync(old,before);
S.open(old,dir,process.cwd()).getEntries();
const after=readFileSync(old,'utf8');
console.log('v2 read unchanged='+(before===after),'version='+JSON.parse(after.split('\n')[0]).version);
const a=resolve(dir,'app-one'), b=resolve(dir,'app/one');
for(const cwd of [a,b]){mkdirSync(cwd,{recursive:true});send(S.create(cwd),'hello');}
const listed=await S.list(a,S.create(a).getSessionDir());
console.log('app-one list='+listed.length,'matching='+listed.filter(s=>s.cwd===a).length);
console.log('context='+fresh.buildSessionContext().messages.map(m=>m.content).join(','));
const t2=S.create(process.cwd(),dir);
send(t2,'seed');
const f2=t2.getSessionFile();
const h2=S.open(f2);
send(t2,'terminal');
const h3=S.open(f2);
send(h3,'host');
console.log('reload-first='+text(S.open(f2).getBranch()));
const bytes=readFileSync(old);
S.open(old,dir,process.cwd()).getEntries();
console.log('v3 read unchanged='+bytes.equals(readFileSync(old)));
console.log('same-default-dir='+ (S.create(a).getSessionDir()===S.create(b).getSessionDir()));
'@ | node --input-type=module
```

```text
1.12.0
preflight=true disk=seed,terminal,host active=seed,host
switch disk=seed,host,terminal active=seed,terminal
v2 read unchanged=false version=3
app-one list=2 matching=1
context=seed,host
reload-first=seed,terminal,host
v3 read unchanged=true
same-default-dir=true
```

### Edge 159.0.4402.78

```powershell
@'
import { createServer } from 'node:http';
import { execFile } from 'node:child_process';
import { promisify } from 'node:util';
import { mkdtempSync } from 'node:fs';
import { resolve } from 'node:path';
const edge = String.raw`C:\Program Files (x86)\Microsoft\Edge\Application\msedge.exe`;
const srv = createServer((req, res) => {
  res.setHeader('Content-Type', 'text/html');
  res.end('<body><script>let lock; try { navigator.locks.request("demo", () => {}); lock = "ok" } catch (e) { lock=e.name } document.body.textContent=[location.hostname, "secure="+isSecureContext, "locks="+typeof navigator.locks, "request="+lock, "broadcast="+typeof BroadcastChannel].join(" ")</script>');
});
srv.listen(0, '127.0.0.1', async () => {
  try {
    for(const name of ['127.0.0.1','auriga.test']) {
      const {stdout}=await promisify(execFile)(edge, ['--headless','--disable-gpu','--no-first-run','--disable-background-networking','--no-proxy-server','--host-resolver-rules=MAP auriga.test 127.0.0.1, MAP * ~NOTFOUND, EXCLUDE 127.0.0.1','--user-data-dir='+mkdtempSync(resolve('edge-')), '--dump-dom', 'http://'+name+':'+srv.address().port+'/'], {windowsHide:true, timeout:15000});
      console.log(stdout.match(/<body>([^<]*)<\/body>/)?.[1] ?? stdout.slice(0,350));
    }
  } finally {srv.close();}
});
'@ | node --input-type=module
```

```text
127.0.0.1 secure=true locks=object request=ok broadcast=function
auriga.test secure=false locks=undefined request=TypeError broadcast=function
```

## 其余检查和未执行项

### 基线与工程门禁

```powershell
git status --short --branch --untracked-files=all
git branch -avv
git remote -v
git merge-base HEAD chore/project-initialization
git diff --name-only 5aab16c
git ls-files --others --exclude-standard
git diff --check 5aab16c
node -v
npm -v
npm run verify
```

- `git merge-base` 输出 `5aab16cec11d772a25ac40dab4a243281cbb0ebb`。跟踪文件的 `git diff --check` 退出码 0，Git 提示验证目录 README 的 CRLF 将规范化为 LF。
- Node.js `v22.20.0`、npm `10.9.3`。独立工作树中的 `npm run verify` 退出码 0。

| 检查 | 结果 | 输出摘要 |
| --- | --- | --- |
| `npm run format` | PASS | format check passed for 7 source files |
| `npm run lint` | PASS | lint passed for 7 source files |
| `npm run typecheck` | PASS | tsc --noEmit -p jsconfig.json，无错误 |
| `npm run secret-scan` | PASS | secret scan passed for 8 project files |
| `npm run deps:check` | PASS | dependency and lockfile check passed (2 dev dependencies) |
| `npm test` | PASS | 1 pass, 0 fail，仅项目元数据测试 |
| `npm run build` | PASS | build completed，输出在复核工作树的 dist |

### Markdown 格式与本地文件链接

```powershell
@'
const fs=require('node:fs'), path=require('node:path');
const files=fs.readdirSync('docs',{recursive:true}).filter(f=>f.endsWith('.md')).map(f=>path.join('docs',f));
function check(list){
 let links=0, bad=0, format=0;
 for (const f of list) {
  const s=fs.readFileSync(f,'utf8');
  if(!s.endsWith('\n')||/[ \t]+$/m.test(s)) {format++;console.log('format',f)}
  for (const [,p] of s.matchAll(/\]\(([^)\s#]+)(?:#[^)]*)?\)/g)) {
   if(/^\w+:/.test(p))continue;
   links++;if(!fs.existsSync(path.resolve(path.dirname(f),decodeURIComponent(p)))) {bad++;console.log(f,p)}
  }
 }
 console.log({files:list.length,links,bad,format});
}
check(files);check(['README.md','AGENTS.md']);
'@ | node
```

审查样本输出 `{ files: 31, links: 64, bad: 0, format: 0 }`，另有根目录 `{ files: 2, links: 5, bad: 0, format: 0 }`。只核对本地文件存在性、末尾换行及行尾空白，不解析锚点。计数不含本次新增记录。 增加本记录后，`docs/` 输出 `{ files: 32, links: 85, bad: 0, format: 0 }`。

### Codex 离线协议对照

在临时工作树内导出本机 CLI 的两组 Schema，按默认 Schema 统计，并列出与运行时文档相交的方法名。

```powershell
$env:CODEX_HOME=Join-Path (Get-Location) '.codex-scratch'
New-Item -ItemType Directory -Path $env:CODEX_HOME -Force | Out-Null
codex --version
codex app-server generate-json-schema --out .stable
codex app-server generate-json-schema --experimental --out .experimental
@'
const fs=require('node:fs');
const docs=fs.readFileSync('docs/architecture/auriga-harness-runtime.md','utf8');
for(const k of ['ClientRequest','ClientNotification','ServerRequest','ServerNotification']){
  const methods=JSON.parse(fs.readFileSync('.stable/'+k+'.json')).oneOf.flatMap(r=>r.properties.method.enum);
  console.log(k,methods.length,methods.filter(m=>docs.includes('`'+m+'`')).join(' '));
}
'@ | node
```

```text
codex-cli 0.180.0
ClientRequest 111 thread/resume thread/compact/start thread/revert thread/list thread/read skills/list turn/interrupt review/start windowsSandbox/readiness command/exec/terminate
ClientNotification 1
ServerRequest 10 item/commandExecution/requestApproval item/fileChange/requestApproval item/tool/requestUserInput item/permissions/requestApproval
ServerNotification 88 turn/plan/updated item/autoApprovalReview/started item/autoApprovalReview/completed autoApprovalReview/strictReviewRequired
```

### 未执行和边界

| 未执行 | 原因和剩余风险 |
| --- | --- |
| Rust 节点、共享宿主、Tauri、协作和流程集成测试 | 仍是设计草案，尚无上述业务代码。进程中断、完整恢复及真实界面均无通过结论 |
| 真实模型回合、用户会话及设备续期 | 使用本地合成数据和空回调，未验证模型缓存、长任务控制或凭证生命周期 |
| 手机真机、真实局域网和 Tailscale | 本次用 Edge 的两种 HTTP 主机名对照，不能代替手机端端到端验收 |
| 远程 CI、跨厂商复核 | 仓库没有远端，可用评审模型属同一厂商。仅有本地门禁和独立工作树复核证据 |
