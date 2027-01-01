import { execFileSync, spawn, spawnSync } from 'node:child_process';
import { once } from 'node:events';
import { mkdirSync, mkdtempSync, realpathSync, rmSync, writeFileSync } from 'node:fs';
import { createServer } from 'node:http';
import { basename, dirname, join, resolve } from 'node:path';
import { pathToFileURL } from 'node:url';
import { setTimeout as delay } from 'node:timers/promises';

let sequence = 0;

function command(token) {
  if (token === 'child') return 'Write-Output "auriga-child:$PID!"; Start-Sleep -Seconds 30';
  if (token === 'decline') return 'Set-Content -LiteralPath decline.txt -Value changed';
  if (token === 'approve') {
    return 'apply_patch <<PATCH\n*** Begin Patch\n*** Add File: approve.txt\n+changed\n*** End Patch\nPATCH';
  }
  if (token === 'edit') {
    return 'apply_patch <<PATCH\n*** Begin Patch\n*** Update File: tracked.txt\n-old\n+changed\n*** End Patch\nPATCH';
  }
}

async function respond(req, res) {
  if (!req.url.endsWith('/responses')) {
    res.writeHead(404).end();
    return;
  }
  req.setEncoding('utf8');
  let body = '';
  for await (const chunk of req) body += chunk;
  const last = JSON.parse(body).input.at(-1);
  const token = last?.role === 'user' ? last.content[0].text : '';
  res.writeHead(200, { 'Content-Type': 'text/event-stream' });
  const send = (data) => res.write('data: ' + JSON.stringify(data) + '\n\n');
  const id = 'resp_' + ++sequence;
  send({ type: 'response.created', response: { id, status: 'in_progress' } });
  if (token === 'hold' || token === 'steer') {
    const item = { type: 'message', role: 'assistant', id: 'msg_' + id, content: [] };
    send({ type: 'response.output_item.added', item, output_index: 0 });
    send({ type: 'response.output_text.delta', delta: 'running', output_index: 0, content_index: 0, item_id: item.id });
    return;
  }
  if (token === 'parallel') await delay(2200);
  const cmd = command(token);
  const item = cmd
    ? {
        type: 'function_call',
        id: 'fc_' + id,
        call_id: 'call_' + id,
        name: 'exec_command',
        arguments: JSON.stringify({ cmd, login: false, yield_time_ms: 35000 }),
      }
    : { type: 'message', role: 'assistant', id: 'msg_' + id, content: [] };
  send({ type: 'response.output_item.added', item, output_index: 0 });
  if (!cmd) {
    const text = body.includes('Auriga fixture skill loaded.') ? 'native-skill-expanded'
      : token === 'unicode' ? 'one\u2028two\u2029three' : 'auriga-live';
    send({
      type: 'response.output_text.delta',
      delta: text,
      output_index: 0,
      content_index: 0,
      item_id: item.id,
    });
    item.content.push({ type: 'output_text', text, annotations: [] });
  }
  send({ type: 'response.output_item.done', item, output_index: 0 });
  send({
    type: 'response.completed',
    response: {
      id,
      status: 'completed',
      output: [item],
      usage: { input_tokens: 23, output_tokens: 9, total_tokens: 32 },
    },
  });
  res.end();
}

// Codex 0.180 leaves the isolated updater running after daemon stop on Windows.
function stopFixtureUpdater(env) {
  execFileSync('powershell.exe', ['-NoProfile', '-NonInteractive', '-Command', [
    "$ErrorActionPreference = 'Stop'",
    "$prefix = Join-Path $env:CODEX_HOME 'packages\\app-server-daemon\\releases\\'",
    'Get-CimInstance Win32_Process -Filter "Name=\'codex.exe\'" | Where-Object {',
    '  $_.ExecutablePath -and $_.ExecutablePath.StartsWith($prefix) -and',
    "  $_.CommandLine.EndsWith(' app-server daemon pid-update-loop')",
    '} | ForEach-Object {',
    '  $proc = Get-Process -Id $_.ProcessId -ErrorAction SilentlyContinue',
    '  if ($proc -and $proc.Path -eq $_.ExecutablePath) {',
    '    Stop-Process -InputObject $proc',
    '    Wait-Process -InputObject $proc -Timeout 5',
    '  }',
    '}',
  ].join('\n')], { env, windowsHide: true, timeout: 15_000 });
}

