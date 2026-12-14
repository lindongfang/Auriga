import { boot, select, enter } from "../support/transcript-ui";
import { expect, test, type Page } from "@playwright/test";
import { originalInput,setupEdit,faults,changes,frameBytes,sample,identical,type Fault } from "../edit-fixture.js";

import { MAX_CONTROL_FRAME_BYTES, type SessionPromptParams } from "@auriga/contract-client";

const start = (page:Page,key="preview-user")=>page.getByTestId("message-revert-"+key).click();
const area = (page:Page,key="preview-user")=>page.getByTestId("message-edit-textarea-"+key);
const next = (page:Page,key="preview-user")=>page.getByTestId("message-edit-next-"+key).click();
const confirm = (page:Page,key="preview-user")=>page.getByTestId("message-revert-confirm-btn-"+key).click();
const calls = (page:Page)=>page.evaluate(()=>window.__aurigaMockHost!.getCommandCalls()
  .filter(c=>c.action==="session_revert" || c.action==="session_prompt"));
const stats = (page:Page)=>page.evaluate(()=>window.editFixture.stats());
const choose = async (page:Page,sessionId="sess-gpu-1",node="auriga-preview")=>{
  if (node !== "auriga-preview" || await page.getByRole("button",{ name:"远端多节点训练会话" }).isVisible()) {
    await page.getByRole("button",{name:"返回摘要"}).click();
    await enter(page,node==="auriga-preview"?"本机":"远端");
    if(node!=="auriga-preview"){
      await page.getByRole("button",{name:"远端多节点训练会话"}).click();
      return;
    }
  }
  await select(page, sessionId);
};
async function open(page:Page,fault:Fault="none",hold=false) {
  await boot(page);
  await page.evaluate(setupEdit,{fault,hold});
  await choose(page);
  await expect(page.getByTestId("timeline-item-preview-user")).toBeVisible();
}

async function input(page: Page,text:string,key="preview-user") {
  await area(page,key).evaluate((el:HTMLTextAreaElement,value:string)=>{
    el.value=value;
    el.dispatchEvent(new Event("input",{bubbles:true}));
  },text);
}
async function writes(page:Page,expected:string,turn=1) {
  await expect.poll(async()=> (await calls(page)).length).toBe(2);
  const [revert,prompt]=await calls(page);
  expect(revert).toMatchObject({nodeId:"auriga-preview",action:"session_revert",
    payload:{sessionId:"sess-gpu-1",beforeTurnIndex:turn}});
  expect(prompt?.action).toBe("session_prompt");
  expect(prompt?.nodeId).toBe("auriga-preview");
  expect((prompt!.payload as SessionPromptParams).sessionId).toBe("sess-gpu-1");
  expect(identical((prompt!.payload as SessionPromptParams).text,expected)).toBe(true);
  return new TextEncoder().encode(JSON.stringify({
    type:"command",requestId:prompt!.requestId,command:{action:prompt!.action,payload:prompt!.payload},
  })).length;
}

test("TSREF-009 完整读取后修改、取消、再次明确确认",async({page})=>{
  await open(page,"none",true);
  await expect(page.getByTestId("timeline-item-preview-user")).toContainText("正文预览");
  await start(page);
  for (const offset of [0,131072]) {
    await expect.poll(async()=> (await stats(page)).held).toBe(true);
    expect((await stats(page)).requests.at(-1)?.offset).toBe(offset);
    await expect(area(page)).toHaveCount(0);
    expect(await calls(page)).toEqual([]);
    await page.evaluate(last=>window.editFixture.release(false,last),offset!==0);
  }
  expect(identical(await area(page).inputValue(),originalInput())).toBe(true);
  const expected=originalInput().replace("原文中段","新正文");
  const log=await stats(page);
  expect(log.requests).toEqual([0,65536,131072].map(offset=>({
    sessionId:"sess-gpu-1",generation:"gen-edit",itemKey:"preview-user",field:"message",
    subagentSessionId:null,revision:"25-25-0",offset,
  })));
  await input(page,expected);
  await next(page);
  await expect(page.getByTestId("message-revert-confirm-preview-user")).toContainText("工作区磁盘文件保持不变");
  expect(await calls(page)).toEqual([]);
  await page.getByTestId("message-revert-confirm-preview-user").getByText("取消").click();
  expect(await calls(page)).toEqual([]);
  await start(page);
  expect(identical(await area(page).inputValue(),originalInput())).toBe(true);
  await input(page,expected);
  await next(page);
  await confirm(page);
  await writes(page,expected);
  expect(await page.evaluate(()=>window.__aurigaMockHost!.getCommandCalls().filter(c=>
    ["history_detail","session_revert","session_prompt"].includes(c.action))
    .map(c=>[c.nodeId,c.action]))).toEqual([...Array(6).fill("history_detail"),"session_revert","session_prompt"]
      .map(action=>["auriga-preview",action]));
});

