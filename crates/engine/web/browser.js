// The PC's shared browser, viewed on the phone. The latest frame replaces the previous image;
// no image is stored in the phone's offline history or in its conversation draft.

import { S, call, fromBase64 } from "./state.js";
import { el, fill, t, iconButton } from "./ui.js";
import { openSheet, toast } from "./sheet.js";
import { browserImport } from "./browser-import.js";

/** Which browser serves, in the words of the window and the terminal (`browser::said::serving`):
 * the user's own by its name, asking them first, or a1pa's; nothing before one has served. */
export function servingWords(serving) {
  if (serving?.Asking) return t("browser.browser_asking").replace("{browser}", serving.Asking);
  if (serving?.User) return t("browser.browser_yours").replace("{browser}", serving.User);
  if (serving && "Own" in serving) return t("browser.browser_own");
  return "";
}

export function openBrowser(owner) {
  const viewer = `phone-${crypto.randomUUID()}`;
  let live = true, selected = null, serial = 0, frame = null, timer = null, inFlight = false, tabKey = "", objectUrl = null, installing = null, decoding = false, pendingFrame = null, renewed = 0, servingAsked = 0;
  const serving = el("p.faint.browser-serving", { hidden: true });
  const tabs = el("div.browser-tabs");
  const address = el("input.field", { type: "text", placeholder: t("browser.browser_address"), "aria-label": t("browser.browser_address") });
  const picture = el("img.browser-picture", { alt: "" });
  const input = el("input.field", { type: "text", placeholder: t("browser.browser_type"), "aria-label": t("browser.browser_type") });
  const status = el("p.faint");
  const control = el("button.secondary-btn", { type: "button" });
  const record = el("button.text-btn", { type:"button", text:t("browser.browser_record") });
  const note = el("textarea.field", { placeholder:t("browser.browser_annotation_note"), "aria-label":t("browser.browser_annotation_note") });
  const paint = async tab => {
    if (decoding) {pendingFrame=tab;return;}
    decoding=true;
    const next=URL.createObjectURL(new Blob([fromBase64(tab.jpeg)],{type:"image/jpeg"}));
    let kept=false;
    try {
      const image=new Image();image.src=next;
      await image.decode();
      if (live && selected===tab.number) {
        const previous=objectUrl;objectUrl=next;
        picture.src=next;frame=tab;kept=true;
        if (previous) URL.revokeObjectURL(previous);
      }
    } catch (_) {if (live && selected===tab.number) serial=0;}
    finally {
      if (!kept) URL.revokeObjectURL(next);
      decoding=false;
      const latest=pendingFrame;pendingFrame=null;
      if (live && latest && latest.number===selected) paint(latest);
    }
  };
  const run = (command, done) => call("browser_action", { owner, command }, (answer) => {
    if (answer?.Err) toast(answer.Err);
    else if (done) done();
    if (live) ask();
  });
  const show = (page) => {
    if (selected === page) return;
    if (selected) run({ Show: { page: selected, viewer, visible: false } });
    selected = page; serial = 0; frame = null; pendingFrame = null; picture.removeAttribute("src");
    if (objectUrl) { URL.revokeObjectURL(objectUrl); objectUrl = null; }
    if (page) run({ Show: { page, viewer, visible: !document.hidden } });
  };
  const ask = () => {
    if (!live || inFlight || document.hidden) return;
    if (selected && Date.now()-renewed >= 2000) {
      renewed=Date.now();
      call("browser_action",{owner,command:{Show:{page:selected,viewer,visible:true}}},()=>{});
    }
    // What serves changes rarely: asked on opening, then with the view's renewal.
    if (Date.now()-servingAsked >= 2000) {
      servingAsked=Date.now();
      call("browser_serving",{},answer=>{
        if (!live) return;
        const words=servingWords(answer);
        if (serving.textContent!==words) serving.textContent=words;
        serving.hidden=!words;
      });
    }
    inFlight = true;
    call("browser_installing",{},progress=>{
      if (!live) return;
      installing=progress;
      if (progress?.Fetching) status.textContent=`${t("browser.browser_downloading")}: ${Math.floor(progress.Fetching.got/1048576)} / ${Math.floor(progress.Fetching.total/1048576)} ${t("browser.browser_megabytes")}`;
      else if (progress==="Unpacking") status.textContent=t("browser.browser_unpacking");
    });
    call("browser_state", { owner, page: selected, serial }, (rows) => {
      inFlight = false;
      if (!live) return;
      if (!Array.isArray(rows)) {status.textContent=t("browser.browser_unavailable");return;}
      if (!rows.some((row) => row.number === selected)) show(rows.at(-1)?.number || null);
      // Keep focused buttons alive while only the page's image or control state changes.
      const nextKey = JSON.stringify(rows.map(({ number, title, url }) => [number, title, url]));
      if (nextKey !== tabKey) {
        tabKey = nextKey;
        fill(tabs, ...rows.map((row) => el("button.text-btn", { type: "button", text: row.title || row.url || t("browser.browser_new"), onclick: () => show(row.number) })));
      }
      const tab = rows.find((row) => row.number === selected);
      if (!tab) { if (!installing) status.textContent = t("browser.browser_empty"); return; }
      zoomReset.textContent = t("browser.browser_normal_zoom").replace("100", String(Math.round(tab.zoom * 100)));
      appearance.textContent = t(`browser.${["browser_system","browser_light","browser_dark"][tab.appearance]}`);
      if (document.activeElement !== address) address.value = tab.url;
      if (tab.jpeg) {
        serial=tab.serial;paint(tab);
      }
      status.textContent = t(tab.controlled ? "browser.browser_user" : tab.loading ? "browser.browser_loading" : "browser.browser_shared");
      control.textContent = t(tab.controlled ? "browser.browser_release" : "browser.browser_take");
      control.onclick = () => run({ Control: { page: selected, take: !tab.controlled } });
      record.textContent = t(tab.recording ? "browser.browser_record_stop" : "browser.browser_record");
      record.onclick = () => run({Record:{page:selected,active:!tab.recording}});
    });
  };
  address.addEventListener("keydown", (event) => {
    if (event.key !== "Enter") return;
    const text = address.value.trim();
    if (!text) return;
    const url = text;
    run(selected ? { Navigate: { page: selected, url } } : { Open: { url } });
  });
  const point = (event) => {
    if (!frame || !selected) return;
    const box = picture.getBoundingClientRect();
    const scale = Math.min(box.width / frame.width, box.height / frame.height);
    const x = (event.clientX - box.left - (box.width - frame.width * scale) / 2) / scale;
    const y = (event.clientY - box.top - (box.height - frame.height * scale) / 2) / scale;
    return x >= 0 && y >= 0 && x < frame.width && y < frame.height ? {x,y} : null;
  };
  picture.addEventListener("click", (event) => {
    const position=point(event);
    if (position) run({ Click: { page:selected,...position } });
  });
  picture.addEventListener("wheel", (event) => {
    const position=point(event);
    if (!position) return;
    event.preventDefault();
    run({Scroll:{page:selected,...position,dx:event.deltaX,dy:event.deltaY}});
  },{passive:false});
  let touch=null;
  picture.addEventListener("touchstart",event=>{touch=event.touches[0] ? {x:event.touches[0].clientX,y:event.touches[0].clientY} : null;},{passive:true});
  picture.addEventListener("touchmove",event=>{
    if (!touch || !event.touches[0] || !frame) return;
    const next=event.touches[0],position=point(next);
    if (position) {
      event.preventDefault();
      const box=picture.getBoundingClientRect(),scale=Math.min(box.width/frame.width,box.height/frame.height);
      run({Scroll:{page:selected,...position,dx:(touch.x-next.clientX)/scale,dy:(touch.y-next.clientY)/scale}});
    }
    touch={x:next.clientX,y:next.clientY};
  },{passive:false});
  const insert = () => {
    if (!selected || !input.value) return;
    run({ Text: { page: selected, text: input.value } });
    input.value = "";
  };
  input.addEventListener("input", event => {if (!event.isComposing) insert();});
  input.addEventListener("compositionend",insert);
  input.addEventListener("keydown", (event) => {
    if (!selected || !["Enter", "Tab", "Backspace", "Delete", "ArrowUp", "ArrowDown", "ArrowLeft", "ArrowRight"].includes(event.key)) return;
    event.preventDefault();
    run({ Key: { page: selected, key: event.key } });
  });
  const action = (name, label, icon) => iconButton(icon,t(`browser.${label}`),()=>selected && run({Act:{page:selected,action:name}}));
  const zoomBy = change => {if (selected) run({ZoomBy:{page:selected,change}});};
  const zoomReset=el("button.text-btn",{type:"button",text:t("browser.browser_normal_zoom"),"aria-label":t("browser.browser_zoom_reset"),onclick:()=>zoomBy(0)});
  const appearance=el("button.text-btn",{type:"button",text:t("browser.browser_system"),"aria-label":t("browser.browser_appearance"),onclick:()=>{if(selected)run({CycleAppearance:{page:selected}});}});
  const more=el("details",null,el("summary",{text:t("browser.browser_more")}),
    el("div.browser-actions",null,
      el("button.text-btn",{type:"button",text:t("browser.browser_zoom_out"),onclick:()=>zoomBy(-.25)}),
      zoomReset,
      el("button.text-btn",{type:"button",text:t("browser.browser_zoom_in"),onclick:()=>zoomBy(.25)}),
      appearance,record),
    note,el("button.text-btn",{type:"button",text:t("browser.browser_annotation_attach"),onclick:()=>{
      if (!selected || !frame) return;
      run({Annotate:{page:selected,x:0,y:0,width:frame.width,height:frame.height,note:note.value}},()=>{note.value="";});
    }}), browserImport(owner,()=>live,ask));
  const body = el("div.browser-phone", null, serving, tabs, address,
    el("div.browser-actions", null, action("back", "browser_back","chevron-left"), action("forward", "browser_forward","chevron-right"), action("reload", "browser_reload","refresh-cw"),
      iconButton("plus",t("browser.browser_new"),()=>run({Open:{url:"about:blank"}},()=>show(null))),
      action("close", "browser_close_tab","x")), picture, input, status, control,more);
  const visibility=()=>{
    if (selected) run({Show:{page:selected,viewer,visible:!document.hidden}});
    if (!document.hidden) ask();
  };
  document.addEventListener("visibilitychange",visibility);
  openSheet(t("browser.browser_title"), body, { onClose: () => {
    live = false; clearInterval(timer);
    pendingFrame=null;
    document.removeEventListener("visibilitychange",visibility);
    if (objectUrl) URL.revokeObjectURL(objectUrl);
    if (selected) run({ Show: { page: selected, viewer, visible: false } });
  } });
  timer = setInterval(ask, 100);
  ask();
}
