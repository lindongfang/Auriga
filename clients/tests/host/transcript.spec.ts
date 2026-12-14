import { test, digest } from "./bridge.mjs";
import { expect } from "@playwright/test";
import { Buffer } from "node:buffer";
import { originalInput, identical } from "../edit-fixture.js";
import { original, verifyBody } from "../transcript-fixture.js";
import { MAX_CONTROL_FRAME_BYTES } from "@auriga/contract-client";

function verifyReadChain(host, item, revision, expected) {
  const reads=host.reads.filter(r=>r.itemKey===item.itemKey && r.revision===revision);
  let offset=0;
  for (const read of reads) {
    expect(read.sessionId).toBe(host.session);
    expect(read.generation).toBe(host.generation);
    expect(read.subagentSessionId??null).toBe(item.subagentSessionId??null);
    expect(read.field).toBe("message");
    expect(read.offset).toBe(offset);
    expect(read.size).toBeGreaterThan(0);
    expect(read.size).toBeLessThanOrEqual(65536);
    offset+=read.size;
    expect(read.next).toBe(offset===Buffer.byteLength(expected)?null:offset);
    if(read.next===null) break;
  }
  expect(offset).toBe(Buffer.byteLength(expected));
}
const drawer = page => page.getByTestId("raw-inspector-drawer");
const detail = page => drawer(page).getByTestId("history-detail");
const projection = async page => JSON.parse(await page.getByTestId("raw-inspector-json").innerText());

async function stream(page, host, scope) {
  await host.seed("browser-transcript-stream");
  const child=scope==="child";
  const button=page.getByTestId("subagent-toggle-"+host.sub);
  const modal=page.getByTestId("subagent-modal-timeline-"+host.sub);
  const expand=async()=>{
    if(!await modal.isVisible()) {
      const summary=button.locator("..").locator("summary");
      if (!await button.isVisible()) await summary.click();
      await button.click();
    }
    await expect(modal).toBeVisible();
    const more=page.getByTestId("subagent-modal-load-more");
    if(await more.isVisible()) await more.click();
  };
  if(child) {
    await expand();
    await expect.poll(()=>host.pages.find(p=>p.subagentSessionId===host.sub)?.items
      .some(item=>item.details?.[0]?.rawBytes===2097151)).toBe(true);
  }
  host.pages.length=0;
  await host.reconnect();
  if(child) await expand();
  const find=()=>host.pages.find(p=>(p.subagentSessionId??null)===(child?host.sub:null))
    ?.items.find(i=>i.kind==="assistant_message");
  await expect.poll(()=>find()?.details?.[0]?.rawBytes).toBe(2097152);
  const item=find();
  if(child) expect(host.pages.filter(p=>p.subagentSessionId===host.sub).length).toBe(1);
  expect(item.isComplete).toBe(false);
  expect(Buffer.byteLength(item.text)).toBeLessThanOrEqual(1024);
  expect(item.text.includes("middle-")).toBe(false);
  expect(host.reads.length).toBe(0);
  const row=page.getByTestId("timeline-item-"+item.itemKey);
  await expect(row).toContainText("正文预览");
  await row.click({button:"right"});
  await page.getByTestId("inspect-raw-"+item.itemKey).click();
  await expect(detail(page)).toHaveAttribute("data-revision",item.details[0].revision);
  return item;
}

async function late(page,host,fail){
  const snapshot=()=>drawer(page).evaluate(d=>d.outerHTML);
  const before=await snapshot();
  await host.release(0,fail?"stale":undefined);
  expect((await snapshot())===before).toBe(true);
}