test("TSREF-009 完整短消息对照",async({page})=>{
  await open(page);
  await start(page,"short-user");
  expect(await area(page,"short-user").inputValue()).toBe("short user");
  expect((await stats(page)).requests).toEqual([]);
  await next(page,"short-user");
  expect(await calls(page)).toEqual([]);
  await confirm(page,"short-user");
  await writes(page,"short user",2);
});

test("TSREF-009 回退失败不发送",async({page})=>{
  await open(page,"revert");
  await start(page);
  await next(page);
  await confirm(page);
  await expect(page.getByText(/回退被拒绝/).first()).toBeVisible();
  expect((await calls(page)).map(c=>c.action)).toEqual(["session_revert"]);
});

for (const fault of faults) test("TSREF-009 原文故障 "+fault,async({page})=>{
  await open(page,fault);
  await start(page);
  await expect(page.getByTestId("timeline-item-preview-user").getByRole("alert")).toContainText(/未回退/);
  await expect(area(page)).toHaveCount(0);
  if (fault==="oversize") expect((await stats(page)).sourceBytes).toBeGreaterThan(MAX_CONTROL_FRAME_BYTES);
  expect((await stats(page)).requests.length).toBe(fault==="oversize"?0:fault==="truncated" || fault==="invalid"?3:2);
  expect(await calls(page)).toEqual([]);
});

for (const change of changes) test("TSREF-009 失效 "+change,async({page})=>{
  test.setTimeout(90000);
  for (const timing of ["success","error","confirm"]) {
    await open(page,"none",timing!=="confirm");
    await start(page);
    if (timing==="confirm") {
      await next(page);
      await expect(page.getByTestId("message-revert-confirm-btn-preview-user")).toBeVisible();
    } else await expect.poll(async()=> (await stats(page)).held).toBe(true);
    // 模态确认时模拟已排队的导航意图，使失效发生在确认仍然打开期间。
    if (timing==="confirm" && ["node","session"].includes(change)) {
      await page.getByRole("button",{name:change==="node"?"返回摘要":"Beta",includeHidden:true,exact:true}).dispatchEvent("click");
      if(change==="node") {
        await enter(page,"远端");
        await page.getByRole("button",{name:"远端多节点训练会话"}).click();
      }
    } else
    if (change==="node") {
      await choose(page,"sess-gpu-1","remote-gpu-1");
      await expect(page.getByRole("button",{name:"远端多节点训练会话"})).toBeVisible();
      await expect(page.getByTestId("timeline-item-preview-user")).toHaveCount(0);
    }
    else if (change==="session") await choose(page,"sess-beta");
    else await page.evaluate(change=>window.editFixture.replace(change),change);
    if(change==="generation") await expect(page.getByTestId("message-revert-short-user")).toBeEnabled();
    if (change==="session" || change==="node") await choose(page);
    await expect(area(page)).toHaveCount(0);
    await expect(page.getByTestId("message-revert-confirm-btn-preview-user")).toHaveCount(0);
    await expect(page.getByTestId("message-revert-short-user")).toHaveCount(1);
    if (timing!=="confirm") {
      await start(page,"short-user");
      await input(page,"fresh","short-user");
      await page.evaluate(fail=>window.editFixture.release(fail),timing==="error");
      await expect.poll(async()=> (await stats(page)).deliveries).toEqual([timing==="error"]);
      await expect(area(page,"short-user")).toHaveValue("fresh");
      await expect(area(page)).toHaveCount(0);
    }
    expect(await calls(page)).toEqual([]);
  }
});

test("TSREF-009 JSON 转义与多字节输入超限",async({page})=>{
  await open(page);
  await start(page);
  for (const text of ["中".repeat(90000),"🌕".repeat(66000),'"'.repeat(132000),"\\".repeat(132000)]) {
    expect(text.length).toBeLessThan(MAX_CONTROL_FRAME_BYTES);
    expect(frameBytes(text,"wb-1")).toBeGreaterThan(MAX_CONTROL_FRAME_BYTES);
    await input(page,text);
    await next(page);
    await confirm(page);
    await expect(page.getByRole("dialog")).toContainText("超出");
    expect(await calls(page)).toEqual([]);
  }
});

