import type { ClientFrame, ServerFrame, TimelineHistoryItem, TimelineDelta, HistoryDetailParams,
  HistoryDetailResult, SessionSummary, SessionHistoryPageParams, RawFrameChannel } from "@auriga/contract-client";

type Fixture = {
  sessionId?: string;
  rejectRevert?: boolean;
  boundary: number;
  items: readonly TimelineHistoryItem[];
  read(params: HistoryDetailParams): Promise<HistoryDetailResult>;
  delivered(failed: boolean): void;
};
type Call = {action:string; requestId:string; payload:unknown; nodeId:string};
type Snapshot = Pick<SessionSummary,"sessionId"|"generation"|"title"|"queuedInputs"|"pendingApprovals"|"capabilities"|"isRunning">;
declare global {
  interface Window { __aurigaMockHost?: MockHostTestHandle }
}
export type MockHostTestHandle = ReturnType<typeof transcriptFrames>;

// 仅作为外部测试通道装配。生产构建不含夹具、路由或开关。
export function transcriptFrames(browser=false) {
  const nodeId="auriga-preview", remoteId="remote-gpu-1";
  const alpha="sess-alpha", beta="sess-beta", edit="sess-gpu-1";
  const sub="sub-sec-1";
  const welcome={nodeId,protocolVersion:1,productVersion:"0.1.0",grantedScope:"local_owner" as const,
    acceptedFeatures:["cursor_stream","sessions_summary"],connected:true};
  const remote={nodeId:remoteId,label:"远端",grantedScope:"remote_client",status:"connected",
    connectionGeneration:1,acceptedFeatures:welcome.acceptedFeatures};
  const handlers=new Map<number,(event:{payload:unknown})=>void>();
  const events=new Map<string,number>();
  const broadcast=(name:string,payload:unknown)=>handlers.get(events.get("auriga://"+name)!)?.({payload});
  const calls:Call[]=[], trace:string[]=[], requests:string[]=[];
  let fixture:Fixture|undefined;
  let rows=[{sessionId:alpha,generation:"gen-alpha-1",title:"Alpha",isRunning:false},
    {sessionId:beta,generation:"gen-beta-1",title:"Beta",isRunning:false}] as Snapshot[];
  const streams=new Map<string,string>();
  let watch="", counter=0, reconnect=0, seq=0, paused="", gap=false;
  let holdChild=false, releaseChild:(()=>void)|undefined;
  let fault="", reverted=false, release:(()=>void)|undefined, resume:(()=>void)|undefined;
  let receive:(frame:ServerFrame)=>void=()=>{};
  let disconnect:(reason:string)=>void=()=>{};
  const find=(id:string)=>rows.find(s=>s.sessionId===id)!;
  const emit=(frame:unknown,other=false)=>{
    if(!browser) receive(frame as ServerFrame);
    else if(other) broadcast("remote-server-frame",{nodeId:remoteId,frame});
    else broadcast("server-frame",frame);
  };
  function publish(){
    if(watch) emit({type:"watch_update",subscriptionId:watch,revision:++counter,
      state:{topic:"sessions_summary",snapshot:structuredClone(rows)}});
  }
  const agent={parentSessionId:alpha,subagentSessionId:sub,delegationId:"delegate",title:"agent",status:"completed",parentAnchorSeq:1};
  async function page(p:SessionHistoryPageParams,other:boolean) {
    const {sessionId}=p;
    const generation=other?"remote":find(sessionId).generation;
    const scope=p.subagentSessionId??null;
    const active=!other && (fixture?.sessionId??alpha)===sessionId ? fixture : undefined;
    const boundary=active?.boundary??(sessionId===beta?15:200);
    const base={sessionId,generation,subagentSessionId:scope,boundarySeq:boundary,persistedWatermarkSeq:boundary,
      nextCursorTurn:null,firstTurnComplete:true,lastTurnComplete:true,hasWriteGap:false};
    if(p.recoveryAfterSeq!=null||p.recoveryId){
      const main=sessionId===alpha;
      const key=scope?"child":"main", n=Number(p.continuation?.split("-").at(-1)??0);
      const last=n===(main && !scope?5:3), turn=main?3:2;
      const number=main?(scope?207+n:206-n):19-n;
      if(main) requests.push(key+"-"+n);
      if(main && n===3){
        paused=key;
        await new Promise<void>(resolve=>{resume=resolve;});
        paused="";
      }
      return {...base,boundarySeq:main?210:19,persistedWatermarkSeq:main?210:19,recoveryId:"group",
        firstTurn:turn,lastTurn:turn,hasWriteGap:!main&&gap,
        firstTurnComplete:scope?n===0:last,lastTurnComplete:scope?last:n===0,nextContinuation:last?null:key+"-"+(n+1),
        requiredScopes:(main?[null,sub]:[null]).map(subagentSessionId=>({subagentSessionId,requiredFromTurn:turn,requiredThroughTurn:turn})),
        items:[{itemKey:(main?"recover-":"beta-recovered-")+number,text:"recovered-"+number,subagentSessionId:scope,
          kind:"assistant_message",isComplete:true,mergeMode:"replace",turnIndex:turn,
          stamp:{generation,eventSeq:number,anchorSeq:number}}]};
    }
    if(other) return {...base,items:[]};
    if(sessionId===edit && reverted){
      if(fault==="hold") await new Promise<void>(resolve=>{release=resolve;});
      if(fault==="error" || fault==="hold") throw Error();
      return {...base,boundarySeq:0,persistedWatermarkSeq:0,generation:fault==="generation"?"wrong":generation,
        firstTurnComplete:fault!=="incomplete",hasWriteGap:fault==="gap",items:[]};
    }
    const stamp={generation,eventSeq:1,anchorSeq:1};
    if(sessionId===beta) return {...base,items:[{stamp,itemKey:"beta-msg-1",turnIndex:1,text:"preview",
      kind:"assistant_message",isComplete:true,details:["available","source_missing","truncated","compacted","write_gap"]
      .map((status,i)=>({field:["message","tool_output","tool_input","reasoning","diff_text"][i],revision:"1",status}))}]};
    const items=(active?.items??[]).filter(i=>(i.subagentSessionId??null)===scope)
      .map(i=>({...i,stamp:{...i.stamp,generation}}));
    if(scope && !active && holdChild) {
      holdChild=false;
      await new Promise<void>(resolve=>{releaseChild=resolve;});
      return {...base,items:[{stamp,itemKey:"child",subagentSessionId:scope,text:"已失效的首读",
        kind:"assistant_message",isComplete:true,turnIndex:1}]};
    }
    if(scope && !active) return {...base,items:[{stamp,itemKey:"child",subagentSessionId:scope,text:"初始消息",
      kind:"assistant_message",isComplete:true,turnIndex:1}]};
    const delegation={stamp,itemKey:"agent",kind:"subagent_delegation",turnIndex:1,isComplete:true,delegation:agent,text:""};
    return {...base,items:sessionId===alpha&&!scope?[delegation,...items]:items};
  }

  async function send(frame:ClientFrame,other=false) {
    if(frame.type==="unsubscribe") {
      for(const [id,value] of streams) if(value===frame.subscriptionId) streams.delete(id);
      return;
    }
    if(frame.type==="subscribe"){
      const {target,subscriptionId}=frame;
      if(target.kind==="watch"){
        if(!other && target.topic==="sessions_summary") watch=subscriptionId;
        return;
      }
      const id=target.streamId;
      trace.push("subscribe:cursor_stream:"+id);
      if(!other && id===edit && reverted){
        if(fault==="send") throw Error("send");
        if(fault==="reject"||fault==="rejectSync"){
          const reject=()=>emit({type:"subscription_rejected",subscriptionId,category:"invalid_request",message:"test"});
          if(fault==="reject") queueMicrotask(reject); else reject();
          return;
        }
      }
      if(!other) streams.set(id,subscriptionId);
      return;
    }
    if(frame.type!=="command") return;
    const {requestId,command}=frame;
    const {action,payload}=command;
    calls.push({requestId,action,payload,nodeId:other?remoteId:nodeId});
    trace.push("command:"+action);
    const reply=(data:unknown,failed=false)=>emit({type:"command_result",requestId,outcome:failed?
      {status:"err",category:"invalid_request",message:"fixture"}:{status:"ok",response:{action,data}}},other);
    try {
      switch(command.action){
        case "session_list":return reply({sessions:other?[{sessionId:edit,generation:"remote",title:"远端多节点训练会话",isRunning:false}]:structuredClone(rows)});
        case "session_history_page":return reply(await page(command.payload,other));
        case "session_subagents_list":{
          const {sessionId}=command.payload;
          if(!other && sessionId===edit && reverted && fault==="subagents") throw Error();
          return reply({sessionId,generation:other?"remote":find(sessionId).generation,subagents:sessionId===alpha?[agent]:[]});
        }
        case "history_detail":{
          const p=command.payload;
          if(p.sessionId===beta) return reply({dataBase64:btoa(p.offset?"alert(1)</script>":"<script>"),nextOffset:p.offset?null:8,status:"complete"});
          const part=await fixture!.read(p);
          reply(part);
          return fixture!.delivered(false);
        }
        case "session_revert":{
          if(fixture?.rejectRevert) throw Error();
          const {sessionId,beforeTurnIndex}=command.payload;
          reverted=true;
          const generation="new-gen";
          rows=rows.map(r=>r.sessionId===sessionId?{...r,generation} as Snapshot:r);
          return reply({sessionId,generation,revertedToTurnIndex:beforeTurnIndex,filesystemUnchanged:true});
        }
        case "session_prompt":return reply({sessionId:command.payload.sessionId,runId:"run-1"});
        default:throw Error();
      }
    } catch {
      reply(null,true);
      if(action==="history_detail") fixture?.delivered(true);
    }
  }
  const lag=(id:string,target:number)=>emit({type:"stream_lagged",subscriptionId:streams.get(id),
    notice:{generation:find(id).generation,watermarkEventSeq:target}});
  const channel:RawFrameChannel={
    send,preAuthorizedWelcome:async()=>welcome,
    onFrame(fn){receive=fn;return ()=>{receive=()=>{};};},
    onDisconnect(fn){disconnect=fn;return ()=>{disconnect=()=>{};};},
  };
  const host={
    channel,
    getCommandCalls:()=>calls,getFrameTrace:()=>trace,getReconnectHostCalls:()=>reconnect,
    getSessionsSummary:()=>structuredClone(rows),
    setSessionsSummary(next:Snapshot[]){rows=next;publish();},
    setHistoryFixture(value:Fixture){ fixture=value;seq=value.boundary; },
    failRevertRefresh(value:string){fault=value;},
    releaseRevertRefresh(){if(!release)return 0;release();return 1;},
    resetFixtureGeneration(){
      rows=rows.map(r=>r.sessionId===edit?{...r,generation:"reset"} as Snapshot:r);
      publish();
      emit({type:"stream_reset",subscriptionId:streams.get(edit),generation:"reset"});
    },
    emitHistoryDelta(delta:TimelineDelta,mergeMode:string,anchorSeq:number) {
      const streamId=fixture?.sessionId??alpha;
      emit({type:"stream_delta",subscriptionId:streams.get(streamId),
        frame:{streamId,delta,mergeMode,stamp:{generation:find(streamId).generation,eventSeq:++seq,anchorSeq}}});
      return seq;
    },
    lagBetaHistory(value:boolean){gap=value;lag(beta,19);},betaSubscribed:()=>streams.has(beta),
    holdFirstChild(){holdChild=true;},
    releaseFirstChild(){releaseChild?.();},
    lagAlpha(){lag(alpha,210);},alphaStatus:()=>({paused,requests,subscribed:streams.has(alpha)}),resumeAlpha(){resume?.();},
    triggerHostDisconnect(reason:string){
      watch="";
      streams.clear();
      if(browser) broadcast("host-disconnected",{reason}); else disconnect(reason);
    },
  };
  if(browser) Object.assign(window,{
    __aurigaMockHost:host,isTauri:true,
    __TAURI_EVENT_PLUGIN_INTERNALS__:{unregisterListener(){}},
    __TAURI_INTERNALS__:{
      transformCallback(fn:(value:{payload:unknown})=>void){handlers.set(++counter,fn);return counter;},
      async invoke(cmd:string,args:{event:string;handler:number;frame:ClientFrame}){
        if(cmd==="plugin:event|listen"){events.set(args.event,args.handler);return args.handler;}
        if(cmd==="desktop_remote_nodes_list") return [remote];
        if(cmd==="desktop_bootstrap_state") return welcome;
        if(cmd==="desktop_reconnect_host"){ reconnect++; return welcome; }
        if(cmd==="desktop_remote_send_frame"||cmd==="desktop_send_frame") return send(args.frame,cmd==="desktop_remote_send_frame");
      },
    },
  });
  return host;
}
