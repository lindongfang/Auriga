import { expect,it } from "vitest";
import {
  MAX_CONTROL_FRAME_BYTES, MultiNodeSessionStore, PROTOCOL_VERSION, type TimelineDelta, type SessionPromptParams,
} from "@auriga/contract-client";
import { createMockWorkbenchTransport } from "../../apps/desktop-workbench/src/workbench/mock-transport.js";
import { bindMessageEdit, type EditTarget } from "../../apps/desktop-workbench/src/workbench/message-edit.js";
import { originalInput,setupEdit,changes,faults,frameBytes,sample,identical,type Fault } from "../edit-fixture.js";

async function setup(fault: Fault="none",hold=false,short=false, refresh: () => Promise<boolean> = async()=>true) {
  const {host,transport}=createMockWorkbenchTransport();
  await transport.handshake({
    protocolVersion:PROTOCOL_VERSION,productVersion:"0.1.0",clientKind:"local_workbench",
    features:["cursor_stream","sessions_summary"],
  });
  const sessionId="sess-gpu-1";
  const nodeId="auriga-preview";
  const controls=setupEdit({host,fault,hold});
  const store=new MultiNodeSessionStore();
  const page=await transport.sendCommand("page","session_history_page",{sessionId});
  const state=store.applyHistoryPage(nodeId,page);
  const target:EditTarget={sessionId,nodeId,generation:state.generation!,load:1,items:state.mainItems,transport};
  let current=target;
  const stop=transport.subscribeStream<TimelineDelta>(sessionId,{
    onFrame:frame=>{current={...current,items:store.applyStreamDelta(nodeId,frame).mainItems};},
    onReset:generation=>{current={...current,generation};},
  });
  const unsent:string[]=[];
  let seq=100;
  const edit=bindMessageEdit(state.mainItems[short?1:0]!,{
    target:()=>current,requestId:()=>"wb-"+(++seq),effort:()=>null,
    refresh,unsent:text=>unsent.push(text),expired:()=>{},
  });
  const calls=()=>host.getCommandCalls().filter(c=>["session_revert","session_prompt"].includes(c.action));
  return {controls,edit,calls,stop,unsent,change:(patch:Partial<EditTarget>)=>{current={...current,...patch};}};
}

it("TSREF-009 首尾挂起，取消与确认按原始字节",async()=>{
  for (const confirm of [false,true]) {
    const {controls,edit,calls,stop}=await setup("none",true);
    let filled=false;
    const reading=edit.read().then(text=>{filled=true;return text;});
    for (const offset of [0,131072]) {
      await expect.poll(()=>controls.stats().held).toBe(true);
      expect(controls.stats().requests.at(-1)?.offset).toBe(offset);
      expect(filled).toBe(false);
      expect(calls()).toEqual([]);
      controls.release(false,offset!==0);
    }
    const original=await reading;
    expect(identical(original,originalInput())).toBe(true);
    expect(controls.stats().requests).toEqual([0,65536,131072].map(offset=>({
      sessionId:"sess-gpu-1",generation:"gen-edit",subagentSessionId:null,
      field:"message",revision:"25-25-0",itemKey:"preview-user",offset,
    })));
    const edited=original.replace("原文中段","新正文");
    expect(calls()).toEqual([]);
    if (confirm) {
      await edit.confirm(edited);
      expect(calls().map(c=>[c.nodeId,c.action])).toEqual([
        ["auriga-preview","session_revert"],["auriga-preview","session_prompt"],
      ]);
      expect(calls()[0]?.payload).toEqual({sessionId:"sess-gpu-1",beforeTurnIndex:1});
      expect(identical((calls()[1]?.payload as SessionPromptParams).text,edited)).toBe(true);
    } else {
      edit.close(false);
      await expect(edit.confirm(edited)).rejects.toThrow();
      expect(calls()).toEqual([]);
    }
    stop();
  }
});

for(const fault of faults) it("TSREF-009 读取失败 "+fault,async()=>{
  const {edit,calls,stop,controls}=await setup(fault);
  if (fault==="oversize") expect(controls.stats().sourceBytes).toBeGreaterThan(MAX_CONTROL_FRAME_BYTES);
  await expect(edit.read()).rejects.toThrow(/未回退/);
  await expect(edit.confirm("preview")).rejects.toThrow();
  expect(calls()).toEqual([]);
  stop();
});

for(const kind of changes) it("TSREF-009 复核身份 "+kind,async()=>{
  for (const timing of ["success","error","confirm"]) {
    const {edit,calls,stop,controls,change}=await setup("none",timing!=="confirm");
    const pending=edit.read();
    if(timing==="confirm") expect(identical(await pending,originalInput())).toBe(true);
    else await expect.poll(()=>controls.stats().held).toBe(true);
    if (kind==="node") change({nodeId:"other"});
    else if (kind==="session") {
      change({sessionId:"other",load:2});
      change({sessionId:"sess-gpu-1",load:3});
    } else controls.replace(kind);
    await Promise.resolve();
    if (timing!=="confirm") {
      controls.release(timing==="error");
      await expect(pending).rejects.toThrow();
      expect(controls.stats().deliveries).toEqual([timing==="error"]);
    }
    await expect(edit.confirm("mutated")).rejects.toThrow();
    expect(calls()).toEqual([]);
    stop();
  }
});

it("TSREF-009 短消息与回退失败",async()=>{
  for(const fault of ["none","revert"] as const) {
    const {controls,edit,calls,stop}=await setup(fault,false,true);
    expect(await edit.read()).toBe("short user");
    expect(controls.stats().requests).toEqual([]);
    const submission=edit.confirm("  unchanged  ");
    if(fault==="revert") {
      await expect(submission).rejects.toThrow();
      expect(calls().map(c=>c.action)).toEqual(["session_revert"]);
    } else {
      await submission;
      expect(calls()[0]?.payload).toMatchObject({beforeTurnIndex:2});
      expect(calls()[1]?.payload).toMatchObject({text:"  unchanged  "});
    }
    stop();
  }
});

it("TSREF-009 验证真实请求 UTF-8 JSON 边界及转义",async()=>{
  const id="wb-105";
  for (const text of [-1,0,1].map(d=>sample(id,MAX_CONTROL_FRAME_BYTES+d))
    .concat(["中".repeat(90000),"🌕".repeat(66000),'"'.repeat(132000),"\\".repeat(132000)])) {
    const {edit,calls,stop}=await setup();
    await edit.read();
    expect(text.length).toBeLessThan(MAX_CONTROL_FRAME_BYTES);
    const bytes=frameBytes(text,id);
    if(bytes<=MAX_CONTROL_FRAME_BYTES) {
      await edit.confirm(text);
      expect(calls()[1]?.requestId).toBe(id);
      expect(calls()[1]?.payload).toEqual({sessionId:"sess-gpu-1",text,attachmentBlobIds:[]});
    } else {
      await expect(edit.confirm(text)).rejects.toThrow(/超出/);
      expect(calls()).toEqual([]);
    }
    stop();
  }
});
it("DTL-02 刷新返回失败或抛出时保留未发稿", async()=>{
  for (const refresh of [async()=>false, async()=>{throw Error("refresh");}]) {
    const t=await setup("none",false,false,refresh);
    await t.edit.read();
    await expect(t.edit.confirm("  unsent  ")).rejects.toThrow();
    expect(t.calls().map(c=>c.action)).toEqual(["session_revert"]);
    expect(t.unsent).toEqual(["  unsent  "]);
    t.stop();
  }
});