async function complete(page,host,scope,item,revision,expected) {
  await detail(page).getByText("完整展开").click();
  await expect(detail(page)).toHaveAttribute("data-next-offset","end",{timeout:25000});
  await expect(detail(page)).toHaveAttribute("aria-busy","false");
  const actual=await visibleBody(detail(page));
  verifyBody(actual,expected,scope);
  verifyReadChain(host,item,revision,expected);
  await expect(detail(page).getByTestId("detail-status")).toHaveAttribute("data-status","complete");
}
for (const scope of ["main","child"] as const) {
  for (const fail of [false,true]) test("TSREF-008 "+scope+" 迟到"+(fail?"宿主拒绝":"成功"),async({page,host})=>{
    const item=await stream(page,host,scope);
    let expected=original(scope);
    let revision=item.details[0].revision;
    host.hold=r=>r.offset===65535;
    if(fail) host.defer=host.hold;
    async function pending(n) {
      await detail(page).getByText("读取详情").click();
      await expect(detail(page)).toHaveAttribute("data-next-offset","65535");
      await detail(page).getByText("加载下一段").click();
      await expect.poll(()=>host.delayed.length+host.held.length).toBe(n);
      await expect(detail(page)).toHaveAttribute("aria-busy","true");
    }
    for (const n of [1,2,3]) {
      if(n<3) await pending(n);
      host.signal("go-"+n);
      await expect(detail(page)).not.toHaveAttribute("data-revision",revision);
      const current=await projection(page);
      expect(current.itemKey).toBe(item.itemKey);
      expect(current.anchorSeq).toBe(item.stamp.anchorSeq);
      expect(current.text===item.text).toBe(true);
      expect(current.isComplete).toBe(false);
      expect(current.subagentSessionId??null).toBe(item.subagentSessionId??null);
      revision=[current.anchorSeq,current.lastItemEventSeq,0].join("-");
      await expect(detail(page)).toHaveAttribute("data-revision",revision);
      await expect(detail(page)).toHaveAttribute("data-next-offset","0");
      await expect(detail(page).getByText("读取详情")).toBeEnabled();
      expected+="-"+scope+"-part-"+n;
      await host.flush();
      if (fail && n<3) {
        // 只延迟上行；真实宿主在追加后校验旧修订并拒绝。
        host.forward(host.delayed.shift());
        await expect.poll(()=>host.held.length).toBe(n);
        expect(host.held[n-1].outcome.status).toBe("err");
      }
    }
    host.defer=undefined;
    await pending(3);
    await late(page,host,fail);
    host.hold=undefined;
    await host.release(1);
    await expect(detail(page)).toHaveAttribute("data-next-offset","131071");
    await complete(page,host,scope,item,revision,expected);
    await late(page,host,fail);
    expect(host.delivered).toBe(3);
    expect(host.held.length).toBe(0);
    expect(host.driver()).toEqual([digest("browser-transcript-stream")]);
  });
}
async function openEdit(page,host,text=originalInput()) {
  await host.seed(text);
  host.pages.length=0;
  await host.reconnect();
  const item=host.pages.at(-1).items.find(i=>i.kind==="user_prompt");
  const key=item.itemKey;
  const row=page.getByTestId("timeline-item-"+key);
  if(text.length>4096) {
    expect(item.details[0].rawBytes).toBe(Buffer.byteLength(text));
    expect(Buffer.byteLength(item.text)).toBeLessThanOrEqual(1024);
    expect(item.text.includes("原文中段")).toBe(false);
    await expect(row).toContainText("正文预览");
  }
  const area=page.getByTestId("message-edit-textarea-"+key);
  const start=()=>page.getByTestId("message-revert-"+key).click();
  const next=()=>page.getByTestId("message-edit-next-"+key).click();
  const confirm=()=>page.getByTestId("message-revert-confirm-btn-"+key).click();
  const change=value=>area.evaluate((el,v)=>{el.value=v;el.dispatchEvent(new Event("input",{bubbles:true}));},value);
  return {area,start,next,confirm,change,item,key,row};
}
async function sent(host,source,text) {
  await expect.poll(()=>host.writes().map(c=>c.action)).toEqual(["session_revert","session_prompt"]);
  const [revert,prompt]=host.writes();
  expect(revert.payload).toEqual({sessionId:host.session,beforeTurnIndex:0});
  expect(prompt.payload.sessionId).toBe(host.session);
  expect(identical(prompt.payload.text,text)).toBe(true);
  await expect.poll(()=>host.driver()).toEqual([digest(source),"revert",digest(text)]);
}

