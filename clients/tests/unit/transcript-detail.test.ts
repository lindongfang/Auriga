import { expect, it } from "vitest";
import { MultiNodeSessionStore, PROTOCOL_VERSION, type TimelineDelta } from "@auriga/contract-client";
import { createMockWorkbenchTransport } from "../../apps/desktop-workbench/src/workbench/mock-transport.js";
import { DetailReader, type DetailView } from "../../apps/desktop-workbench/src/components/timeline/detail-reader.js";
import { install, original, verifyBody, verifyReads, type Scope } from "../transcript-fixture.js";

const node = "auriga-preview";
const sessionId = "sess-alpha";
async function reconnect(scope: Scope) {
  const {transport: old,host} = createMockWorkbenchTransport();
  const hello = {
    protocolVersion: PROTOCOL_VERSION, productVersion: "0.1.0",
    clientKind: "local_workbench" as const, features: ["cursor_stream", "sessions_summary"],
  };
  await old.handshake(hello);
  old.subscribeStream<TimelineDelta>(sessionId,{onFrame:()=>{throw Error("obsolete stream");}});
  const subagentSessionId = scope === "child" ? "sub-sec-1" : null;
  await old.sendCommand("before","session_history_page",{sessionId,subagentSessionId});
  host.triggerHostDisconnect("offline");
  expect(old.connectionState).toBe("disconnected");
  const driver = install(host);
  const transport = host.createTransport();
  await transport.handshake(hello);
  const store = new MultiNodeSessionStore();
  for (const subagentSessionId of [null,"sub-sec-1"]) {
    store.applyHistoryPage(node,await transport.sendCommand("page-"+subagentSessionId,
      "session_history_page",{sessionId,subagentSessionId}));
  }
  const current = (key = "long-") => {
    const tl = store.get(node,sessionId)!;
    const items = subagentSessionId ? tl.subagentTimelines[subagentSessionId]!.items : tl.mainItems;
    return items.find(item=>item.itemKey === key+scope)!;
  };
  let reader: DetailReader | undefined;
  let view: DetailView | undefined;
  let revision: string | undefined;
  let seq = 0;
  const sync = () => {
    const item = current();
    const ref = item.details?.[0];
    if (ref?.revision === revision) return;
    reader?.dispose();
    reader = undefined;
    revision = ref?.revision;
    view = undefined;
    if (!ref) return;
    reader = new DetailReader(ref.status,offset=>transport.sendCommand("read-"+(++seq),"history_detail",{
      sessionId,subagentSessionId,generation:store.get(node,sessionId)!.generation!,
      itemKey:item.itemKey,field:ref.field,revision:ref.revision,offset,
    }),next=>{view=next;});
    view=reader.view;
  };
  sync();
  const generation = store.get(node,sessionId)!.generation!;
  const stop = transport.subscribeStream<TimelineDelta>(sessionId,{
    resumeCursor:{generation,lastEventSeq:204},
    onFrame:frame=>{store.applyStreamDelta(node,frame);sync();},
  });
  await Promise.resolve();
  expect(host.getFrameTrace().filter(f=>f==="subscribe:cursor_stream:"+sessionId)).toHaveLength(2);
  expect(driver.stats().calls).toHaveLength(0);
  const check = (rev:string) => {
    expect(current()).toMatchObject({
      itemKey:"long-"+scope,anchorSeq:scope==="main"?201:202,subagentSessionId,
      lastItemEventSeq:Number(rev.split("-")[1]), isComplete:false, text:original(scope).slice(0,4096),
    });
    expect(current().details?.[0]).toMatchObject({field:"message",revision:rev,status:"available"});
    expect(view).toMatchObject({nextOffset:0,count:0,segments:[],busy:false,failed:false});
  };
  check(scope==="main"?"201-201-0":"202-202-0");
  const release = async (waiting:Promise<void>,fail:boolean) => {
    const before = {item:current(),view,revision};
    const deliveries = driver.stats().delivered.length;
    driver.release(fail);
    await waiting;
    expect(driver.stats().delivered).toHaveLength(deliveries+1);
    expect(driver.stats().delivered.at(-1)).toBe(fail?"error":"success");
    expect({item:current(),view,revision}).toEqual(before);
  };
  const complete = async (expected:string, retries = 0) => {
    await reader!.expand();
    expect(view).toMatchObject({expanded:true,status:"complete",nextOffset:null});
    const calls = driver.stats().calls.filter(c=>c.revision===revision).slice(retries);
    const end = calls.findIndex(c=>c.next===null)+1;
    verifyReads({...driver.stats(),calls:calls.slice(0,end)},scope,revision!,expected);
    expect(calls.length).toBeGreaterThan(end);
    const parts:string[]=[];
    for (let i=0;i<reader!.view.count;i++) {
      await reader!.load(i,"forward");
      expect(reader!.view.segments.length).toBeLessThanOrEqual(2);
      parts.push(reader!.view.segments.at(-1)!.body);
    }
    verifyBody(parts.join(""),expected,scope);
    expect(host.getCommandCalls().filter(c=>c.action==="history_detail").every(c=>c.nodeId===node)).toBe(true);
  };
  return {driver,current,check,release,complete,stop,reader:()=>reader!,view:()=>view};
}

