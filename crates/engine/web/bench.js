// The conversation's app desktop. Frames exist only while this sheet is visible.
import { S, call, ensureCreated, fromBase64, onChange } from "./state.js";
import { el, fill, t } from "./ui.js";
import { openSheet } from "./sheet.js";

export function openBench(owner) {
  ensureCreated(owner);
  let live=true, selected=null, frame=null, objectUrl=null, pending=false, listKey="", actionError=null, textPending=false;
  const commands=[];
  const tabs=el("div.browser-tabs");
  const status=el("p.faint",{text:t("bench.loading"),role:"status"});
  const image=el("img.browser-picture",{alt:t("bench.title"),tabindex:"0",hidden:true});
  const text=el("input.field",{placeholder:t("bench.text"),"aria-label":t("bench.text")});
  const key=el("input.field",{placeholder:t("bench.key"),"aria-label":t("bench.key")});
  const release=()=>{frame=null;image.hidden=true;image.removeAttribute("src");if(objectUrl)URL.revokeObjectURL(objectUrl);objectUrl=null;};
  const ask=()=>{
    if (pending || (!commands.length && (!live || document.hidden))) return;
    const command=commands.shift() || (selected===null ? "List" : {Capture:{window:selected}});
    const action=command!=="List"&&!command.Capture;
    pending=true;
    call("bench",{owner,command},async answer=>{
      try {
      if (!live) return;
      if (!answer || answer.Err) {
        const error=answer?.Err||t("bench.offline");
        if(action)actionError=error;
        status.textContent=actionError||error;
        if(!action){selected=null;release();}
        return;
      }
      const snapshot=answer.Ok;
      if (!snapshot) {status.textContent=t("bench.offline");return;}
      if(action)actionError=null;
      if(command.Text && text.value===command.Text.text)text.value="";
      const windows=snapshot.windows;
      if (!windows.some(w=>w.id===selected)) {
        const waiting=windows.filter(w=>w.waiting).sort((a,b)=>a.width*a.height-b.width*b.height);
        const titled=[...windows].sort((a,b)=>Number(!!b.title)-Number(!!a.title)||b.width*b.height-a.width*a.height);
        selected=(waiting[0]||titled[0])?.id ?? null;release();
      }
      controls.hidden=selected===null;
      const nextKey=JSON.stringify(windows.map(w=>[w.id,w.title,w.waiting]));
      if (nextKey!==listKey) {
        listKey=nextKey;
        fill(tabs,...windows.map(w=>el("button.text-btn",{type:"button",text:w.title||t("bench.untitled"),"aria-pressed":String(w.id===selected),onclick:()=>{selected=w.id;release();listKey="";ask();}})));
      }
      status.textContent=actionError||(!snapshot.available ? t("bench.unavailable") : windows.some(w=>w.waiting) ? t("bench.waiting") : !windows.length ? t("bench.empty") : "");
      const next=snapshot.frame;
      if (next && next.window===selected && !document.hidden) {
        const url=URL.createObjectURL(new Blob([fromBase64(next.png)],{type:"image/png"}));
        try {
          const decoded=new Image();decoded.src=url;await decoded.decode();
          if (live && next.window===selected && !document.hidden) {
            const previous=objectUrl;objectUrl=url;
            // Hit testing keeps only dimensions, not the large base64 payload from the reply.
            frame={window:next.window,width:next.width,height:next.height};image.src=url;image.hidden=false;
            if(previous)URL.revokeObjectURL(previous);
          } else URL.revokeObjectURL(url);
        } catch (_) {URL.revokeObjectURL(url);}
      }
      } finally {pending=false;if(command.Text)textPending=false;if(commands.length)ask();}
    });
  };
  const run=command=>{commands.push(command);ask();};
  const withWindow=make=>{if(selected!==null)run(make(selected));};
  const type=()=>{if(!text.value||textPending||selected===null)return;textPending=true;withWindow(window=>({Text:{window,text:text.value}}));};
  text.addEventListener("keydown",event=>{if(event.key==="Enter"&&!event.isComposing){event.preventDefault();type();}});
  const sendKey=()=>{if(!key.value)return;withWindow(window=>({Key:{window,key:key.value}}));};
  key.addEventListener("keydown",event=>{if(event.key==="Enter"){event.preventDefault();sendKey();}});
  image.addEventListener("click",event=>{
    if(!frame)return;
    const box=image.getBoundingClientRect(),scale=Math.min(box.width/frame.width,box.height/frame.height);
    const x=(event.clientX-box.left-(box.width-frame.width*scale)/2)/scale;
    const y=(event.clientY-box.top-(box.height-frame.height*scale)/2)/scale;
    if(x>=0&&y>=0&&x<frame.width&&y<frame.height)withWindow(window=>({Click:{window,x:Math.floor(x),y:Math.floor(y)}}));
  });
  image.addEventListener("keydown",event=>{
    if(event.key==="Escape" || event.key==="Tab" || (event.ctrlKey && ["k","n"].includes(event.key)))return;
    const names={ArrowUp:"Up",ArrowDown:"Down",ArrowLeft:"Left",ArrowRight:"Right"," ":"Space"};
    const named=names[event.key]||event.key;
    if(["Shift","Control","Alt","Meta"].includes(named))return;
    event.preventDefault();event.stopPropagation();
    if(!event.ctrlKey&&!event.altKey&&!event.metaKey&&event.key.length===1)withWindow(window=>({Text:{window,text:event.key}}));
    else withWindow(window=>({Key:{window,key:[event.ctrlKey?"Ctrl":null,event.altKey?"Alt":null,event.shiftKey?"Shift":null,named].filter(Boolean).join("+")}}));
  });
  const controls=el("div.bench-controls",{hidden:true},text,
    el("button.secondary-btn",{type:"button",text:t("bench.type_text"),onclick:type}),key,
    el("button.text-btn",{type:"button",text:t("bench.send_key"),onclick:sendKey}),
    el("div.browser-actions",null,el("button.text-btn",{type:"button",text:t("bench.refresh"),onclick:ask}),
      el("button.text-btn",{type:"button",text:t("bench.close_window"),onclick:()=>withWindow(window=>({Close:{window}}))})));
  const body=el("div.browser-phone",null,el("p.faint",{text:t("bench.compatibility")}),tabs,status,image,controls);
  const visibility=()=>{if(document.hidden)release();else ask();};
  document.addEventListener("visibilitychange",visibility);
  const timer=setInterval(ask,250);
  openSheet(t("bench.title"),body,{onClose:()=>{live=false;clearInterval(timer);release();document.removeEventListener("visibilitychange",visibility);}});
  ask();
}

// One cheap list for the shown conversation, even with the panel closed. Never fetches pixels.
let waitingButton=null,watching=false;
export function watchBench(button) {
  waitingButton=button;
  if(watching)return;
  watching=true;
  let owner=null,pending=false;
  const ask=()=>{
    const id=S.current;
    if(!id || S.local.has(id) || document.hidden || pending)return;
    owner=id;pending=true;
    call("bench",{owner:id,command:"List"},answer=>{
      pending=false;
      if(owner!==S.current)return;
      if(!waitingButton)return;
      waitingButton.hidden=!answer?.Ok?.windows.some(w=>w.waiting);
      waitingButton.textContent=t("bench.waiting");
      waitingButton.onclick=()=>openBench(id);
    });
  };
  onChange(what=>{if(what.has("screen") || what.has("list")){if(owner!==S.current){if(waitingButton)waitingButton.hidden=true;ask();}}});
  setInterval(ask,2000);ask();
}