test("TSREF-009 编辑完成",async({page,host})=>{
  const source=originalInput();
  const {area,start,next,confirm,change,item,key}=await openEdit(page,host);
  host.hold=r=>r.offset===0||r.next===null;
  await start();
  for(const offset of [0,131070]){
    await expect.poll(()=>host.held.length).toBe(1);
    expect(host.reads.at(-1).offset).toBe(offset);
    await expect(area).toHaveCount(0);
    expect(host.writes().length).toBe(0);
    await host.release();
  }
  await expect(area).toBeVisible();
  expect(identical(await area.inputValue(),source)).toBe(true);
  verifyReadChain(host,item,item.details[0].revision,source);
  const text=source.replace("原文中段","新正文");
  await change(text);
  await next();
  const confirmation=page.getByTestId("message-revert-confirm-"+key);
  await expect(confirmation).toContainText("工作区磁盘文件保持不变");
  expect(host.writes().length).toBe(0);
  await confirmation.getByText("取消").click();
  expect(host.writes().length).toBe(0);
  host.hold=undefined;
  await start();
  expect(identical(await area.inputValue(),source)).toBe(true);
  await change(text);
  await next();
  expect(host.writes().length).toBe(0);
  await confirm();
  await sent(host,source,text);
});

for(const scope of ["main","child"] as const) {
  test("TSREF-008 "+scope+" 原修订重试",async({host,page})=>{
    const item=await stream(page,host,scope);
    host.hold=()=>true;
    await detail(page).getByText("完整展开").click();
    await expect.poll(()=>host.held.length).toBe(1);
    await detail(page).getByText("取消展开").click();
    await late(page,host,false);
    await detail(page).getByText("读取详情").click();
    await expect.poll(()=>host.held.length).toBe(1);
    await host.release(0,"error");
    await expect(detail(page)).toContainText("读取失败");
    expect(host.reads.map(r=>r.offset)).toEqual([0,0]);
    host.hold=undefined;
    host.reads.length=0;
    await detail(page).getByText("重试").click();
    await expect(detail(page)).toHaveAttribute("data-next-offset","65535");
    await complete(page,host,scope,item,item.details[0].revision,original(scope));
    host.signal("replace");
    host.signal("go-1");
    await expect(detail(page)).toHaveAttribute("data-next-offset","0");
    await expect(page.locator('[data-testid^="timeline-item-"]').filter({hasText:"short-"+scope+"-tail"}).last()).toBeVisible();
    await host.flush();
    host.hold=()=>true;
    await detail(page).getByText("读取详情").click();
    await expect.poll(()=>host.held.length).toBe(1);
    host.signal("go-2");
    await expect(detail(page)).toHaveCount(0);
    expect((await projection(page)).text==="replacement-"+scope).toBe(true);
    await late(page,host,false);
  });
}
test("TSREF-009 真实短消息",async({page,host})=>{
  const source="short message";
  const {area,start,next,confirm}=await openEdit(page,host,source);
  await start();
  expect(await area.inputValue()).toBe(source);
  expect(host.reads.length).toBe(0);
  await next();
  expect(host.writes().length).toBe(0);
  await confirm();
  await sent(host,source,source);
});
test("TSREF-009 驱动拒绝回退",async({page,host})=>{
  const {start,next,confirm}=await openEdit(page,host);
  host.signal("reject");
  await start();
  await next();
  await confirm();
  await expect(page.getByText(/回退被拒绝|回退结果未知/)).toBeVisible();
  expect(host.driver()).toEqual([digest(originalInput()),"revert"]);
  expect(host.writes().map(c=>c.action)).toEqual(["session_revert"]);
});
test("TSREF-009 已取回真实段后注入故障",async({page,host})=>{
  const {area,row,start}=await openEdit(page,host);
  for(const fault of ["error","missing","repeat","jump","partial","invalid","truncated"]){
    host.hold=r=>fault==="truncated"?r.next===null:r.offset===65534;
    await start();
    await expect.poll(()=>host.held.length).toBe(1);
    await host.release(0,fault==="error"?"error":data=>{
      if(fault==="missing") data.nextOffset=null;
      if(fault==="repeat") data.nextOffset=65534;
      if(fault==="jump") data.nextOffset++;
      if(fault==="partial") data.status="truncated";
      if(fault==="invalid" || fault==="truncated"){
        const bytes=Buffer.from(data.dataBase64,"base64");
        if(fault==="invalid") bytes[0]=255;
        else bytes[bytes.length-1]=240;
        data.dataBase64=bytes.toString("base64");
      }
    });
    await expect(row.getByRole("alert")).toContainText("未回退");
    await expect(area).toHaveCount(0);
    expect(host.writes().length).toBe(0);
  }
  expect(host.delivered).toBe(7);
  expect(host.driver()).toEqual([digest(originalInput())]);
});
function frameLength(sessionId,requestId,text) {
  return Buffer.byteLength(JSON.stringify({
    type:"command",requestId,command:{action:"session_prompt",payload:{sessionId,text,attachmentBlobIds:[]}},
  }));
}
test("TSREF-009 JSON 转义和多字节超限",async({page,host})=>{
  const {start,next,confirm,change}=await openEdit(page,host);
  await start();
  for(const text of ["中".repeat(90000),"🌕".repeat(66000),'"'.repeat(132000),"\\".repeat(132000)]) {
    expect(text.length).toBeLessThan(MAX_CONTROL_FRAME_BYTES);
    expect(frameLength(host.session,"wb-1",text)).toBeGreaterThan(MAX_CONTROL_FRAME_BYTES);
    await change(text);
    await next();
    await confirm();
    await expect(page.locator(".tl-error-note")).toContainText("超出");
    expect(host.writes().length).toBe(0);
  }
  expect(host.driver()).toEqual([digest(originalInput())]);
});
for(const [diff,mode] of [[-6,"recover"],[-1,"recover"],[0,"recover"],[1,"reject"],[0,"timeout"],[0,"gap"],[0,"disconnect"],[0,"generation"]] as const)
test("TSREF-009 TSREF-010 真实帧大小边界 "+diff+" "+mode,async({page,host})=>{
  const {area,start,next,confirm,change}=await openEdit(page,host);
  await start();
  await expect(area).toBeVisible();
  const id=host.calls.at(-1).requestId;
  const limit=MAX_CONTROL_FRAME_BYTES+diff;
  const prefix='中🌕"\\'.repeat(20000);
  const text=prefix+"x".repeat(limit-frameLength(host.session,id,prefix));
  host.pause=true;
  host.signal("staged");
  const ordered=mode==="recover" || mode==="disconnect" || mode==="generation";
  if(ordered) host.signal("ordered");
  expect(frameLength(host.session,id,text)).toBe(limit);
  await change(text);
  await next();
  await confirm();
  if(diff>0) {
    await expect(page.locator(".tl-error-note")).toContainText("超出");
    expect(host.writes().length).toBe(0);
    expect(host.driver()).toEqual([digest(originalInput())]);
  }else{
    await sent(host,originalInput(),text);
    expect(frameLength(host.session,host.writes()[1].requestId,text)).toBe(limit);
    await expect.poll(()=>host.attempts.length,{intervals:[20,40,50]}).toBeGreaterThanOrEqual(2);
    const lag=host.events.find(e=>e.type==="stream_lagged");
    expect(Boolean(lag)).toBe(true);
    const candidate=host.candidates.filter(c=>("turn "+c.key)===digest(lag.subscriptionId) &&
      c.seq===lag.notice.watermarkEventSeq);
    expect(candidate.map(c=>c.bytes)).toEqual([262344+diff]);
    const related=()=>host.events.filter(e=>e.subscriptionId===lag.subscriptionId);
    expect(related().map(e=>e.type)).toEqual(["subscribe","stream_lagged","subscription_closed"]);
    expect(related()[2].reason).toBe("lagged");
    expect(host.subscriptions).toBe(3);
    const requested=()=>host.calls.filter(c=>c.action==="session_history_page" && c.payload.targetSeq!=null);
    expect(requested().map(c=>c.payload.targetSeq)).toEqual([lag.notice.watermarkEventSeq]);
    expect(requested()[0].payload.recoveryAfterSeq).toBe(0);
    expect(host.events.some(e=>e.outcome?.response?.action==="session_prompt")).toBe(true);
    expect((await host.command("session_list",{includeArchived:false})).sessions[0].isRunning).toBe(true);
    expect(host.subscriptions).toBe(3);
    expect(host.waiting).toBeGreaterThan(0);
    expect(host.appliedAtSubscribe).toEqual([false,false,false]);
    if(ordered){
      host.forward({type:"subscribe",subscriptionId:"probe-during",target:{
        kind:"cursor_stream",streamId:host.session,
        resumeCursor:{generation:lag.notice.generation,lastEventSeq:lag.notice.watermarkEventSeq},
      }});
      await host.command("session_rename",{sessionId:host.session,title:"watch-side"});
      await expect.poll(()=>host.summaries.at(-1)?.some(s=>s.title==="watch-side")).toBe(true);
      expect(host.subscriptions).toBe(3);
    }
    host.signal("during");
    if(ordered){
      await expect.poll(()=>host.control.filter(f=>f.subscriptionId==="probe-during" && f.frame?.delta?.textDelta==="marker-during").length).toBe(1);
      expect(host.subscriptions).toBe(3);
    }
    expect(host.attempts[1]-host.attempts[0]).toBeGreaterThanOrEqual(15);
    if (mode==="timeout") {
      await expect(page.getByTestId("workbench-banner")).toContainText("等待历史提交超时",{timeout:7000});
      expect(host.attempts.length).toBeLessThanOrEqual(15);
      host.child.stdin.write("release\n");
    } else if(mode==="disconnect" || mode==="generation") {
      host.holdRecovery=true;
      host.child.stdin.write("release\n");
      await expect.poll(()=>Boolean(host.oldPage)).toBe(true);
      expect(host.oldPage.requestId).toBe(requested()[0].requestId);
      const held=host.oldPage.outcome.response.data;
      expect(held.items.filter(item=>item.text==="marker-during").length).toBe(1);
      expect(host.subscriptions).toBe(3);
      if(mode==="disconnect") {
        await host.wait("disconnected","disconnect");
        await host.emit("host-disconnected",{reason:"test offline"});
        await expect(page.getByTestId("composer-reconnect-btn")).toBeAttached();
      } else {
        // 单独的夹具命令推进代际，不计入工作台发起的编辑请求。
        host.signal("after");
        await expect.poll(async()=> (await host.command("session_list",{includeArchived:false})).sessions[0].isRunning).toBe(false);
        const change=await host.command("session_revert",{sessionId:host.session,beforeTurnIndex:0});
        await expect.poll(()=>host.summaries.at(-1)?.[0]?.generation).toBe(change.generation);
      }
      const markers=page.locator('[data-testid^="timeline-item-"]').filter({hasText:"marker-during"});
      await expect(markers).toHaveCount(0);
      await host.emit("server-frame",host.oldPage);
      if(mode==="generation") await expect(page.getByTestId("workbench-banner")).toContainText("旧订阅未恢复");
      await page.evaluate(()=>new Promise(r=>requestAnimationFrame(()=>requestAnimationFrame(r))));
      await expect(markers).toHaveCount(0);
      expect(host.subscriptions).toBe(3);
    } else {
      host.child.stdin.write(mode==="gap"?"gap\n":"release\n");
      if(mode==="gap") await expect(page.getByTestId("workbench-banner")).toContainText("缺口",{timeout:7000});
      else {
        await expect.poll(()=>host.subscriptions).toBe(4);
        const sub=host.events.filter(e=>e.type==="subscribe").at(-1);
        const recovery=host.pages.find(p=>p.recoveryId);
        expect(recovery.items.filter(i=>i.text==="marker-during").length).toBe(1);
        expect(host.appliedAtSubscribe).toEqual([false,false,false,true]);
        expect(sub.target.resumeCursor).toEqual({generation:lag.notice.generation,lastEventSeq:recovery.boundarySeq});
        expect(recovery.boundarySeq).toBeGreaterThanOrEqual(lag.notice.watermarkEventSeq);
        expect(host.events.findIndex(e=>e.outcome?.response?.data?.recoveryId)).toBeLessThan(host.events.indexOf(sub));
        await expect(page.getByText("marker-during",{exact:true})).toBeVisible();
      }
    }
    host.signal("after");
    if(mode==="recover"){
      await expect(page.getByText("marker-duringmarker-after",{exact:true})).toHaveCount(1);
      const item=host.pages.find(p=>p.recoveryId).items.find(i=>i.kind==="user_prompt");
      const key=item.itemKey;
      await page.getByTestId("message-revert-"+key).click();
      expect(identical(await page.getByTestId("message-edit-textarea-"+key).inputValue(),text)).toBe(true);
      verifyReadChain({...host,generation:lag.notice.generation},item,item.details[0].revision,text);
      const resumed=host.events.filter(e=>e.type==="subscribe").at(-1).subscriptionId;
      expect(host.events.filter(e=>e.type==="stream_delta" && e.subscriptionId===resumed)
        .map(e=>e.frame.delta.textDelta).filter(Boolean)).toEqual(["marker-after"]);
      expect(host.events.some(e=>e.frame?.delta?.textDelta==="marker-during")).toBe(false);
    } else {
      expect(host.subscriptions).toBe(3);
    }
    expect(requested().length).toBe(1);
    expect(host.welcomes).toBe(3);
    expect(host.writes().map(c=>c.action)).toEqual(["session_revert","session_prompt"]);
    expect(host.driver()).toEqual([digest(originalInput()),"revert",digest(text),...(mode==="generation"?["revert"]:[])]);
    console.log(JSON.stringify({mode,limit,candidateBytes:candidate[0].bytes,pending:host.waiting,appliedBeforeSubscribe:host.appliedAtSubscribe.at(-1),applied:requested()[0].payload.recoveryAfterSeq,target:lag.notice.watermarkEventSeq,
      attemptsMs:host.historyAttempts??host.attempts,subscriptions:host.subscriptions,detailReads:host.reads.length}));
  }
});