export async function localCodex() {
  const base = resolve('.agents');
  mkdirSync(base, { recursive: true });
  if (realpathSync.native(base) !== base) throw new Error('Unexpected fixture directory');
  const dir = mkdtempSync(join(base, 'cx-'));
  function checkFixture() {
    if (dirname(dir) !== base || !/^cx-[a-zA-Z0-9]{6}$/.test(basename(dir)) ||
        realpathSync.native(dir) !== dir || realpathSync.native(home) !== home) {
      throw new Error('Unexpected Codex test path');
    }
  }
  const home = join(dir, 'home');
  const cwd = join(dir, 'ws');
  const tmp = join(dir, 'tmp');
  const skill = join(home, 'skills', 'auriga-sample');
  for (const path of [home, cwd, tmp, skill]) mkdirSync(path, { recursive: true });
  writeFileSync(join(skill, 'SKILL.md'), '---\nname: auriga-sample\ndescription: Local test\n---\nAuriga fixture skill loaded.\n');
  const env = {
    ...process.env,
    CODEX_HOME: home,
    AURIGA_CODEX_TEST_ROOT: cwd,
    TMP: tmp,
    TEMP: tmp,
    NO_PROXY: '127.0.0.1,localhost',
  };
  for (const key of ['OPENAI_BASE_URL', 'OPENAI_API_KEY', 'CODEX_API_KEY', 'CODEX_THREAD_ID']) {
    delete env[key];
  }
  for (const key of Object.keys(env)) {
    // The packaged pwsh.exe app alias fails with Win32 access denied in the restricted sandbox.
    if (key.toLowerCase() === 'path') {
      env[key] = env[key].split(';').filter((p) => !/windowsapps/i.test(p)).join(';');
    }
  }
  const server = createServer((req, res) => {
    respond(req, res).catch(() => res.destroy());
  });
  server.listen(0, '127.0.0.1');
  await once(server, 'listening');
  const config = [
    'model_provider = "local"',
    'model = "gpt-5.4"',
    'check_for_update_on_startup = false',
    '[model_providers.local]',
    'name = "Local integration"',
    'base_url = "http://127.0.0.1:' + server.address().port + '/v1"',
    'wire_api = "responses"',
    'requires_openai_auth = false',
    '[windows]',
    'sandbox = "unelevated"',
  ];
  writeFileSync(join(home, 'config.toml'), config.join('\n'));
  return {
    env,
    cwd,
    async close() {
      server.closeAllConnections();
      server.close();
      checkFixture();
      const stopped = spawnSync('codex.exe', ['app-server', 'daemon', 'stop'], {
        env: { ...env, CODEX_HOME: home },
        windowsHide: true,
        timeout: 60000,
      });
      if (stopped.status !== 0) throw new Error('Failed to stop isolated Codex daemon ' + home);
      checkFixture();
      stopFixtureUpdater({ ...env, CODEX_HOME: home });
      checkFixture();
      rmSync(dir, { recursive: true, maxRetries: 5 });
    },
  };
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  const fixture = await localCodex();
  try {
    const proc = spawn('cargo', ['run', '--locked', '-p', 'auriga-plugin-codex', '--example', 'daemon_smoke'], {
      env: fixture.env,
      stdio: 'inherit',
      windowsHide: true,
    });
    const [code] = await once(proc, 'exit');
    process.exitCode = code ?? 1;
  } finally {
    await fixture.close();
  }
}
