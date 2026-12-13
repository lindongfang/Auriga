import type { MockHostTestHandle } from "../apps/desktop-workbench/src/workbench/mock-transport.js";
import type { HistoryDetailParams, TimelineGenerationToken } from "@auriga/contract-client";

export type Fault = "none" | "error" | "missing" | "repeat" | "jump" | "partial" |
  "invalid" | "truncated" | "oversize" | "revert" | "zero";
export type Change = "node" | "session" | "generation" | "anchor" | "revision";

export function originalInput() {
  return "  " + "a".repeat(65532) + "🌕" + "原文中段" + "z".repeat(66666) + "  ";
}

export function setupEdit({fault,hold,host}: {fault:Fault;hold:boolean;host?:MockHostTestHandle}) {
  const driver = host ?? window.__aurigaMockHost!;
  const sessionId = "sess-gpu-1";
  const generation = "gen-edit" as TimelineGenerationToken;
  const list = driver.getSessionsSummary();
  const sample = list.find(s => s.sessionId === "sess-alpha")!;
  const text = "  " + "a".repeat(65532) + "🌕" + "原文中段" + "z".repeat(66666) + "  ";
  const bytes = new TextEncoder().encode(fault === "oversize" ? text + "界".repeat(65536) : text);
  const deliveries:boolean[] = [];
  const requests: HistoryDetailParams[] = [];
  let held: ((fail:boolean)=>void) | null = null;
  let wait = hold;
  driver.setHistoryFixture({
    sessionId,boundary:100,rejectRevert:fault==="revert",
    items:[false,true].map((short,i)=>({
      itemKey:short?"short-user":"preview-user",turnIndex:fault==="zero" ? i : i+1,subagentSessionId:null,
      stamp:{generation,anchorSeq:25+i,eventSeq:25+i},kind:"user_prompt",mergeMode:"replace",
      text:short?"short user":text.slice(0,4096),isComplete:true,
      details:short?[]:[{field:"message",status:"available",revision:"25-25-0",
        rawBytes:bytes.length}],
    })),
    delivered(failed) { deliveries.push(failed); },
    async read(params) {
      requests.push(params);
      const start = params.offset;
      if (wait && (start===0 || start===131072)) {
        const fail = await new Promise<boolean>(resolve=>{held=resolve;});
        if (fail) throw Error("late");
      }
      const part = bytes.slice(start,start+65536);
      const end = start+part.length;
      if (fault==="error" && start===65536) throw Error("middle");
      if (fault==="invalid" && start===65536) part[0]=255;
      if (fault==="truncated" && end===bytes.length) part[part.length-1]=240;
      let binary="";
      for (let i=0;i<part.length;i+=4096) binary+=String.fromCharCode(...part.subarray(i,i+4096));
      const nextOffset = start===65536 && fault==="missing"?null:
        start===65536 && fault==="repeat"?start:
        start===65536 && fault==="jump"?end+1:end<bytes.length?end:null;
      return {dataBase64:btoa(binary),nextOffset,status:fault==="partial" && start===65536?"truncated":"complete"};
    },
  });
  driver.setSessionsSummary([...list,{...sample,sessionId,title:"同名",generation,
    pendingApprovals:0,isRunning:false,queuedInputs:0,capabilities:{...sample.capabilities,supportsRevert:true}}]);
  const controls = {
    stats() {return {held:Boolean(held),requests,deliveries,sourceBytes:bytes.length};},
    release(fail=false,done=true) {
      const deliver=held;
      if (!deliver) throw Error("no pending reply");
      held=null;
      if(done) wait=false;
      deliver(fail);
    },
    replace(change: Change) {
      if (change==="generation") driver.resetFixtureGeneration();
      else driver.emitHistoryDelta({itemKey:"preview-user",kind:"user_prompt",turnIndex:1,
        isComplete:true,textDelta:"new revision",subagentSessionId:null},"replace",change==="anchor"?27:25);
    },
  };
  if (!host) window.editFixture=controls;
  return controls;
}
declare global {
  interface Window {editFixture: ReturnType<typeof setupEdit>}
}

export const faults: Fault[] = ["error","missing","repeat","jump","partial","invalid","truncated","oversize"];
export const changes: Change[] = ["node","session","generation","anchor","revision"];

export function frameBytes(text:string,requestId:string) {
  return new TextEncoder().encode(JSON.stringify({
    type:"command",requestId,command:{action:"session_prompt",payload:{
      sessionId:"sess-gpu-1",text,attachmentBlobIds:[],
    }},
  })).length;
}
export function sample(requestId:string,bytes:number) {
  const unit="中🌕\"\\";
  const budget=bytes-frameBytes("",requestId);
  const count=Math.floor(budget/(frameBytes(unit,requestId)-frameBytes("",requestId)));
  const prefix=unit.repeat(count);
  return prefix+"a".repeat(bytes-frameBytes(prefix,requestId));
}
export function identical(actual:string,wanted:string) {
  const encoder=new TextEncoder();
  const left=encoder.encode(actual);
  const right=encoder.encode(wanted);
  return left.length===right.length && left.every((b,i)=>b===right[i]);
}