async function visibleBody(detail){
  return detail.getByTestId("detail-window").evaluate(async el => {
    const parts: string[] = [];
    for (let i = 0; i < 40; i++) {
      const visible = [...el.querySelectorAll<HTMLElement>("[data-segment]")];
      if (visible.length > 2 || visible.length === 0) throw Error("窗口段数异常");
      for (const segment of visible) {
        if (Number(segment.dataset.segment) === parts.length) parts.push(segment.textContent ?? "");
      }
      const count = Number(el.parentElement!.textContent!.match(/已读 (\d+) 段/)?.[1]);
      if (parts.length === count) break;
      el.scrollTop = el.scrollHeight;
      const last = visible.at(-1);
      for (let n = 0; n < 120 && last === el.lastElementChild; n++) {
        await new Promise(resolve => requestAnimationFrame(resolve));
      }
      if (last === el.lastElementChild) throw Error("滚动无进展 " + parts.length);
    }
    return parts.join("");
  });
}

// 用同一真实 Owner 通道做实时和真实旧游标回放，两个订阅 ID 转义后等长。
for (const size of [262143,262144,262145]) test("TSREF-010 下行实发与回放 "+size,async({host})=>{
  const {workspace,gate}=await host.start;
  host.gate=gate;
  await host.connect();
  const create=title=>host.command("session_create",{workspacePath:workspace,harnessId:"codex",title});
  const a=await create("a");
  const b=await create("b");
  host.session=a.sessionId;
  const subscribe=(id,root,lastEventSeq=0)=>host.forward({type:"subscribe",subscriptionId:id,
    target:{kind:"cursor_stream",streamId:root.sessionId,resumeCursor:{generation:root.generation,lastEventSeq}}});
  const send=async(root,text)=>{
    await host.command("session_prompt",{sessionId:root.sessionId,text,attachmentBlobIds:[]});
    await expect.poll(async()=> (await host.command("session_list",{includeArchived:false})).sessions
      .find(s=>s.sessionId===root.sessionId).isRunning).toBe(false);
  };
  const live='probe-live"';
  const replay='probe-copy"';
  const other="probe-side";
  const list=id=>host.control.filter(f=>f.subscriptionId===id);
  const user=id=>list(id).filter(f=>f.frame?.delta?.kind==="user_prompt");
  subscribe(live,a);
  subscribe(other,b);
  await send(a,"warm");
  await send(b,"side-before");
  await expect.poll(()=>user(live).length).toBe(1);
  const template=user(live)[0];
  const frameLength=f=>Buffer.byteLength(JSON.stringify(f));
  const prefix='中🌕"\\'.repeat(16000);
  const padding=size-frameLength(template)+4-Buffer.byteLength(JSON.stringify(prefix))+2;
  const text=prefix+"x".repeat(padding);
  const cursor=list(live).at(-1).frame.stamp.eventSeq;
  const before=list(live).length;
  await send(a,text);
  subscribe(replay,a,cursor);
  await send(b,"side-after");
  await expect.poll(()=>user(other).length).toBe(2);
  expect(user(other).map(f=>f.frame.delta.textDelta)).toEqual(["side-before","side-after"]);
  expect(list(other).every(f=>f.type==="stream_delta")).toBe(true);
  for(const id of [live,replay]){
    // 两个流独立泵送，旁路流完成并不代表回放帧已经抵达。
    const received=()=>list(id).slice(id===live?before:0);
    await expect.poll(()=>received().length).toBeGreaterThan(size<=MAX_CONTROL_FRAME_BYTES?0:1);
    expect(host.candidates.filter(c=>("turn "+c.key)===digest(id) && c.seq===cursor+1)
      .map(c=>c.bytes)).toEqual([size]);
    const current=received();
    if(size<=MAX_CONTROL_FRAME_BYTES){
      expect(current[0]?.type).toBe("stream_delta");
      expect(frameLength(current[0])).toBe(size);
      expect(identical(current[0].frame.delta.textDelta,text)).toBe(true);
    }else{
      expect(current.map(f=>f.type)).toEqual(["stream_lagged","subscription_closed"]);
      expect(current[0].notice).toEqual({generation:a.generation,watermarkEventSeq:cursor+1});
      expect(current[1].reason).toBe("lagged");
    }
  }
  expect(host.driver()).toEqual(["warm","side-before",text,"side-after"].map(digest));
});