for (const scope of ["main","child"] as const) {
  for (const fail of [true,false]) {
    it("TSREF-008 "+scope+" 旧响应迟到 "+String(fail),async()=>{
      const t=await reconnect(scope);
      let expected=original(scope);
      const delayed:Promise<void>[]=[];
      for (const n of [1,2,3]) {
        if (n<3) {
          await t.reader().load(0);
          expect(t.view()?.nextOffset).toBe(65536);
          t.driver.hold();
          delayed.push(t.reader().load(1));
          await Promise.resolve();
          expect(t.driver.stats().pending).toBe(n);
        }
        t.driver.emit(scope==="main"?"child":"main",n);
        const revision=t.driver.emit(scope,n);
        await Promise.resolve();
        t.check(revision);
        expected+="-"+scope+"-part-"+n;
      }
      await t.reader().load(0);
      t.driver.hold();
      const latest=t.reader().load(1);
      await Promise.resolve();
      expect(t.view()).toMatchObject({nextOffset:65536,busy:true});
      await t.release(delayed[0]!,fail);
      t.driver.resumeLatest();
      await latest;
      await t.complete(expected);
      await t.release(delayed[1]!,fail);
      t.stop();
    });
  }

  it("TSREF-008 "+scope+" 未追加的原修订", async () => {
    const t = await reconnect(scope);
    await t.complete(original(scope));
    t.stop();
  });

  it("TSREF-008 "+scope+" 重试、短消息、替换和取消",async()=>{
    const t=await reconnect(scope);
    t.driver.hold();
    const cancelled=t.reader().expand();
    await Promise.resolve();
    t.reader().cancel();
    await t.release(cancelled,false);
    t.driver.hold();
    const failed=t.reader().load(0);
    await Promise.resolve();
    t.driver.release(true);
    await failed;
    expect(t.view()).toMatchObject({failed:true,nextOffset:0});
    await t.reader().retry();
    await t.complete(original(scope),2);
    t.driver.emit(scope,1,"short");
    await Promise.resolve();
    expect(t.current("short-").text).toBe("short-"+scope+"-part-1");
    t.driver.emit(scope,2);
    await Promise.resolve();
    t.driver.hold();
    const replaced=t.reader().load(0);
    await Promise.resolve();
    t.driver.emit(scope,3,"replace");
    await Promise.resolve();
    expect(t.current().text).toBe("replacement");
    expect(t.current().details).toEqual([]);
    await t.release(replaced,false);
    t.stop();
  });
}

it("TSREF-008 完整展开拒绝不前进的偏移，保留已读段并可原位重试", async () => {
  const requests: number[] = [];
  const reader = new DetailReader("available", async offset => {
    requests.push(offset);
    if (offset === 0) return {status:"complete", dataBase64:btoa("one"),nextOffset:3};
    if (requests.length === 2) return {status:"complete", dataBase64:"",nextOffset:3};
    return {status:"complete", dataBase64:btoa("two")};
  }, () => {});
  await reader.expand();
  expect(reader.view).toMatchObject({failed:true,count:1,nextOffset:3,expanding:false});
  await reader.retry();
  expect(requests).toEqual([0,3,3]);
  expect(reader.view.segments.map(part => part.body).join("")).toBe("onetwo");
  expect(reader.view).toMatchObject({failed:false,count:2,expanded:true,status:"complete",nextOffset:null});
});
