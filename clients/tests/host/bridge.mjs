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
  Object.assign(globalThis, {
    isTauri: true,
    __TAURI_EVENT_PLUGIN_INTERNALS__: { unregisterListener: forget },
    __TAURI_INTERNALS__: {
      metadata: { currentWindow: { label:"main" }, currentWebview: { label:"main" } },
      transformCallback: fn => { callbacks.set(++id, fn); return id; },
      invoke: async (command, args) => {
        if (command === "plugin:event|listen") {
          topics.set(args.handler, args.event);
          return args.handler;
        }
        if (command === "plugin:event|unlisten") return forget(args.event,args.eventId);
        if (command === "plugin:window|is_maximized") return false;
        if (command === "desktop_probe_remote_connections") return;
        const frame=args?.frame;
        // 记录生产工作台发起续订的同步时刻，禁止用续订后的重放结果代替已应用证据。
        const visible=frame?.target?.kind==="cursor_stream"
          ? [...globalThis.document.querySelectorAll('[aria-label="消息时间线"] article')]
            .some(el=>el.getClientRects().length > 0 && el.textContent.includes("marker-during")) : false;
        return globalThis.ownerIPC(command,frame,visible);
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

class Host {
  calls = [];
  reads = [];
  events = [];
  attempts = [];
  candidates = [];
  waiting = 0;
  appliedAtSubscribe = [];
  summaries = [];
  control = [];
  pages = [];
  held = [];
  delayed = [];
  delivered = 0;
  subscriptions = 0;
  welcomes = 0;
  seq = 0;
  serial = Promise.resolve();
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
      const key = msg.workspace ? "workspace" : msg.frame?.requestId ?? Object.keys(msg)[0];
      const callback = this.pending.get(key);
      if (callback) {
        this.pending.delete(key);
        callback(msg);
      } else if (msg.frame) {
        this.serial = this.serial.then(()=>this.onFrame(msg.frame)).catch(e=>{ this.failure = e; });
      }
    });
  }
  wait(key, line) {
    return new Promise((resolve,reject)=>{
      const timer = globalThis.setTimeout(()=>reject(Error("宿主超时 "+key)),15000);
      this.pending.set(key, msg=>{ globalThis.clearTimeout(timer); resolve(msg); });
      if (line) this.child.stdin.write(line+"\n");
    });
  }
  async connect() {
    const {welcome} = await this.wait("welcome","connect");
    expect(welcome.grantedScope).toBe("local_owner");
    if (this.boot) expect(welcome.nodeId).toBe(this.boot.nodeId);
    this.welcomes++;
    if (this.welcomes===3 && this.sub) {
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
  async command(action,payload) {
    const requestId="fixture-"+(++this.seq);
    const {frame} = await this.wait(requestId,JSON.stringify({type:"command",requestId,command:{action,payload}}));
    if (frame.outcome.status!=="ok") throw Error(action+" "+frame.outcome.category);
    return frame.outcome.response.data;
  }
  async seed(prompt) {
    const {workspace,gate}=await this.start;
    this.gate=gate;
    await this.connect();
    const {sessionId,generation}=await this.command("session_create",{workspacePath:workspace,harnessId:"codex",title:"browser"});
    this.session=sessionId;
    this.generation=generation;
    await this.command("session_prompt",{sessionId,text:prompt,attachmentBlobIds:[]});
    await expect.poll(()=>this.driver()).toEqual([digest(prompt)]);
    if (prompt==="browser-transcript-stream") {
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
    await this.page.exposeBinding("ownerIPC",({frame},cmd,body,visible)=>{
      if (frame !== this.page.mainFrame() || new globalThis.URL(frame.url()).origin !== "http://127.0.0.1:4186") throw Error("origin");
      if(cmd==="desktop_remote_nodes_list") return [];
      if(cmd==="desktop_bootstrap_state") return this.boot;
      if(cmd==="desktop_reconnect_host") return this.connect();
      if(cmd!=="desktop_send_frame") throw Error("意外调用 "+cmd);
      if(body.type==="command") {
        this.calls.push({requestId:body.requestId,...body.command});
        if (body.command.action==="session_prompt" && this.pause) this.child.stdin.write("pause\n");
      }
      if(body.type==="subscribe" && body.target.kind==="cursor_stream") {
        this.appliedAtSubscribe.push(visible);
        this.subscriptions++;
        this.events.push(body);
      }
      if(body.command?.action==="history_detail" && this.defer?.(body.command.payload)){
        this.delayed.push(body);
      } else this.forward(body);
    });
    await this.page.route("**/*",route=>new globalThis.URL(route.request().url()).origin==="http://127.0.0.1:4186"?
      route.continue():route.abort());
    await this.page.addInitScript(installDesktop);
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
  async openSession() {
    await this.page.getByRole("button",{name:"browser",exact:true}).click();
    await expect(this.page.getByLabel("消息时间线",{exact:true})).toBeVisible();
  }
  forward(body){this.child.stdin.write(JSON.stringify(body)+"\n");}
  async reconnect() {
    await this.wait("disconnected","disconnect");
    await this.serial;
    await this.emit("host-disconnected",{reason:"test offline"});
    if(this.sub){
      this.signal("go-0");
      await expect.poll(()=>existsSync(join(this.gate,"ready-1"))).toBe(true);
    }
    await this.page.getByRole("button",{name:"重新连接宿主",exact:true}).click();
    await expect.poll(()=>this.subscriptions).toBe(2);
    await this.openSession();
    expect(this.welcomes).toBe(3);
  }
  async flush(){expect((await this.wait("flushed","flush")).flushed).toBe(true);}
  driver(){
    const path=join(this.gate,"calls");
    return existsSync(path) ? readFileSync(path,"utf8").trim().split(/\r?\n/) : [];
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
    if(response?.action==="session_history_page") this.pages.push(response.data);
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
      const pids=this.gate && existsSync(join(this.gate,"drivers"))
        ? readFileSync(join(this.gate,"drivers"),"utf8").trim().split(/\s+/).map(Number):[];
      if (this.child.exitCode===null) this.child.stdin.end("disconnect\nstop\n");
      const result=await Promise.race([this.closed,delay(15000,null,{ref:false})]);
      if(!result){this.child.kill();await this.closed;throw Error("宿主退出超时");}
      expect(result[0]).toBe(0);
      if(this.gate) expect(dirname(dirname(this.gate)).toLowerCase()).toBe(this.home.toLowerCase());
      if(this.session) expect(pids.length).toBeGreaterThan(0);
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