for (const delta of [-1,0,1]) test("TSREF-009 整帧字节边界 "+delta,async({page})=>{
  await open(page);
  await start(page);
  await expect(area(page)).toBeVisible();
  const last=await page.evaluate(()=>window.__aurigaMockHost!.getCommandCalls()
    .filter(c=>c.action==="history_detail").at(-1)!.requestId);
  const id=last;
  const size=MAX_CONTROL_FRAME_BYTES+delta;
  const text=sample(id,size);
  expect(frameBytes(text,id)).toBe(size);
  await input(page,text);
  await next(page);
  await confirm(page);
  if(delta<=0) {
    expect(await writes(page,text)).toBe(size);
    expect((await calls(page))[1]?.requestId.length).toBe(id.length);
  } else {
    await expect(page.getByRole("dialog")).toContainText("超出");
    expect(await calls(page)).toEqual([]);
  }
});

async function revertAndRefresh(page: Page, fault: "error"|"gap"|"incomplete"|"generation"|"subagents"|"reject"|"rejectSync"|"send"|"hold") {
  await open(page);
  await page.evaluate(fault => window.__aurigaMockHost!.failRevertRefresh(fault), fault);
  await start(page);
  await input(page, "  unsent 中 🌕  ");
  await next(page);
  await confirm(page);
  await expect.poll(() => page.evaluate(() => {
    const actions = window.__aurigaMockHost!.getCommandCalls().map(c => c.action);
    return actions.lastIndexOf("session_history_page") > actions.indexOf("session_revert") &&
      actions.includes("session_revert");
  })).toBe(true);
}

for (const fault of ["error","gap","incomplete","generation","subagents","reject","rejectSync","send"] as const) {
  test("DTL-02 刷新失败不重发 " + fault,async({page})=>{
    await revertAndRefresh(page,fault);
    await expect(page.getByTestId("composer-input")).toHaveValue("  unsent 中 🌕  ");
    expect((await calls(page)).map(c=>c.action)).toEqual(["session_revert"]);
    await expect(page.getByTestId("unsent-edit")).toHaveCount(0);
    await expect(page.getByText(/未重新发送|未能完整核实/).first()).toBeVisible();
  });
}

test("DTL-02 刷新中输入新草稿不被覆盖",async({page})=>{
  await revertAndRefresh(page,"hold");
  await page.getByTestId("composer-input").fill("new draft");
  expect(await page.evaluate(()=>window.__aurigaMockHost!.releaseRevertRefresh())).toBeGreaterThan(0);
  await expect(page.getByText(/未重新发送|未能完整核实/).first()).toBeVisible();
  await expect(page.getByTestId("composer-input")).toHaveValue("new draft");
  await page.getByText("查看上次编辑的正文").click();
  await expect(page.getByTestId("unsent-edit")).toHaveValue("  unsent 中 🌕  ");
  expect((await calls(page)).map(c=>c.action)).toEqual(["session_revert"]);
});

test("DTL-02 同名节点切换后迟到失败不污染新草稿",async({page})=>{
  await revertAndRefresh(page,"hold");
  await choose(page,"sess-gpu-1","remote-gpu-1");
  await page.getByTestId("composer-input").fill("remote draft");
  expect(await page.evaluate(()=>window.__aurigaMockHost!.releaseRevertRefresh())).toBeGreaterThan(0);
  await page.evaluate(()=>new Promise(resolve=>requestAnimationFrame(()=>requestAnimationFrame(resolve))));
  await expect(page.getByTestId("composer-input")).toHaveValue("remote draft");
  await expect(page.getByText(/未重新发送|未能完整核实/)).toHaveCount(0);
  expect((await calls(page)).map(c=>c.action)).toEqual(["session_revert"]);
});

test("DTL-02 回退至第零轮，空历史续订后恰好发送一次",async({page})=>{
  await open(page,"zero");
  await start(page);
  await input(page,"empty after revert");
  await next(page);
  await confirm(page);
  await writes(page,"empty after revert",0);
  const trace = await page.evaluate(()=>window.__aurigaMockHost!.getFrameTrace());
  const order = ["command:session_revert","command:session_history_page","subscribe:cursor_stream:sess-gpu-1",
    "command:session_subagents_list","command:session_prompt"].map(key=>trace.lastIndexOf(key));
  expect(order.every((index,i)=>index>=0 && (!i || index>order[i-1]!))).toBe(true);
});
