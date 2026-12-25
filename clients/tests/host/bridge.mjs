import { expect, test as base } from "@playwright/test";
import { spawn } from "node:child_process";
import { createInterface } from "node:readline";
import { once } from "node:events";
import { createHash } from "node:crypto";
import { existsSync, writeFileSync, readFileSync, mkdtempSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, dirname } from "node:path";
import { Buffer } from "node:buffer";
import process from "node:process";
import { setTimeout as delay } from "node:timers/promises";

export const digest = text => "turn " + createHash("sha256").update(text).digest("hex");

// 只替代桌面壳的 IPC 调用和事件，浏览器运行生产构建、真实传输和订阅。
function installDesktop() {
  let id = 0;
  const callbacks = new Map();
  const topics = new Map();
  const forget = (_, key) => { callbacks.delete(key); topics.delete(key); };
  const nativeFetch = globalThis.fetch.bind(globalThis);
  globalThis.fetch = async (input, init) => {
    const url = typeof input === "string"
      ? input
      : input instanceof globalThis.URL
        ? input.href
        : input?.url ?? String(input);
    const match = /^(?:http:\/\/auriga-blob\.localhost|auriga-blob:\/\/localhost)\/nodes\/([^/?#]+)\/([^/?#]+)$/.exec(url);
    if (!match) return nativeFetch(input, init);
    let range = null;
    const rawHeaders = init?.headers ?? (input instanceof globalThis.Request ? input.headers : undefined);
    if (rawHeaders instanceof globalThis.Headers) {
      range = rawHeaders.get("Range") ?? rawHeaders.get("range");
    } else if (Array.isArray(rawHeaders)) {
      const pair = rawHeaders.find(([k]) => String(k).toLowerCase() === "range");
      range = pair ? String(pair[1]) : null;
    } else if (rawHeaders && typeof rawHeaders === "object") {
      const key = Object.keys(rawHeaders).find(k => k.toLowerCase() === "range");
      range = key ? String(rawHeaders[key]) : null;
    }
    const res = await globalThis.ownerBlobRead(decodeURIComponent(match[1]), decodeURIComponent(match[2]), range);
    const headers = new globalThis.Headers();
    if (res.contentType) headers.set("Content-Type", res.contentType);
    if (res.contentRange) headers.set("Content-Range", res.contentRange);
    let bytes = new Uint8Array(0);
    if (res.bytesB64) {
      const bin = globalThis.atob(res.bytesB64);
      bytes = new Uint8Array(bin.length);
      for (let i = 0; i < bin.length; i++) bytes[i] = bin.charCodeAt(i);
      headers.set("Content-Length", String(bytes.byteLength));
    }
    return new globalThis.Response(res.status === 204 || res.status === 304 ? null : bytes, {
      status: res.status,
      headers,
    });
  };
  Object.assign(globalThis, {
    isTauri: true,
    __TAURI_EVENT_PLUGIN_INTERNALS__: { unregisterListener: forget },
    __TAURI_INTERNALS__: {
      metadata: { currentWindow: { label:"main" }, currentWebview: { label:"main" } },
      transformCallback: fn => { callbacks.set(++id, fn); return id; },
      invoke: async (command, args, options) => {
        if (command === "plugin:event|listen") {
          topics.set(args.handler, args.event);
          return args.handler;
        }
        if (command === "plugin:event|unlisten") return forget(args.event,args.eventId);
        if (command === "plugin:window|is_maximized") return false;
        if (command === "desktop_probe_remote_connections") return;
        if (command === "desktop_stage_ephemeral_blob") {
          const bytes = args instanceof Uint8Array ? args : new Uint8Array(args);
          let binary = "";
          for (let i = 0; i < bytes.length; i += 0x8000) {
            binary += String.fromCharCode(...bytes.subarray(i, i + 0x8000));
          }
          return globalThis.ownerStage(options?.headers ?? {}, globalThis.btoa(binary));
        }
        const frame=args?.frame;
        // 记录生产工作台发起续订的同步时刻，禁止用续订后的重放结果代替已应用证据。
        const visible=frame?.target?.kind==="cursor_stream"
          ? [...globalThis.document.querySelectorAll('[aria-label="消息时间线"] article')]
            .some(el=>el.getClientRects().length > 0 && el.textContent.includes("marker-during")) : false;
        return globalThis.ownerIPC(command,frame,visible,args?.nodeId,args?.connectionGeneration);
      },
    },
    hostEvent: ({event,payload}) => {
      let count = 0;
      for (const [key,topic] of [...topics]) if (event === topic) {
        callbacks.get(key)({event,id:key,payload});
        count++;
      }
      return count;
    },
  });
}

function classifyBridgeMessage(msg) {
  if (typeof msg.requestId === "string" && !msg.frame) return msg.requestId;
  if ("workspace" in msg) return "workspace";
  if ("stagedBlob" in msg || "stagedBlobError" in msg) return "stage_blob";
  if ("blobRead" in msg) return "read_blob";
  if ("blobInspection" in msg) return "inspect_blobs";
  if ("welcome" in msg) return "welcome";
  if ("disconnected" in msg) return "disconnected";
  if ("flushed" in msg) return "flushed";
  return msg.frame?.requestId ?? Object.keys(msg)[0];
}

class Host {
  calls = [];
  remoteCalls = [];
  remoteNodes = [];
  remoteResponder;
  remoteChannels = new Map();
  channels = new Map();
  reads = [];
  blobReads = [];
  stagedBlobs = [];
  events = [];
  attempts = [];
  candidates = [];
  waiting = 0;
  appliedAtSubscribe = [];
  subscribeFrames = [];
  summaries = [];
  control = [];
  pages = [];
  held = [];
  heldHistoryPages = [];
  delayed = [];
  delivered = 0;
  subscriptions = 0;
  welcomes = 0;
  seq = 0;
  bridgeSeq = 0;
  expectZeroDriver = false;
  expectMaxDriverPids = null;
  expectZeroDriverCalls = false;
  waitTwoMiBOnReconnect = false;
  bindingsInstalled = false;
  serial = Promise.resolve();
  sidebandQueue = Promise.resolve();
  pending = new Map();
  constructor(page) {
    this.page = page;
    this.home = mkdtempSync(join(tmpdir(),"auriga-browser-"));
    const env = { AURIGA_BROWSER_DRIVER:process.env.AURIGA_BROWSER_DRIVER,
      PATH:process.platform==="win32"?join(process.env.SystemRoot,"System32"):"/usr/bin:/bin",
      HOME:this.home, USERPROFILE:this.home, CODEX_HOME:this.home,
      APPDATA:this.home, LOCALAPPDATA:this.home, TMP:this.home,TEMP:this.home,TMPDIR:this.home };
    for (const k of ["SystemRoot","WINDIR","COMSPEC","PATHEXT","SystemDrive","LANG"]) {
      if (process.env[k]) env[k] = process.env[k];
    }
    this.child = spawn(process.env.AURIGA_BROWSER_BRIDGE, [], {env,cwd:this.home,windowsHide:true});
    this.closed = once(this.child,"close");
    this.start = this.wait("workspace");
    this.child.stderr.resume(); // 错误不转储帧或正文
    createInterface({input:this.child.stdout}).on("line", line => {
      const msg = JSON.parse(line);
      if(msg.candidate){ this.candidates.push(msg.candidate); return; }
      if(msg.pending){this.waiting++;return;}
      if(msg.attempt != null){ this.attempts.push(msg.attempt); return; }
      if (msg.wireFailure) {
        this.failure=Error("宿主下行无法编码 "+JSON.stringify(msg.wireFailure));
        return;
      }
      if (msg.channelWireFailure) {
        this.failure = Error("命名通道下行无法编码 " + JSON.stringify(msg.channelWireFailure));
        return;
      }
      if (msg.channelFrame) {
        const { channel, frame } = msg.channelFrame;
        const ch = this.channels.get(channel);
        if (ch) {
          ch.frames.push(frame);
          const pending = frame.requestId && ch.pending.get(frame.requestId);
          if (pending) {
            ch.pending.delete(frame.requestId);
            pending(frame);
          } else if (ch.onFrame) {
            this.serial = this.serial.then(() => ch.onFrame(frame)).catch(e => { this.failure = e; });
          }
        }
        return;
      }
      if (msg.channelClosed) {
        const { channel, reason } = msg.channelClosed;
        const ch = this.channels.get(channel);
        if (ch) {
          ch.closed = true;
          ch.closeReason = reason;
          this.channels.delete(channel);
          for (const [, reject] of ch.rejectors) reject(Error(`通道 ${channel} 已关闭 (${reason})`));
          ch.pending.clear();
          ch.rejectors.clear();
          if (ch.onClose) {
            this.serial = this.serial.then(() => ch.onClose(reason)).catch(e => { this.failure = e; });
          }
        }
        if (typeof msg.requestId === "string") {
          const cb = this.pending.get(msg.requestId);
          if (cb) {
            this.pending.delete(msg.requestId);
            cb(msg);
          }
        }
        return;
      }
      const key = classifyBridgeMessage(msg);
      const callback = this.pending.get(key);
      if (callback) {
        this.pending.delete(key);
        callback(msg);
      } else if (msg.frame) {
        this.serial = this.serial.then(()=>this.onFrame(msg.frame)).catch(e=>{ this.failure = e; });
      }
    });
  }
  wait(key, line, timeoutMs = 15000) {
    return new Promise((resolve,reject)=>{
      const timer = globalThis.setTimeout(()=>reject(Error("宿主超时 "+key)),timeoutMs);
      this.pending.set(key, msg=>{ globalThis.clearTimeout(timer); resolve(msg); });
      if (line) this.child.stdin.write(line+"\n");
    });
  }
  v2Request(prefix, payload = {}, timeoutMs = 15000) {
    const requestId = "bridge-" + (++this.bridgeSeq);
    return this.wait(requestId, prefix + ":" + JSON.stringify({ ...payload, requestId }), timeoutMs);
  }
  sideband(key, line) {
    const run = () => this.wait(key, line);
    const next = this.sidebandQueue.then(run, run);
    this.sidebandQueue = next.then(() => {}, () => {});
    return next;
  }
  async stageBlobRaw({ blobId, mediaType = "application/octet-stream", bytesB64, expiresAtMs, channel }) {
    const payload = { blobId, mediaType, bytesB64 };
    if (expiresAtMs != null) payload.expiresAtMs = expiresAtMs;
    if (channel != null) payload.channel = channel;
    const res = await this.v2Request("stage_blob", payload);
    if (res.stagedBlobError) {
      const err = Error("stage_blob " + (res.category || res.stagedBlobError));
      err.category = res.category || res.stagedBlobError;
      throw err;
    }
    return res.stagedBlob;
  }
  async stageBlob({ blobId, mediaType = "application/octet-stream", bytes, expiresAtMs, channel }) {
    const bytesB64 = Buffer.from(bytes).toString("base64");
    return this.stageBlobRaw({ blobId, mediaType, bytesB64, expiresAtMs, channel });
  }
  async readBlob(blobId, range = null, channel = undefined) {
    const payload = { blobId };
    if (range) payload.range = range;
    if (channel != null) payload.channel = channel;
    const { blobRead } = await this.v2Request("read_blob", payload);
    return blobRead;
  }
  async inspectBlobs(blobIds) {
    const { blobInspection } = await this.v2Request("inspect_blobs", { blobIds });
    return blobInspection;
  }
  async inspectSession(query) {
    const { sessionInspection } = await this.v2Request("inspect_session", query);
    return sessionInspection;
  }
  async unloadSession(sessionId) {
    const { sessionUnloaded } = await this.v2Request("unload_session", { sessionId });
    return sessionUnloaded;
  }
  async setClaimBarrier(spec) {
    const res = await this.v2Request("set_claim_barrier", spec);
    if (res.claimBarrierError) {
      const err = Error("set_claim_barrier " + res.claimBarrierError.message);
      err.category = res.claimBarrierError.category;
      throw err;
    }
    return res.claimBarrierArmed;
  }
  async waitClaimBarrierHit(id, timeoutMs = 10000) {
    const { claimBarrierHit } = await this.v2Request("wait_claim_barrier_hit", { id, timeoutMs }, timeoutMs + 5000);
    return claimBarrierHit;
  }
  async releaseClaimBarrier(id) {
    const { claimBarrierReleased } = await this.v2Request("release_claim_barrier", { id });
    return claimBarrierReleased;
  }
  async clearClaimBarriers(id) {
    const payload = id ? { id } : {};
    const { claimBarriersCleared } = await this.v2Request("clear_claim_barriers", payload);
    return claimBarriersCleared;
  }
  async revokeDevice(deviceId) {
    const res = await this.v2Request("revoke_device", { deviceId });
    if (res.deviceRevokeError) {
      const err = Error("revoke_device " + res.deviceRevokeError.message);
      err.category = res.deviceRevokeError.category;
      throw err;
    }
    return res.deviceRevoked;
  }
  async openChannel({ channel, role, deviceId, notifierScopeId, autoPair = true, helloClientKind, features } = {}) {
    const payload = { channel, role, autoPair };
    if (deviceId !== undefined) payload.deviceId = deviceId;
    if (notifierScopeId !== undefined) payload.notifierScopeId = notifierScopeId;
    if (helloClientKind !== undefined) payload.helloClientKind = helloClientKind;
    if (features !== undefined) payload.features = features;
    const res = await this.v2Request("channel_open", payload);
    if (res.channelOpenError) {
      const err = Error(`channel_open(${channel}): ${res.channelOpenError.category} ${res.channelOpenError.message}`);
      err.category = res.channelOpenError.category;
      throw err;
    }
    const info = res.channelOpened;
    const state = {
      channel: info.channel,
      role: info.role,
      clientId: info.clientId,
      deviceId: info.deviceId ?? null,
      welcome: info.welcome,
      frames: [],
      pending: new Map(),
      rejectors: new Map(),
      closed: false,
      closeReason: null,
      onFrame: null,
      onClose: null,
    };
    this.channels.set(info.channel, state);
    const api = {
      get channel() { return state.channel; },
      get role() { return state.role; },
      get clientId() { return state.clientId; },
      get deviceId() { return state.deviceId; },
      get welcome() { return state.welcome; },
      get frames() { return state.frames; },
      get closed() { return state.closed; },
      get closeReason() { return state.closeReason; },
      set onFrame(fn) { state.onFrame = fn; },
      set onClose(fn) { state.onClose = fn; },
      send: frame => {
        this.child.stdin.write("channel_send:" + JSON.stringify({ channel: state.channel, frame }) + "\n");
      },
      commandRaw: (action, cmdPayload) => {
        const requestId = `${state.channel}-req-${++this.seq}`;
        return new Promise((resolve, reject) => {
          const timer = globalThis.setTimeout(() => {
            state.pending.delete(requestId);
            state.rejectors.delete(requestId);
            reject(Error(`通道 ${state.channel} 超时 ${action}`));
          }, 15000);
          state.pending.set(requestId, frame => {
            globalThis.clearTimeout(timer);
            state.rejectors.delete(requestId);
            resolve(frame.outcome);
          });
          state.rejectors.set(requestId, err => {
            globalThis.clearTimeout(timer);
            reject(err);
          });
          api.send({ type: "command", requestId, command: { action, payload: cmdPayload } });
        });
      },
      command: async (action, cmdPayload) => {
        const outcome = await api.commandRaw(action, cmdPayload);
        if (outcome.status !== "ok") {
          const err = Error(`${state.channel}:${action} ${outcome.category}`);
          err.category = outcome.category;
          throw err;
        }
        return outcome.response.data;
      },
      stageBlob: opts => this.stageBlob({ ...opts, channel: state.channel }),
      readBlob: (blobId, range = null) => this.readBlob(blobId, range, state.channel),
      close: async () => {
        if (state.closed) return;
        await this.v2Request("channel_close", { channel: state.channel });
      },
    };
    return api;
  }
  bindRemoteChannel(nodeId, channelObj, { label, connectionGeneration = 1 } = {}) {
    const descriptor = {
      nodeId,
      label: label ?? nodeId,
      status: "connected",
      connected: true,
      connectionGeneration,
      grantedScope: channelObj.welcome.grantedScope,
      acceptedFeatures: channelObj.welcome.acceptedFeatures ?? [],
      protocolVersion: channelObj.welcome.protocolVersion,
      productVersion: channelObj.welcome.productVersion,
    };
    this.remoteNodes = [...this.remoteNodes.filter(n => n.nodeId !== nodeId), descriptor];
    this.remoteChannels.set(nodeId, { channelObj, connectionGeneration });
    channelObj.onFrame = async frame => {
      await this.emit("remote-server-frame", { nodeId, connectionGeneration, frame });
    };
    return descriptor;
  }
  async connectRole(role = "owner") {
    const cmd = role === "owner" ? "connect" : "connect:" + role;
    const expected = role === "owner" ? "local_owner" : role === "admin" ? "local_admin" : role;
    const { welcome } = await this.wait("welcome", cmd);
    expect(welcome.grantedScope).toBe(expected);
    return welcome;
  }
  async connect() {
    const welcome = await this.connectRole("owner");
    if (this.boot) expect(welcome.nodeId).toBe(this.boot.nodeId);
    this.welcomes++;
    if (this.welcomes===3 && this.sub && this.waitTwoMiBOnReconnect) {
      const sessionId=this.session,generation=this.generation;
      await expect.poll(async()=> {
        await this.flush();
        return Promise.all([null,this.sub].map(async subagentSessionId=>{
          const history=await this.command("session_history_page",{sessionId,generation,subagentSessionId,direction:"backward_from_latest",turnsPerPage:10});
          return history.items.some(i=>i.details?.[0]?.rawBytes===2097152);
        }));
      },{timeout:15000}).toEqual([true,true]);
    }
    this.boot = {...welcome,connected:true,backing:"in_process",desktopProductVersion:welcome.productVersion,
      desktopProtocolVersion:welcome.protocolVersion};
    return this.boot;
  }
  async commandRaw(action, payload) {
    const requestId = "fixture-" + (++this.seq);
    const { frame } = await this.wait(requestId, JSON.stringify({ type: "command", requestId, command: { action, payload } }));
    return frame.outcome;
  }
  async command(action,payload) {
    const outcome = await this.commandRaw(action, payload);
    if (outcome.status!=="ok") throw Error(action+" "+outcome.category);
    return outcome.response.data;
  }
  async probeRole(role, fn) {
    await this.wait("disconnected", "disconnect");
    const welcome = await this.connectRole(role);
    try {
      return await fn(welcome);
    } finally {
      await this.wait("disconnected", "disconnect");
      await this.connectRole("owner");
    }
  }
  async installPageBindings() {
    if (this.bindingsInstalled) return;
    this.bindingsInstalled = true;
    await this.page.exposeBinding("ownerStage", async ({ frame }, headers, bytesB64) => {
      if (frame !== this.page.mainFrame() || new globalThis.URL(frame.url()).origin !== "http://127.0.0.1:4186") throw Error("origin");
      const blobId = headers["x-auriga-blob-id"];
      const mediaType = headers["x-auriga-media-type"] || "application/octet-stream";
      const ttlSeconds = Number(headers["x-auriga-ttl-seconds"] || "600");
      const nodeId = headers["x-auriga-node-id"] || this.boot?.nodeId;
      const remoteBinding = this.remoteChannels.get(nodeId);
      const info = await this.stageBlobRaw({
        blobId,
        mediaType,
        bytesB64,
        expiresAtMs: Date.now() + ttlSeconds * 1000,
        channel: remoteBinding ? remoteBinding.channelObj.channel : undefined,
      });
      this.stagedBlobs.push({ nodeId, ...info });
      return info;
    });
    await this.page.exposeBinding("ownerBlobRead", async ({ frame }, nodeId, blobId, range) => {
      if (frame !== this.page.mainFrame() || new globalThis.URL(frame.url()).origin !== "http://127.0.0.1:4186") throw Error("origin");
      const remoteBinding = this.remoteChannels.get(nodeId);
      if (!remoteBinding && this.boot?.nodeId && nodeId !== this.boot.nodeId) {
        return { status: 404 };
      }
      const res = await this.readBlob(blobId, range, remoteBinding ? remoteBinding.channelObj.channel : undefined);
      const byteLen = res.bytesB64 ? Buffer.from(res.bytesB64, "base64").length : 0;
      this.blobReads.push({ nodeId, blobId, range, status: res.status, byteLen, contentRange: res.contentRange ?? null });
      return res;
    });
    await this.page.exposeBinding("ownerIPC",async ({frame},cmd,body,visible,nodeId,connectionGeneration)=>{
      if (frame !== this.page.mainFrame() || new globalThis.URL(frame.url()).origin !== "http://127.0.0.1:4186") throw Error("origin");
      if(cmd==="desktop_remote_nodes_list") return this.remoteNodes;
      if(cmd==="desktop_bootstrap_state") return this.boot;
      if(cmd==="desktop_reconnect_host") return this.connect();
      if(cmd==="desktop_remote_send_frame") {
        this.remoteCalls.push({nodeId,connectionGeneration,body});
        const remoteBinding = this.remoteChannels.get(nodeId);
        if (remoteBinding && remoteBinding.connectionGeneration === connectionGeneration) {
          remoteBinding.channelObj.send(body);
          return;
        }
        if (!this.remoteResponder) throw Error("缺少远程测试响应器");
        return this.remoteResponder(body,nodeId,connectionGeneration);
      }
      if(cmd!=="desktop_send_frame") throw Error("意外调用 "+cmd);
      if(body.type==="command") {
        this.calls.push({requestId:body.requestId,...body.command});
        if (body.command.action==="session_prompt" && this.pause) this.child.stdin.write("pause\n");
      }
      if(body.type==="subscribe" && body.target.kind==="cursor_stream") {
        this.appliedAtSubscribe.push(visible);
        this.subscribeFrames.push(body);
        this.subscriptions++;
        this.events.push(body);
        if (this.holdSubscription?.(body)) return;
      }
      if(body.command?.action==="history_detail" && this.defer?.(body.command.payload)){
        this.delayed.push(body);
      } else this.forward(body);
    });
    await this.page.route("**/*",route=>new globalThis.URL(route.request().url()).origin==="http://127.0.0.1:4186"?
      route.continue():route.abort());
    await this.page.addInitScript(installDesktop);
  }
  async seed(prompt) {
    const {workspace,gate}=await this.start;
    this.workspace=workspace;
    this.gate=gate;
    await this.connect();
    const {sessionId,generation}=await this.command("session_create",{workspacePath:workspace,harnessId:"codex",title:"browser"});
    this.session=sessionId;
    this.generation=generation;
    await this.command("session_prompt",{sessionId,text:prompt,attachmentBlobIds:[]});
    await expect.poll(()=>this.driver()).toEqual([digest(prompt)]);
    if (prompt==="browser-transcript-stream" || prompt==="browser-combo-stream") {
      await expect.poll(()=>existsSync(join(gate,"ready-0"))).toBe(true);
      await expect.poll(async()=> {
        const result=await this.command("session_subagents_list",{sessionId,generation});
        this.sub = result.subagents[0]?.subagentSessionId;
        return this.sub;
      }).toBeTruthy();
      await expect.poll(async()=> {
        await this.flush();
        return Promise.all([null,this.sub].map(async subagentSessionId=>{
          const history=await this.command("session_history_page",{sessionId,generation,subagentSessionId,direction:"backward_from_latest",turnsPerPage:10});
          return history.items.some(i=>i.details?.[0]?.rawBytes===2097151);
        }));
      },{timeout:15000}).toEqual([true,true]);
    } else {
      await expect.poll(async()=> (await this.command("session_list",{includeArchived:false})).sessions[0]?.isRunning).toBe(false);
      await this.flush();
    }
    await this.wait("disconnected","disconnect");
    await this.connect();
    await this.installPageBindings();
    await this.page.goto("/");
    expect(await this.page.evaluate(()=>"__AURIGA_PREVIEW__" in globalThis || "__aurigaMockHost" in globalThis)).toBe(false);
    await this.openSession();
    if (!this.sub) {
      await this.page.getByRole("button",{name:"工作区详情",exact:true}).click();
      await this.page.getByRole("button",{name:"跟随",exact:true}).click();
      await this.page.keyboard.press("Escape");
    }
    await expect.poll(()=>this.subscriptions).toBe(1);
  }
  async openCold({ createSession = true, title = "cold-browser", harnessId = "codex", expectZeroDriver = false, expectMaxDriverPids = null, expectZeroDriverCalls = false } = {}) {
    const { workspace, gate } = await this.start;
    this.workspace = workspace;
    this.gate = gate;
    this.expectZeroDriver = expectZeroDriver;
    this.expectMaxDriverPids = expectMaxDriverPids;
    this.expectZeroDriverCalls = expectZeroDriverCalls;
    await this.connect();
    if (createSession) {
      const { sessionId, generation } = await this.command("session_create", {
        workspacePath: workspace, harnessId, title,
      });
      this.session = sessionId;
      this.generation = generation;
      await this.flush();
    }
    await this.wait("disconnected", "disconnect");
    await this.connect();
    await this.installPageBindings();
    await this.page.goto("/");
    expect(await this.page.evaluate(() => "__AURIGA_PREVIEW__" in globalThis || "__aurigaMockHost" in globalThis)).toBe(false);
    return { workspace, gate };
  }
  async openSession(title = "browser") {
    await this.page.getByRole("button",{name:title,exact:true}).click();
    await expect(this.page.getByLabel("消息时间线",{exact:true})).toBeVisible();
  }
  forward(body){this.child.stdin.write(JSON.stringify(body)+"\n");}
  async reconnect() {
    await this.wait("disconnected","disconnect");
    await this.serial;
    await this.emit("host-disconnected",{reason:"test offline"});
    if(this.sub){
      this.waitTwoMiBOnReconnect = true;
      this.signal("go-0");
      await expect.poll(()=>existsSync(join(this.gate,"ready-1"))).toBe(true);
    }
    try {
      await this.page.getByRole("button",{name:"重新连接宿主",exact:true}).click();
      await expect.poll(()=>this.subscriptions).toBe(2);
      await this.openSession();
      expect(this.welcomes).toBe(3);
    } finally {
      this.waitTwoMiBOnReconnect = false;
    }
  }
  async flush(){expect((await this.wait("flushed","flush")).flushed).toBe(true);}
  driverPids() {
    const path = this.gate ? join(this.gate, "drivers") : "";
    return path && existsSync(path) ? readFileSync(path, "utf8").trim().split(/\s+/).filter(Boolean).map(Number) : [];
  }
  driver(){
    const path=join(this.gate,"calls");
    return existsSync(path) ? readFileSync(path,"utf8").trim().split(/\r?\n/).filter(Boolean) : [];
  }
  writes(){return this.calls.filter(c=>["session_revert","session_prompt"].includes(c.action));}
  signal(name){writeFileSync(join(this.gate,name),"");}
  async emit(name,payload){
    const count=await this.page.evaluate(event=>globalThis.hostEvent(event),{event:"auriga://"+name,payload});
    if (!count) throw Error("未交付 "+name);
  }
  async onFrame(frame) {
    if(frame.subscriptionId?.startsWith("probe-")){
      this.control.push(frame);
      return;
    }
    if (frame.type === "stream_delta" && this.holdDelta?.(frame)) return;
    if(frame.state?.topic==="sessions_summary") this.summaries.push(frame.state.snapshot);
    const response=frame.outcome?.response;
    if(this.holdRecovery && response?.data?.recoveryId){
      this.oldPage=frame;
      return;
    }
    if(["session_prompt","session_revert"].includes(response?.action) ||
        ["stream_lagged","subscription_closed","stream_delta"].includes(frame.type) ||
        response?.data?.recoveryId || frame.outcome?.status==="err") this.events.push(frame);
    if(response?.data?.recoveryId) this.historyAttempts=this.attempts.slice();
    if(response?.action==="session_history_page") {
      this.pages.push(response.data);
      if (this.holdHistoryPage?.(frame)) {
        this.heldHistoryPages.push(frame);
        return;
      }
    }
    const req=frame.requestId && this.calls.find(c=>c.requestId===frame.requestId);
    if(req?.action==="history_detail"){
      const data=response?.data;
      const read={...req.payload,size:data?Buffer.from(data.dataBase64,"base64").length:0,next:data?.nextOffset??null};
      this.reads.push(read);
      if(this.hold?.(read)){
        this.held.push(frame);
        return;
      }
    }
    await this.emit("server-frame",frame);
  }
  async releaseHistoryPage(index = 0, fault) {
    const [frame] = this.heldHistoryPages.splice(index, 1);
    expect(frame).toBeTruthy();
    if (fault) {
      frame.outcome = { status: "err", category: fault.category, message: fault.message };
    }
    await this.emit("server-frame", frame);
    await this.page.evaluate(() => new Promise(done => globalThis.requestAnimationFrame(() => globalThis.requestAnimationFrame(done))));
  }
  async release(index=0, fault) {
    const [frame]=this.held.splice(index,1);
    expect(frame?.outcome.status).toBe(fault==="stale"?"err":"ok");
    // 仅负例在真实响应返回后注入延迟或破坏，绝不合成成功响应。
    if(fault==="error") frame.outcome={status:"err",category:"internal_unavailable",message:"test fault"};
    else if(typeof fault==='function') fault(frame.outcome.response.data);
    await this.emit("server-frame",frame);
    this.delivered++;
    await this.page.evaluate(()=>new Promise(done=>globalThis.requestAnimationFrame(()=>globalThis.requestAnimationFrame(done))));
  }
  async finish() {
    try {
      if (this.gate && existsSync(this.gate)) {this.signal("during"); this.signal("after"); for (const i of [0,1,2,3,4]) this.signal("go-"+i); }
      const pids = this.driverPids();
      if (this.child.exitCode===null) this.child.stdin.end("disconnect\nstop\n");
      const result=await Promise.race([this.closed,delay(15000,null,{ref:false})]);
      if(!result){this.child.kill();await this.closed;throw Error("宿主退出超时");}
      expect(result[0]).toBe(0);
      if(this.gate) expect(dirname(dirname(this.gate)).toLowerCase()).toBe(this.home.toLowerCase());
      if(this.expectZeroDriver) expect(pids.length).toBe(0);
      else if(this.expectMaxDriverPids !== null) {
        expect(pids.length).toBeLessThanOrEqual(this.expectMaxDriverPids);
        if (this.expectZeroDriverCalls) expect(this.driver()).toEqual([]);
      }
      else if(this.session) expect(pids.length).toBeGreaterThan(0);
      for(const pid of pids) {
        expect(Number.isSafeInteger(pid) && pid>0).toBe(true);
        expect(()=>process.kill(pid,0)).toThrow(/ESRCH/);
      }
      if(this.failure) throw this.failure;
    } finally {
      rmSync(this.home,{recursive:true,force:true,maxRetries:4});
      expect(existsSync(this.home)).toBe(false);
    }
  }
}
export const test=base.extend({
  host:async({page},use)=>{
    const host=new Host(page);
    try{await use(host);}finally{await host.finish();}
  },
});