test("TSREF-010 转义订阅标识按最大滞后通知准入",async({host})=>{
  const {workspace,gate}=await host.start;
  host.gate=gate;
  await host.connect();
  const root=await host.command("session_create",{workspacePath:workspace,harnessId:"codex",title:"budget"});
  host.session=root.sessionId;
  const length=value=>Buffer.byteLength(JSON.stringify(value));
  const notice=id=>({type:"stream_lagged",subscriptionId:id,
    notice:{generation:root.generation,watermarkEventSeq:Number.MAX_SAFE_INTEGER}});
  const prefix='probe-'+'"\\'.repeat(60000);
  const fits=prefix+"q".repeat(MAX_CONTROL_FRAME_BYTES-length(notice(prefix)));
  const tooLong=fits+"q";
  const frames=id=>host.control.filter(f=>f.subscriptionId===id);
  const subscribe=id=>({type:"subscribe",subscriptionId:id,
    target:{kind:"cursor_stream",streamId:host.session,resumeCursor:null}});
  expect(length(notice(fits))).toBe(MAX_CONTROL_FRAME_BYTES);
  expect(length(notice(tooLong))).toBe(MAX_CONTROL_FRAME_BYTES+1);
  expect(length(subscribe(tooLong))).toBeLessThanOrEqual(MAX_CONTROL_FRAME_BYTES);
  host.forward(subscribe("probe-other"));
  host.forward(subscribe(tooLong));
  host.forward(subscribe(fits));
  await host.command("session_prompt",{sessionId:host.session,text:"budget-control",attachmentBlobIds:[]});
  await expect.poll(()=>frames("probe-other").length).toBeGreaterThan(0);
  await expect.poll(()=>frames(fits).length).toBe(2);
  expect(frames(tooLong).map(f=>f.type)).toEqual(["subscription_rejected"]);
  expect(frames(tooLong)[0].category).toBe("invalid_request");
  expect(frames(fits).map(f=>f.type)).toEqual(["stream_lagged","subscription_closed"]);
  expect(frames(fits)[1].reason).toBe("lagged");
  const watch=id=>({type:"subscribe",subscriptionId:id,target:{kind:"watch",topic:"host_status"}});
  const max=prefix+"x".repeat(MAX_CONTROL_FRAME_BYTES-length(watch(prefix)));
  expect(length(watch(max))).toBe(MAX_CONTROL_FRAME_BYTES);
  host.forward(watch(max));
  await expect.poll(()=>frames(max).map(f=>f.type)).toEqual(["subscription_closed"]);
  expect(frames(max)[0].reason).toBe("stream_ended");
  expect(host.control.every(f=>length(f)<=MAX_CONTROL_FRAME_BYTES)).toBe(true);
  await expect.poll(async()=> (await host.command("session_list",{includeArchived:false})).sessions[0].isRunning).toBe(false);
  await host.command("session_prompt",{sessionId:host.session,text:"still-live",attachmentBlobIds:[]});
  await expect.poll(()=>frames("probe-other").filter(f=>f.frame?.delta?.kind==="user_prompt")
    .map(f=>f.frame.delta.textDelta)).toEqual(["budget-control","still-live"]);
});
