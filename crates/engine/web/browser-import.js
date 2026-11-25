// Only profile labels and aggregate counts travel from the PC. Cookie data stays on the PC.

import { call } from "./state.js";
import { el, fill, t } from "./ui.js";

export function browserImport(owner, isLive, refresh) {
  const choices = el("div.browser-actions");
  const status = el("p.faint", {role:"status"});
  let busy = false;
  const failed = reason => t(`browser.${({Missing:"browser_import_missing",Read:"browser_import_read",Browser:"browser_import_browser",Stopped:"browser_unavailable",UserBrowser:"browser_import_user"})[reason] || "browser_unavailable"}`);
  const find = el("button.text-btn", {type:"button",text:t("browser.browser_import_find"),onclick:()=>{
    if (busy) return;
    busy=true;find.disabled=true;status.textContent=t("browser.browser_loading");
    call("browser_profiles",{},profiles=>{
      if (!isLive()) return;
      busy=false;find.disabled=false;
      if (!Array.isArray(profiles)) {status.textContent=t("browser.browser_unavailable");return;}
      status.textContent=profiles.length ? "" : t("browser.browser_import_none");
      fill(choices,...profiles.map(profile=>el("button.secondary-btn",{type:"button",text:profile.label,onclick:()=>{
        if (busy) return;
        busy=true;find.disabled=true;
        for (const button of choices.querySelectorAll("button")) button.disabled=true;
        status.textContent=t("browser.browser_import_wait");
        call("browser_import_profile",{owner,profile:profile.id},answer=>{
          if (!isLive()) return;
          busy=false;find.disabled=false;
          for (const button of choices.querySelectorAll("button")) button.disabled=false;
          if (!answer?.Ok) {status.textContent=failed(answer?.Err);return;}
          const report=answer.Ok;
          status.textContent=[
            ["browser_imported",report.imported],
            ["browser_import_protected",report.protected],
            ["browser_import_partitioned",report.partitioned],
            ["browser_import_rejected",report.rejected],
            ["browser_import_expired",report.expired],
          ].map(([name,count])=>`${t(`browser.${name}`)}: ${count}.`).join(" ")+(report.protected>0 ? t("browser.browser_import_sign_in") : "");
          refresh();
        });
      }})));
    });
  }});
  return el("div",null,el("p.faint",{text:t("browser.browser_import_hint")}),find,choices,status);
}
