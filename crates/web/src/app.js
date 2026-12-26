"use strict";

// All media and metadata are fetched under an HttpOnly session. Only UI preferences persist.
const $ = (selector, scope = document) => scope.querySelector(selector);
const $$ = (selector, scope = document) => [...scope.querySelectorAll(selector)];
const mobile = matchMedia("(max-width: 767px)");
const pref = (key, fallback) => {
  try { return localStorage.getItem("re." + key) ?? fallback; } catch { return fallback; }
};
function remember(key, value) {
  try { localStorage.setItem("re." + key, value); } catch { /* A private window can remain stateless. */ }
}
let english = pref("lang", navigator.language.startsWith("zh") ? "zh" : "en") === "en";
const words = {
  connect:["连接素材库","Connect to your library"],instructions:["在 XG素材管理桌面端创建访问令牌，将它粘贴到下方。","Create an access token in the XG Asset Manager desktop app and paste it below."],
  key:["访问令牌","Access token"], show:["显示令牌","Show token"], hide:["隐藏令牌","Hide token"], enter:["打开素材库","Open library"],
  trusted:["使用 HTTP 连接时，请仅在可信网络中登录。","Use HTTP only on a trusted network."],
  missing:["请粘贴访问令牌","Paste an access token."],invalid:["令牌无效或已撤销，请检查后重试。","Invalid or revoked token. Check it and try again."],
  expired:["访问已失效，请重新登录。","Your session expired. Sign in again."],logout:["退出登录","Sign out"],nav:["切换导航栏","Toggle navigation"],
  role:["权限","Access"],editor:["可编辑","Editor"],viewer:["只读","Viewer"],agent:["Agent","Agent"],search:["搜索名称、标签、备注","Search names, tags, notes"],clear:["清空搜索","Clear search"],
  filters:["筛选","Filter"],refresh:["刷新","Refresh"],newWindow:["在新窗口打开","Open in new window"],
  layout:["视图布局","Layout"],grid:["网格","Grid"],justified:["自适应","Justified"],masonry:["瀑布流","Masonry"],list:["列表","List"],
  details:["素材信息","Inspector"],select:["多选","Select"],cancel:["取消","Cancel"],close:["关闭","Close"],sort:["排序","Sort by"],retry:["重试","Retry"],
  reset:["重置筛选","Reset filters"],results:["查看结果","Show results"],allPage:["全选","Select all"],addTags:["添加标签","Add tags"],
  prevPage:["上一页","Previous page"],nextPage:["下一页","Next page"],page:["页码","Page"],perPage:["项 / 页","per page"],
  smaller:["缩小缩略图","Smaller thumbnails"],larger:["放大缩略图","Larger thumbnails"],edit:["编辑","Edit"],download:["下载原件","Download"],
  original:["查看原尺寸","View actual size"],fit:["适应窗口","Fit to window"],previous:["上一项（←）","Previous (←)"],next:["下一项（→）","Next (→)"],
  stale:["其他窗口已修改这项素材。你可以先复制当前输入，再载入最新版本。","This asset changed elsewhere. Copy your edits before reloading the latest version."],
  reload:["重新载入","Reload"],save:["保存","Save"],saved:["已保存","Saved"],discardTitle:["放弃未保存的修改？","Discard unsaved changes?"],
  discardInfo:["本次编辑的内容将丢失。","You will lose your edits."],discard:["放弃修改","Discard edits"],
  libraries:["素材库","Libraries"],allLibs:["所有素材库","All libraries"],views:["浏览","Browse"],all:["全部素材","All assets"],
  favorites:["我的收藏","Favorites"],untagged:["未打标签","Untagged"],duplicates:["重复素材","Duplicates"],trashed:["回收站","Trash"],
  kind:["素材类型","Type"],image:["图片","Images"],video:["视频","Video"],audio:["音频","Audio"],document:["文档","Documents"],font:["字体","Fonts"],archive:["压缩包","Archives"],other:["其他","Other"],
  tag:["标签","Tags"],folder:["文件夹","Folder"],tags:["标签","Tags"],note:["备注","Notes"],url:["来源链接","Source URL"],rating:["评分","Rating"],min_rating:["最低评分","Minimum rating"],
  color:["主色","Dominant color"],name:["名称","Name"],size:["文件大小","Size"],dimensions:["分辨率","Dimensions"],duration:["时长","Duration"],ext:["格式","Format"],
  modified:["修改时间","Modified"],added:["添加时间","Added"],library:["素材库","Library"],asc:["升序","Ascending"],desc:["降序","Descending"],order:["顺序","Order"],
  noResults:["没有匹配的素材","No matching assets"],noItems:["素材库为空","Library is empty"],import:["请在桌面端导入素材。","Import assets in the desktop app."],
  noLibs:["没有可访问的素材库","No accessible libraries"],access:["请在桌面端检查素材库和授权范围。","Check your library permissions in the desktop app."],
  empty:["选择一项素材查看详情","Select an asset to see details"],loading:["正在加载…","Loading…"],end:["已到底","End of results"],
  network:["连接失败，请检查桌面端服务和网络。","Cannot connect. Check the desktop server and your network."],
  forbidden:["没有此操作的权限。","You do not have permission."],bad:["请求无效，请检查填写的内容。","Invalid request. Check your input."],
  rate:["请求过于频繁，请稍后重试。","Too many requests. Please try again later."],gone:["找不到这项素材。","This asset is unavailable."],
  unknown:["结果未确认，请检查素材库后重试。","Result unknown. Check your library before retrying."],
  unsupported:["浏览器无法预览此格式，请下载原件查看。","Your browser cannot preview this file. Download the original to view it."],
  preview:["预览（空格）","Preview (Space)"],fav:["收藏","Favorite"],unfav:["取消收藏","Remove favorite"],unrate:["清除评分","Clear rating"],remove:["移除","Remove"],
  playHint:["双击试听","Double-click to listen"],playError:["无法自动播放，请用播放器控件播放。","Use the player controls to start playback."],
  invalidName:["请输入名称，不能包含斜杠或反斜杠。","Enter a name without slashes or backslashes."],
  tagHint:["用逗号或换行分隔","Separate with commas or new lines"],tagLimit:["最多 100 个标签，每个不超过 96 个字符。","Use up to 100 tags, each up to 96 characters."],
  invalidURL:["请输入 http 或 https 链接。","Use an http or https URL."],tooMany:["每次最多编辑 200 项。","Edit up to 200 items at a time."],
  addHint:["仅添加新标签，保留原有标签。","Existing tags will be kept."],find:["查找","Find"],more:["显示更多","Show more"],
  upload:["上传素材","Upload files"],target:["目标素材库","Destination"],choose:["选择文件","Choose files"],drag:["或拖放至此","or drop here"],send:["开始上传","Start upload"],
  sending:["上传中","Uploading"],processing:["正在处理","Processing"],done:["已导入","Imported"],duplicate:["已存在","Already imported"],stop:["取消上传","Cancel upload"],
  typeError:["不支持的格式","Unsupported format"],sizeError:["文件为空或超过 2 GiB","Empty or exceeds 2 GiB"],limit:["每个文件最大 2 GiB","2 GiB per file"],
};
const t = key => words[key]?.[english ? 1 : 0] ?? key;
const countLabel = n => english ? n.toLocaleString() + (n === 1 ? " asset" : " assets") : n.toLocaleString() + " 项";
const paths = {
  eye:"M2 12Q12-4 22 12Q12 28 2 12ZM15 12a3 3 0 1 1-6 0a3 3 0 1 1 6 0",
  hide:"M3 3l18 18M5 6q-2 2-3 6 7 11 15 6M9 4q7-2 13 8l-2 3",
  arrow:"M4 12h16m-7-7 7 7-7 7",close:"M6 6l12 12M18 6 6 18",left:"m15 5-7 7 7 7",right:"m9 5 7 7-7 7",
  sidebar:"M3 4h18v16H3zM9 4v16",panel:"M3 4h18v16H3zM15 4v16",stack:"m2 7 10-5 10 5-10 5zM2 12l10 5 10-5M2 17l10 5 10-5",
  logout:"M10 3H4v18h6M9 12h12m-5-5 5 5-5 5",search:"M18 10a8 8 0 1 1-16 0a8 8 0 0 1 16 0m-2 6 6 6",
  filter:"M3 6h4m5 0h9M3 18h10m5 0h3M12 6a2.5 2.5 0 1 1-5 0 2.5 2.5 0 1 1 5 0M18 18a2.5 2.5 0 1 1-5 0 2.5 2.5 0 1 1 5 0",
  refresh:"M20 10A8 8 0 1 0 20 15M20 4v6h-6",window:"M13 3h8v8m0-8L10 14M8 4H3v17h17v-5",
  list:"M4 5h1m4 0h11M4 12h1m4 0h11M4 19h1m4 0h11",sort:"M4 5h9M4 11h7M4 17h4M17 4v16m-4-4 4 4 4-4",
  grid:"M3 3h7v7H3zM14 3h7v7h-7zM3 14h7v7H3zM14 14h7v7h-7z",small:"M7 7h10v10H7z",large:"M3 3h18v18H3z",
  justified:"M3 4h11v6H3zM17 4h4v6h-4zM3 14h5v6H3zM11 14h10v6H11z",
  masonry:"M4 3h6v11H4zM4 17h6v4H4zM14 3h6v5h-6zM14 11h6v10h-6z",
  pen:"M3 21l1-5L17 3l4 4L8 20zM14 6l4 4",down:"M12 3v12m-5-5 5 5 5-5M4 15v6h16v-6",
  up:"M12 15V3m-5 5 5-5 5 5M4 15v6h16v-6",plus:"M3 12h18M12 3v18",minus:"M3 12h18",
  folder:"M2 5h8l2 3h10v12H2z",library:"M3 4h4v16H3zM10 4h3v16h-3zM16 5l4 15",
  check:"m4 12 5 5L20 6",favorites:"M12 21 3 12C-2 4 7 0 12 7c5-7 14-3 9 5z",
  star:"m12 2 3 6.5 7 .9-5.2 5 1.4 7-6.2-3.5-6.2 3.5 1.4-7-5.2-5 7-.9z",
  untagged:"M3 3h9l10 10-9 9L3 12zM7.5 7.5h.5",duplicates:"M3 3h13v13H3zM9 20h12V8",
  trashed:"M3 6h18M6 6l1 15h10l1-15M9 6V3h6v3M10 10v7m4-7v7",
  image:"M3 4h18v16H3zM3 16l5-5 5 5 3-3 5 5M14 8h1",video:"M2 5h14v14H2zM16 10l6-4v12l-6-4",
  audio:"M3 9v6m5-10v14m5-17v20m5-16v12m4-8v4",document:"M5 2h10l5 5v15H5zM15 2v6h5M9 13h7m-7 4h5",
  font:"M3 20 10 4l7 16M6 14h8M18 10h4m-2 0v10",archive:"M2 4h20v5H2zM4 9v12h16V9M9 13h6",
  other:"M5 2h10l5 5v15H5zM15 2v6h5",expand:"M3 9V3h6m6 0h6v6m0 6v6h-6m-6 0H3v-6"
};
function node(name, cls = "", value = "") {
  const el = document.createElement(name);
  if (cls) el.className = cls;
  if (value !== "") el.textContent = value;
  return el;
}
function icon(name) {
  const create = tag => document.createElementNS("http://www.w3.org/2000/svg",tag);
  const svg = create("svg"), path = create("path");
  for (const [k,v] of Object.entries({viewBox:"0 0 24 24",fill:"none",stroke:"currentColor","stroke-width":1.75,"stroke-linecap":"round","stroke-linejoin":"round","aria-hidden":true})) svg.setAttribute(k,v);
  path.setAttribute("d",paths[name] || paths.other);
  svg.append(path);
  return svg;
}
function label(el, text) {
  el.title = text;
  el.setAttribute("aria-label",text);
}
function button(text, action, cls = "quiet", glyph = "") {
  const b = node("button",cls);
  b.type = "button";
  if (glyph) b.append(icon(glyph));
  if (text) b.append(node("span","ellipsis",text));
  b.onclick = action;
  return b;
}
const pressed = (el, value) => el.setAttribute("aria-pressed",String(value));
function busy(el, value) {
  el.disabled = value;
  el.setAttribute("aria-busy",String(value));
}
function localize() {
  document.documentElement.lang = english ? "en" : "zh-CN";
  $$("[data-t]").forEach(el => el.textContent = t(el.dataset.t));
  $$("[data-label]").forEach(el => label(el,t(el.dataset.label)));
  $$("[data-placeholder]").forEach(el => el.placeholder = t(el.dataset.placeholder));
  $$(".language").forEach(el => el.textContent = english ? "简体中文" : "English");
  $("#loginError").textContent = "";
}
$$("[data-i]").forEach(el => el.replaceChildren(icon(el.dataset.i)));
localize();
document.addEventListener("touchstart",()=>{}, {passive:true});


let session, facets, items = [], total = 0, current = null, revision, pending, failed = false;
const viewModes = ["grid","justified","masonry","list"];
let view = viewModes.find(mode=>mode===pref("view","grid")) || "grid", tileSize = +pref("size",0);
let selecting = false, selected = new Set(), dirty = false, saving = false, generation = 0;
let showNav = true, showSide = innerWidth >= 900, noticeTimer, searchTimer;
const nav = $("#nav"), inspector = $("#inspector"), viewport = $("#viewport"), gallery = $("#gallery");
const canEdit = () => session?.role === "editor" || session?.role === "agent";
const colors = ["#c44542","#db762f","#dabe46","#5b975b","#4b96bb","#3e5eaf","#8a59a6","#bb6187","#232323","#888888","#ededed"];
const sorts = ["added","modified","name","size","rating","duration"];
const views = ["favorites","untagged","duplicates","trashed"];
const blank = {text:"",kind:"",tag:"",folder:"",ext:"",color:"",min_rating:0,favorites:false,trashed:false,untagged:false,duplicates:false};
const defaults = {...blank,libraries:[],limit:60,offset:0,sort:"added"};
function readQuery() {
  const p = new URLSearchParams(location.search), q = {...defaults};
  for (const k in blank) {
    if (!p.has(k)) continue;
    q[k] = views.includes(k) ? p.get(k) === "1" : p.get(k).slice(0,512);
  }
  q.min_rating = [1,2,3,4,5].includes(+q.min_rating) ? +q.min_rating : 0;
  if (!/^#[\da-f]{6}$/i.test(q.color)) q.color = "";
  q.libraries = [...new Set((p.get("libraries") || "").split(",").map(Number).filter(n => Number.isSafeInteger(n) && n > 0))].slice(0,1000);
  if (/^-?(added|modified|name|size|duration|rating)$/.test(p.get("sort"))) q.sort = p.get("sort");
  if (!mobile.matches && [30,60,120,200].includes(+p.get("limit"))) q.limit = +p.get("limit");
  if (!mobile.matches && /^\d{1,9}$/.test(p.get("offset"))) q.offset = Math.floor(+p.get("offset")/q.limit)*q.limit;
  return q;
}
let query = readQuery();
function writeQuery() {
  const p = new URLSearchParams();
  for (const [key,value] of Object.entries(query)) {
    if (String(value) !== String(defaults[key])) p.set(key,value === true ? "1" : String(value));
  }
  const url = "/" + (p.size ? "?" + p.toString() : "");
  history.replaceState(history.state,"",url);
  $("#new").href = url;
}
function announce(message) {
  const n = $("#notice");
  ($("dialog:modal") || document.body).append(n);
  n.textContent = message;
  n.hidden = false;
  clearTimeout(noticeTimer);
  noticeTimer = setTimeout(()=>n.hidden = true,3000);
}
function setError(message = "") {
  $("#network").hidden = !message;
  $("#network span").textContent = message;
}
function errorText(status, writing = false) {
  return t(({400:"bad",401:"expired",403:"forbidden",404:"gone",409:"stale",413:"sizeError",415:"typeError",422:"bad",429:"rate"})[status] || (writing ? "unknown" : "network"));
}
async function api(path, body, signal, method = body ? "POST" : "GET") {
  const timeout = new AbortController();
  const timer = setTimeout(()=>timeout.abort(),20000);
  const cancel = ()=>timeout.abort();
  signal?.addEventListener("abort",cancel,{once:true});
  try {
    const response = await fetch("/api/" + path,{
      method, signal:timeout.signal, cache:"no-store", credentials:"same-origin",
      headers:body ? {"Content-Type":"application/json"} : {}, body:body ? JSON.stringify(body) : undefined
    });
    if (!response.ok) {
      if (response.status === 401 && path !== "login" && session) signOut(t("expired"));
      throw Object.assign(new Error(errorText(response.status)), {status:response.status});
    }
    return await response.json();
  } finally {
    clearTimeout(timer);
    signal?.removeEventListener("abort",cancel);
  }
}

// Native dialogs provide focus containment, escape handling and scroll isolation.
let removingHistory = false;
function openDialog(id) {
  const box = $("#" + id);
  if (box.open) return;
  stopAudition();
  if (id === "lightbox" && !mobile.matches) {
    box.show();
    return;
  }
  if (id === "editor" && $("#mobileInfo").open) {
    $("#mobileInfo").close();
    box.dataset.returnToInfo = "1";
  }
  if (mobile.matches && id !== "discard") {
    history.pushState({dialog:id},"",location.href);
    box.dataset.history = "1";
  }
  box.showModal();
}
function closeDialog(id, back = false) {
  const box = $("#" + id);
  if (!box.open) return;
  if (id === "editor" && (dirty || saving)) {
    if (!saving) openDialog("discard");
    if (back) history.pushState({dialog:id},"",location.href);
    return;
  }
  if (id === "transfer" && uploading) {
    if (back) history.pushState({dialog:id},"",location.href);
    return;
  }
  if (id === "lightbox") {
    clearStage();
    delete box.dataset.asset;
  }
  if (id === "transfer") clearQueue();
  box.close();
  if (id === "lightbox" && !mobile.matches && current) {
    const tile = currentTile();
    tile?.focus({preventScroll:true});
    tile?.scrollIntoView({block:"nearest"});
  }
  if (box.dataset.returnToInfo) {
    if (mobile.matches && current) $("#mobileInfo").showModal();
    delete box.dataset.returnToInfo;
  }
  if (box.dataset.history && !back && history.state?.dialog === id) {
    removingHistory = true;
    history.back();
  }
  delete box.dataset.history;
}
for (const box of $$("dialog")) box.oncancel = event => { event.preventDefault(); closeDialog(box.id); };
for (const el of $$("[data-close]")) el.onclick = ()=>closeDialog(el.dataset.close);
window.onpopstate = ()=>{
  if (removingHistory) { removingHistory = false; writeQuery(); return; }
  if ($("#discard").open) {
    $("#discard").close();
    history.pushState({dialog:"editor"},"",location.href);
    return;
  }
  const open = $$("dialog[open][data-history]").find(el => el.id !== history.state?.dialog);
  if (open) { closeDialog(open.id,true); writeQuery(); }
};
window.addEventListener("beforeunload",event=>{
  if (dirty || saving || uploading) { event.preventDefault(); event.returnValue = true; }
});
function layout() {
  stopAudition();
  const phone = mobile.matches;
  if (phone) {
    $("#drawer").append(nav);
    $("#mobileInfo").append(inspector);
  } else {
    closeDialog("drawer");
    closeDialog("mobileInfo");
    $("#app").prepend(nav);
    $("#app").append(inspector);
  }
  nav.hidden = !phone && !showNav;
  inspector.hidden = !phone && !showSide;
  pressed($("#menu"), !phone && showNav);
  pressed($("#side"),showSide);
  gallery.className = view;
  $("#style").replaceChildren(icon(view));
  label($("#style"),t("layout")+" · "+t(view));
  $(".scales").hidden = view==="list";
  if (phone || !tileSize) gallery.style.removeProperty("--tile");
  else gallery.style.setProperty("--tile",tileSize + "px");
  $("#smaller").disabled = tileSize !== 0 && tileSize <= 110;
  $("#larger").disabled = tileSize >= 306;
  arrange();
}
mobile.onchange = ()=>{
  closeDialog("lightbox");
  layout();
  if (session) { query = readQuery(); refresh(true); }
};
$("#menu").onclick = ()=>{
  if (mobile.matches) openDialog("drawer");
  else { showNav = !showNav; layout(); }
};
$("#hideDetails").onclick = $("#side").onclick = ()=>{
  if (mobile.matches) closeDialog("mobileInfo");
  else { showSide = !showSide; layout(); }
};
$("#style").onclick = ()=>{
  const choices = viewModes.map(mode=>{
    const choice = button(t(mode),()=>{
      closeDialog("viewChooser");
      if (view===mode) return;
      const bounds = viewport.getBoundingClientRect();
      const visible = el=>{
        const r = el.getBoundingClientRect();
        return r.bottom>bounds.top && r.top<bounds.bottom;
      };
      let anchor = currentTile();
      if (!anchor || !visible(anchor)) anchor = $$(".tile",gallery).find(visible);
      view = mode;
      remember("view",view);
      layout();
      anchor?.scrollIntoView({block:"nearest"});
    },"quiet",mode);
    pressed(choice,view===mode);
    if (view===mode) choice.append(icon("check"));
    return choice;
  });
  $("#viewModes").replaceChildren(...choices);
  openDialog("viewChooser");
};
for (const [id, amount] of [["smaller",-28],["larger",28]]) $("#"+id).onclick = ()=>{
  const width = parseFloat(getComputedStyle(gallery).getPropertyValue("--tile"));
  tileSize = Math.min(306,Math.max(110,width+amount));
  remember("size",tileSize);
  layout();
};
function signOut(message = "") {
  stopAudition();
  ++generation;
  pending?.abort();
  cancelUploads();
  dirty = saving = false;
  current = editing = null;
  editIds = [];
  for (const dlg of $$("dialog[open]")) closeDialog(dlg.id,true);
  clearTimeout(searchTimer);
  session = facets = null;
  total = 0;
  selecting = false;
  selected.clear();
  items = [];
  for (const key of ["gallery","details","fields","folders","chips","picker","destinations"]) $("#"+key).replaceChildren();
  $("#app").hidden = true;
  $("#opening").hidden = true;
  $("#gate").hidden = false;
  $("#secret").value = "";
  $("#secret").type = "password";
  $("#search").value = "";
  $("#notice").hidden = true;
  $("#eye").replaceChildren(icon("eye"));
  label($("#eye"),t("show"));
  $("#loginError").textContent = message;
  setError();
  $("#secret").focus();
}
function connect(info) {
  ++generation;
  session = info;
  revision = info.revision;
  $("#secret").value = "";
  $("#gate").hidden = $("#opening").hidden = true;
  $("#app").hidden = false;
  $("#search").value = query.text;
  layout();
  refresh(true);
}
// A sign-in replaces the shared cookie, including in windows with a different library open.
const sessionEvents = "BroadcastChannel" in window ? new BroadcastChannel("xg-asset-manager-session") : null;
if (sessionEvents) sessionEvents.onmessage = async event=>{
  query = {...defaults};
  writeQuery();
  signOut();
  const stamp = generation;
  if (event.data === "login") {
    try {
      const info = await api("session");
      if (generation === stamp) connect(info);
    } catch (e) {
      if (generation === stamp) signOut(errorText(e.status));
    }
  }
};
$("#eye").onclick = ()=>{
  const hidden = $("#secret").type === "password";
  $("#secret").type = hidden ? "text" : "password";
  $("#eye").replaceChildren(icon(hidden ? "hide" : "eye"));
  label($("#eye"),t(hidden ? "hide" : "show"));
};
$("#secret").oninput = ()=>{
  $("#secret").removeAttribute("aria-invalid");
  $("#loginError").textContent = "";
};
$("#login").onsubmit = async event=>{
  event.preventDefault();
  if ($("#connect").disabled) return;
  const token = $("#secret").value.trim();
  if (!token) {
    $("#secret").setAttribute("aria-invalid","true");
    $("#loginError").textContent = t("missing");
    $("#secret").focus();
    return;
  }
  busy($("#connect"),true);
  $("#loginError").textContent = "";
  try {
    connect(await api("login",{token}));
    sessionEvents?.postMessage("login");
  }
  catch (e) {
    $("#loginError").textContent = e.status === 401 ? t("invalid") : errorText(e.status);
    if (e.status === 401) $("#secret").setAttribute("aria-invalid","true");
  } finally { busy($("#connect"),false); }
};
$("#logout").onclick = async ()=>{
  if ($("#logout").disabled) return;
  busy($("#logout"),true);
  try {
    await api("logout",{});
    sessionEvents?.postMessage("logout");
    query = {...defaults};
    writeQuery();
    signOut();
  }
  catch (e) { $("#loginError").textContent = errorText(e.status); announce(errorText(e.status)); }
  finally { busy($("#logout"),false); }
};
for (const button of $$(".language")) button.onclick = ()=>{
  english = !english;
  remember("lang",english?"en":"zh");
  localize();
  if (session) {
    layout(); renderNav(); renderHeader(); renderGallery(true); renderDetails();
  }
};

function switchQuery(diff) {
  stopAudition();
  closeDialog("lightbox");
  clearTimeout(searchTimer);
  query = {...query,offset:0,...diff};
  $("#search").value = query.text;
  current = null;
  selected.clear();
  selecting = false;
  refresh(true);
}
function clearFilters() { switchQuery({...blank,libraries:[]}); }
$("#reset").onclick = clearFilters;
$("#erase").onclick = ()=>{ switchQuery({text:""}); $("#search").focus(); };
$("#search").maxLength = 512;
function search(event) {
  clearTimeout(searchTimer);
  $("#erase").hidden = !$("#search").value;
  if (!event.isComposing) searchTimer = setTimeout(()=>{
    if (session && query.text !== $("#search").value) switchQuery({text:$("#search").value});
  },300);
}
$("#search").oninput = search;
$("#search").oncompositionend = search;
$("#search").oncompositionstart = ()=>clearTimeout(searchTimer);

function renderNav() {
  const f = facets || {}, mount = $("#folders"), prev = mount.scrollTop;
  const blocks = document.createDocumentFragment();
  const heading = key=>blocks.append(node("h3","",t(key)));
  function row(text, glyph, count, active, action) {
    const b = button("",()=>{
      action();
      if (mobile.matches && glyph !== "library") closeDialog("drawer");
    },"nav-row",glyph);
    b.append(node("span","nav-name",text));
    if (count != null) b.append(node("small","",count.toLocaleString()));
    else if (active) b.append(icon("check"));
    b.title = text;
    pressed(b,active);
    return b;
  }
  heading("libraries");
  blocks.append(row(t("allLibs"),"stack",null,!query.libraries.length,()=>switchQuery({libraries:[]})));
  for (const lib of session.libraries) {
    const active = query.libraries.includes(lib.id);
    blocks.append(row(lib.name,"library",null,active,()=>{
      const libraries = active ? query.libraries.filter(id=>id!==lib.id) : [...query.libraries,lib.id];
      switchQuery({libraries});
    }));
  }
  heading("views");
  const view = views.find(k=>query[k]) || "all";
  const reset = Object.fromEntries(views.map(k=>[k,false]));
  for (const key of ["all",...views]) {
    blocks.append(row(t(key),key === "all" ? "grid" : key, f[key], view === key,()=>{
      switchQuery(key === "all" ? blank : {...reset,[key]:true,...(key==="untagged"?{tag:""}:{})});
    }));
  }
  for (const [key,glyph,pairs] of [["kind",null,f.kinds],["folder","folder",f.folders],["tag","untagged",f.tags]]) {
    if (!pairs?.length) continue;
    heading(key);
    const group = node("div");
    const render = (rows, limit = 15)=>{
      const columns = rows.slice(0,limit).map(([value,n])=>{
        const active = query[key] === value;
        const name = key === "kind" ? t(value) : value;
        return row(name,glyph || value,n,active,()=>switchQuery({
          [key]:active?"":value,...(key === "tag" ? {untagged:false}:{})
        }));
      });
      if (rows.length > limit) columns.push(button(t("more"),()=>render(rows,limit+100)));
      group.replaceChildren(...columns);
    };
    if (pairs.length > 15) {
      const input = node("input");
      input.type = "search";
      input.placeholder = t("find") + " " + t(key);
      label(input,input.placeholder);
      input.oninput = ()=>render(pairs.filter(([name])=>name.toLowerCase().includes(input.value.toLowerCase())));
      blocks.append(input);
    }
    render(pairs);
    blocks.append(group);
  }
  mount.replaceChildren(blocks);
  mount.scrollTop = prev;
  $("#role").textContent = t(session.role);
}
function renderHeader() {
  const view = views.find(k=>query[k]) || "all", chips = $("#chips");
  $("#heading").textContent = t(view);
  $("#count").textContent = countLabel(total);
  $("#erase").hidden = !$("#search").value;
  $("#upload").hidden = !session.upload || !session.libraries.length;
  $("#select").hidden = !canEdit();
  $("#sort span").textContent = t(query.sort.replace("-",""));
  chips.replaceChildren();
  let n = 0;
  for (const key of ["kind","folder","tag","ext","min_rating","color","libraries"]) {
    const value = query[key];
    if (!value || key === "libraries" && !value.length) continue;
    let title = key === "kind" ? t(value) : String(value);
    if (key === "libraries") title = session.libraries.filter(lib=>value.includes(lib.id)).map(lib=>lib.name).join(", ") || t("libraries");
    if (key === "min_rating") title = t("rating") + " ≥ " + value;
    const b = button(title,()=>switchQuery({[key]:defaults[key]}),"");
    b.append(icon("close"));
    label(b,t("remove") + " " + title);
    chips.append(b);
    n++;
  }
  $("#filters b").textContent = n || "";
  $("#reset").hidden = !n && view === "all" && !query.text;
  const max = Math.max(1,Math.ceil(total/query.limit));
  $("#page").value = Math.floor(query.offset/query.limit)+1;
  $("#jump small").textContent = "/ " + max;
  $("#prev").disabled = query.offset === 0;
  $("#next").disabled = query.offset + query.limit >= total;
  $("#perPage").textContent = query.limit + " " + t("perPage");
  updateSelection();
}
$("#prev").onclick = ()=>switchQuery({offset:Math.max(0,query.offset-query.limit)});
$("#next").onclick = ()=>switchQuery({offset:query.offset+query.limit});
$("#jump").onsubmit = e=>{
  e.preventDefault();
  const page = Math.min(Math.max(1,parseInt($("#page").value,10)||1),Math.max(1,Math.ceil(total/query.limit)));
  switchQuery({offset:(page-1)*query.limit});
};
function configure(mode) {
  let draft = {...query};
  $("#optTitle").textContent = t(mode);
  $("#undoFilters").hidden = mode !== "filters";
  const picker = $("#picker");
  function group(key,values,current,callback,colors = false) {
    const row = node("div","choices" + (colors?" colors":""));
    for (const [value,title] of values) {
      const active = value === current;
      const b = button(colors?"":title,()=>{callback(value); draw();},"");
      if (colors) {
        const circle = node("i");
        circle.style.backgroundColor = value;
        if (active) circle.append(icon("check"));
        b.append(circle);
      }
      label(b,title);
      pressed(b,active);
      row.append(b);
    }
    picker.append(node("h3","",t(key)),row);
  }
  function draw() {
    picker.replaceChildren();
    if (mode === "sort") {
      const key = draft.sort.replace("-","");
      const asc = (key === "name") !== draft.sort.startsWith("-");
      group("sort",sorts.map(k=>[k,t(k)]),key,k=>draft.sort = k);
      group("order",[[true,t("asc")],[false,t("desc")]],asc,a=>draft.sort=((key==="name")!==a?"-":"")+key);
    } else if (mode === "perPage") {
      group("perPage",[30,60,120,200].map(n=>[n,String(n)]),draft.limit,n=>draft.limit = n);
    } else {
      for (const k of ["tag","folder","libraries"]) {
        if (!draft[k]?.length) continue;
        const text = k === "libraries" ? session.libraries.filter(lib=>draft.libraries.includes(lib.id)).map(lib=>lib.name).join(", ") : draft[k];
        group(k,[[true,text]],true,()=>draft[k] = defaults[k]);
      }
      const toggle = key=>value=>draft[key] = draft[key] === value ? defaults[key] : value;
      group("kind",["image","video","audio","font","document","archive","other"].map(k=>[k,t(k)]),draft.kind,toggle("kind"));
      group("min_rating",[1,2,3,4,5].map(n=>[n,"≥ " + n]),draft.min_rating,toggle("min_rating"));
      group("color",colors.map(c=>[c,c]),draft.color,toggle("color"),true);
      const field = node("label","field-row",t("ext"));
      const input = node("input");
      input.placeholder = "png / mp4…";
      input.value = draft.ext;
      input.oninput = ()=>draft.ext = input.value.trim().replace(/^\./,"").toLowerCase();
      field.append(input);
      picker.append(field);
    }
  }
  draw();
  $("#undoFilters").onclick = ()=>{ draft = {...draft,...blank,libraries:[]}; draw(); };
  $("#refine").onsubmit = e=>{
    e.preventDefault();
    closeDialog("options");
    switchQuery({...draft,offset:0});
  };
  openDialog("options");
}
for (const k of ["sort","filters","perPage"]) $("#"+k).onclick = ()=>configure(k);


function bytes(value) {
  let index = 0;
  while (value >= 1024 && index < 4) { value /= 1024; ++index; }
  return Number(value.toFixed(index?1:0)) + " " + ["B","KB","MB","GB","TB"][index];
}
function time(seconds) {
  return [Math.floor(seconds/3600),Math.floor(seconds/60)%60,Math.floor(seconds)%60]
    .slice(seconds>=3600?0:1).map(v=>String(v).padStart(2,"0")).join(":");
}
const date = epoch => new Date(epoch * 1000).toLocaleDateString(english?"en-CA":"zh-CN");
const source = (asset,format) => "/api/assets/" + asset.id + "/" + format;
function thumbnail(asset) {
  const image = node("img","loading");
  image.alt = "";
  image.loading = "lazy";
  image.decoding = "async";
  image.draggable = false;
  image.onload = ()=>{
    image.classList.remove("loading");
    const tile = image.closest(".tile");
    if (tile && !(asset.width && asset.height) && image.naturalHeight) {
      tile.dataset.ratio = image.naturalWidth / image.naturalHeight;
      scheduleArrangement();
    }
  };
  image.onerror = ()=>{
    const fallback = node("span","placeholder");
    fallback.append(icon(asset.kind),node("span","",asset.ext.toUpperCase()));
    image.replaceWith(fallback);
  };
  image.src = source(asset,"thumb");
  return image;
}

function previewType(a) {
  if (/^(png|jpe?g|gif|bmp|webp|avif|ico)$/.test(a.ext)) return "img";
  if (/^(mp4|m4v|mov|webm|ogv)$/.test(a.ext)) return "video";
  if (/^(mp3|m4a|wav|ogg|oga|opus|flac|aac)$/.test(a.ext)) return "audio";
  return "";
}

// Keep a single decoder alive while the pointer rests on one asset.
const finePointer = matchMedia("(any-hover: hover) and (any-pointer: fine)");
let audition = null;
function releasePlayer(player) {
  if (!player) return;
  player.onerror = null;
  player.pause();
  player.removeAttribute("src");
  player.load();
}
function stopAudition() {
  if (!audition) return;
  const previous = audition;
  audition = null;
  clearTimeout(previous.start);
  clearTimeout(previous.resume);
  cancelAnimationFrame(previous.frame);
  releasePlayer(previous.player);
  previous.overlay?.remove();
}
function watchMedia(target,asset) {
  const type = previewType(asset);
  if (type !== "video" && type !== "audio") return;
  const eligible = ()=>finePointer.matches && document.hasFocus() && !document.hidden &&
    target.isConnected && !selecting && session && !$("dialog[open]");
  function arm() {
    stopAudition();
    const clip = audition = {target};
    clip.start = setTimeout(()=>{
      if (clip!==audition) return;
      if (!eligible() || !target.matches(":hover")) return stopAudition();
      const player = clip.player = node(type);
      const overlay = clip.overlay = node("span","audition");
      const seek = node("span","seek"), code = node("span","timecode");
      overlay.setAttribute("aria-hidden","true");
      overlay.append(player,seek,code);
      target.append(overlay);
      player.muted = type === "video";
      player.playsInline = true;
      player.loop = true;
      player.preload = "auto";
      player.onerror = ()=>{ if (clip===audition) stopAudition(); };
      function seekPointer() {
        if (clip.position == null || !Number.isFinite(player.duration) || player.duration<=0) return;
        player.currentTime = Math.min(clip.position*player.duration,Math.max(0,player.duration-0.04));
        clip.position = null;
      }
      function play() {
        if (clip!==audition || !player.readyState) return;
        if (!eligible() || !target.matches(":hover")) return stopAudition();
        seekPointer();
        clip.blocked = false;
        player.play().catch(error=>{
          if (clip!==audition || error.name==="AbortError") return;
          clip.blocked = true;
          code.textContent = t("playHint");
        });
      }
      function draw() {
        if (clip !== audition) return;
        if (!target.isConnected) { stopAudition(); return; }
        if (Number.isFinite(player.duration) && player.duration>0) {
          seekPointer();
          seek.style.transform = "scaleX(" + player.currentTime/player.duration + ")";
          if (!clip.blocked && clip.second !== Math.floor(player.currentTime)) {
            clip.second = Math.floor(player.currentTime);
            code.textContent = time(player.currentTime) + (view==="list" ? "" : " / " + time(player.duration));
          }
        }
        clip.frame = requestAnimationFrame(draw);
      }
      clip.play = play;
      player.onloadedmetadata = ()=>{ if (!clip.resume) play(); };
      player.src = source(asset,"file");
      draw();
    },140);
  }
  // Only pointer motion can re-arm playback. Scrolling an asset under an idle
  // pointer or restoring focus must never start audio on its own.
  target.onpointermove = event=>{
    if (event.pointerType==="touch" || event.buttons || !eligible()) return;
    if (audition?.target!==target) arm();
    const clip = audition;
    const rect = target.getBoundingClientRect();
    clip.position = Math.max(0,Math.min(1,(event.clientX-rect.left)/rect.width));
    if (!clip.player) return;
    clip.player.pause();
    clearTimeout(clip.resume);
    clip.resume = setTimeout(()=>{
      clip.resume = null;
      if (clip === audition) clip.play();
    },190);
  };
  target.onpointerleave = target.onpointercancel = ()=>{
    if (audition?.target===target) stopAudition();
  };
}
window.addEventListener("blur",stopAudition);
document.addEventListener("visibilitychange",stopAudition);
viewport.addEventListener("scroll",stopAudition,{passive:true});

function tile(asset) {
  const b = button("",event=>pick(asset.id,event),"tile");
  b.dataset.id = asset.id;
  b.dataset.key = tileKey(asset);
  b.dataset.ratio = asset.width && asset.height ? asset.width / asset.height : 4/3;
  b.setAttribute("aria-label",asset.name);
  b.ondblclick = e=>{if (!selecting && !mobile.matches && !e.ctrlKey && !e.metaKey) preview();};
  const img = node("span","media");
  img.append(thumbnail(asset));
  if (asset.favorite) {
    const fav = node("span","fav");
    fav.append(icon("favorites"));
    img.append(fav);
  }
  if (["video","audio"].includes(asset.kind)) {
    watchMedia(img,asset);
    const stamp = node("span","stamp");
    stamp.append(icon(asset.kind),asset.duration ? time(asset.duration) : asset.ext.toUpperCase());
    img.append(stamp);
  }
  const info = node("span","tile-info");
  info.append(node("span","ellipsis",asset.name),node("small","",asset.ext.toUpperCase()),node("small","",bytes(asset.size)),node("small","",date(asset.modified)));
  info.title = asset.name;
  b.append(img,info);
  return b;
}
const tileKey = asset=>[asset.revision,asset.modified,asset.duration,asset.width,asset.height].join(":");

// Keep catalog order in the DOM. Only the two variable-aspect modes need explicit placement.
const variableAspect = ()=>view==="justified" || view==="masonry";
let arrangementFrame;
function scheduleArrangement() {
  if (!variableAspect() || arrangementFrame) return;
  arrangementFrame = requestAnimationFrame(()=>{
    arrangementFrame = null;
    arrange();
  });
}
new ResizeObserver(scheduleArrangement).observe(viewport);
function arrange() {
  if (!variableAspect() || !gallery.clientWidth || !gallery.firstElementChild?.classList.contains("tile")) return;
  const style = getComputedStyle(gallery);
  const pad = parseFloat(style.paddingLeft), gap = parseFloat(style.columnGap);
  const width = gallery.clientWidth-2*pad, size = parseFloat(style.getPropertyValue("--tile"));
  const rowGap = parseFloat(style.rowGap);
  const tail = rowGap + parseFloat(style.getPropertyValue("--label-gap")) + parseFloat(style.getPropertyValue("--label-height"));
  // Bound only layout geometry. The original media remains uncropped via object-fit: contain.
  const tiles = gallery.children;
  const ratios = Array.from(tiles,el=>Math.max(.42,Math.min(3,Number(el.dataset.ratio) || 4/3)));
  function place(index,x,y,w,h) {
    const style = tiles[index].style;
    style.setProperty("--x",x+pad+"px");
    style.setProperty("--y",y+pad+"px");
    style.setProperty("--w",w+"px");
    style.setProperty("--h",h+"px");
  }
  let height = 0;
  if (view==="masonry") {
    const columns = Math.max(1,Math.floor((width+gap)/(size+gap)));
    const w = (width+gap)/columns-gap;
    const top = Array(columns).fill(0);
    for (let i=0;i<tiles.length;i++) {
      const col = top.indexOf(Math.min(...top)), h = w/ratios[i];
      place(i,col*(w+gap),top[col],w,h);
      top[col] += h + tail;
    }
    height = Math.max(...top);
  } else {
    // Choose the row break closest to the requested height, then distribute its exact width.
    const target = size*.75;
    for (let first=0; first<tiles.length;) {
      let end = first+1, sum = ratios[first], h = width/sum;
      while (end<tiles.length && h>target) {
        const next = (width-(end-first)*gap)/(sum+ratios[end]);
        if (next<=0 || target-next>h-target) break;
        sum += ratios[end++];
        h = next;
      }
      if (end===tiles.length && h>target*1.3) h = target;
      let x = 0;
      for (let i=first;i<end;i++) {
        const w = h*ratios[i];
        place(i,x,height,w,h);
        x += w + gap;
      }
      height += h + tail;
      first = end;
    }
  }
  gallery.style.setProperty("--wall-height",height-rowGap+2*pad+"px");
}

function renderGallery(force = false) {
  const empty = $("#empty"), other = !$("#reset").hidden;
  empty.hidden = !!items.length;
  if (!items.length) {
    $("h2",empty).textContent = t(!session.libraries.length?"noLibs":other?"noResults":"noItems");
    $("p",empty).textContent = !session.libraries.length ? t("access") : other ? query.text : t("import");
  }
  const old = new Map(force?[]:$$(".tile",gallery).map(el=>[+el.dataset.id,el]));
  let cursor = gallery.firstElementChild;
  for (const a of items) {
    let el = old.get(a.id);
    if (el?.dataset.key !== tileKey(a)) el = tile(a);
    if (el !== cursor) gallery.insertBefore(el,cursor);
    cursor = el.nextElementSibling;
  }
  while (cursor) { const next = cursor.nextElementSibling; cursor.remove(); cursor = next; }
  arrange();
  if (audition && !audition.target.isConnected) stopAudition();
  $("#more").textContent = items.length && items.length >= total ? t("end") : "";
  updateSelection();
}
function updateSelection() {
  if (selecting) stopAudition();
  $("#select").textContent = t(selecting?"cancel":"select");
  pressed($("#select"),selecting);
  $("#selection").hidden = !selecting;
  $("#selection span").textContent = countLabel(selected.size);
  $("#batch").disabled = !selected.size;
  $("#allPage").disabled = !items.length;
  for (const el of $$(".tile",gallery)) {
    const chosen = selecting ? selected.has(+el.dataset.id) : +el.dataset.id === current?.id;
    pressed(el,chosen);
    const check = $(".checked",el);
    if (chosen && selecting && !check) {
      const badge = node("span","checked");
      badge.append(icon("check"));
      $(".media",el).append(badge);
    } else if ((!chosen || !selecting) && check) check.remove();
  }
}
let anchor = null;
function pick(id,event) {
  const asset = items.find(a=>a.id === id);
  if (!asset) return;
  if (canEdit() && (selecting || event?.ctrlKey || event?.metaKey || event?.shiftKey)) {
    if (!selecting && current) selected.add(current.id);
    selecting = true;
    const start = items.findIndex(a=>a.id === anchor);
    if (event?.shiftKey && start >= 0) {
      const end = items.indexOf(asset), ids = new Set(selected);
      items.slice(Math.min(start,end),Math.max(start,end)+1).forEach(a=>ids.add(a.id));
      if (ids.size > 200) return announce(t("tooMany"));
      selected = ids;
    } else if (selected.has(id)) selected.delete(id);
    else if (selected.size < 200) selected.add(id);
    else return announce(t("tooMany"));
    updateSelection();
    return;
  }
  anchor = id;
  if (audition?.blocked && audition.target.closest(".tile")?.dataset.id === String(id)) audition.play();
  current = asset;
  updateSelection();
  renderDetails();
  if (mobile.matches) openDialog("mobileInfo");
  else if (event?.pointerType==="touch") preview();
}
$("#select").onclick = ()=>{ selecting = !selecting; selected.clear(); updateSelection(); };
$("#allPage").onclick = ()=>{
  if (items.length > 200) return announce(t("tooMany"));
  selected = new Set(selected.size === items.length ? [] : items.map(a=>a.id));
  updateSelection();
};
function renderDetails() {
  const body = $("#details"), a = current;
  $("#actions").hidden = !a;
  body.replaceChildren();
  if (!a) {
    const hint = node("div","hint");
    hint.append(icon("panel"),node("span","",t("empty")));
    body.append(hint);
    return;
  }
  const poster = button("",preview,"poster");
  label(poster,t("preview"));
  poster.append(thumbnail(a),icon("expand"));
  body.append(poster,node("h2","",a.name));
  const rating = node("div","rating");
  for (let i=1;i<=5;i++) {
    const score = canEdit() ? button("",()=>patchOne(a,{rating:a.rating === i ? 0 : i}),"","star") : node("i");
    if (!canEdit()) score.append(icon("star"));
    label(score,a.rating===i&&canEdit()? t("unrate") : t("rating") + " " + i);
    score.classList.toggle("on",a.rating >= i);
    rating.append(score);
  }
  const favorite = canEdit() ? button("",()=>patchOne(a,{favorite:!a.favorite}),"","favorites") : node("i");
  if (!canEdit()) favorite.append(icon("favorites"));
  label(favorite,t(a.favorite && canEdit() ? "unfav" : "fav"));
  pressed(favorite,a.favorite);
  rating.append(node("span","spacer"),favorite);
  const meta = node("dl");
  function field(k,v) {
    if (!v) return;
    const dd = node("dd");
    dd.append(v);
    meta.append(node("dt","",t(k)),dd);
  }
  field("library",session.libraries.find(l=>l.id===a.library_id)?.name);
  field("folder",a.folder);
  field("ext",a.ext.toUpperCase());
  field("size",bytes(a.size));
  if (a.width && a.height) field("dimensions",a.width+" × "+a.height);
  if (a.duration) field("duration",time(a.duration));
  if (/^#[a-f\d]{6}$/i.test(a.color)) {
    const c = node("span"), swatch = node("i","swatch");
    swatch.style.backgroundColor = a.color;
    c.append(swatch,a.color);
    field("color",c);
  }
  field("modified",date(a.modified));
  field("added",date(a.added));
  if (/^https?:\/\//i.test(a.url)) {
    const link = node("a","",a.url);
    link.href = a.url;
    link.target = "_blank";
    link.rel = "noopener noreferrer";
    field("url",link);
  }
  const tags = node("div","tags");
  for (const tag of a.tags) {
    const chip = button(tag,()=>{
      closeDialog("mobileInfo");
      switchQuery({tag,untagged:false});
    },"");
    chip.title = tag;
    tags.append(chip);
  }
  if (!a.tags.length) tags.textContent = "—";
  body.append(rating,meta,node("h3","",t("tags")),tags,node("h3","",t("note")),node("p","",a.note || "—"));
  $("#edit").hidden = !canEdit();
  $("#download").href = source(a,"download");
}
function clearStage() {
  releasePlayer($("#stage video,#stage audio"));
  $("#stage").replaceChildren();
}
const currentTile = ()=>$('.tile[data-id="' + current?.id + '"]',gallery);
function preview() {
  const a = current;
  if (!a) return;
  stopAudition();
  const key = items.findIndex(row=>row.id === a.id);
  const stage = $("#stage"), zoom = $("#zoom"), box = $("#lightbox");
  const type = previewType(a);
  $("#fileTitle").textContent = a.name;
  $("#position").textContent = (query.offset+key+1) + " / " + total;
  $("#saveFile").href = source(a,"download");
  $("#before").disabled = key + query.offset <= 0;
  $("#after").disabled = key + query.offset >= total-1;
  $("#lightbox footer span").textContent = [a.ext.toUpperCase(),a.width&&a.height?a.width+" × "+a.height:"",bytes(a.size)].filter(Boolean).join("  ·  ");
  const identity = a.id + ":" + a.modified;
  if (box.open && box.dataset.asset===identity) return;
  box.dataset.asset = identity;
  clearStage();
  stage.classList.remove("full");
  zoom.hidden = type !== "img";
  label(zoom,t("original"));
  zoom.replaceChildren(icon("plus"));
  const media = node(type || "img");
  if (type === "video" || type === "audio") {
    media.controls = true;
    media.playsInline = true;
    media.autoplay = true;
  } else media.alt = a.name;
  media.onerror = ()=>{
    if (stage.firstElementChild !== media) return;
    zoom.hidden = true;
    stage.replaceChildren(node("p","hint",t("unsupported")));
  };
  stage.replaceChildren(media);
  media.src = source(a,type?"file":"thumb");
  openDialog("lightbox");
}
$("#zoom").onclick = ()=>{
  const full = $("#stage").classList.toggle("full");
  label($("#zoom"),t(full?"fit":"original"));
  $("#zoom").replaceChildren(icon(full?"minus":"plus"));
};
async function step(distance, extend = false) {
  if (pending || !items.length) return;
  stopAudition();
  const box = $("#lightbox");
  const pos = items.findIndex(a=>a.id===current?.id);
  let target = pos + distance;
  const previousOffset = query.offset;
  if (target < 0 || target >= items.length) {
    if (extend || selecting) return;
    const absolute = target + query.offset;
    if (absolute < 0 || absolute >= total) {
      if (distance <= 1 || pos < 0 || Math.floor(pos/distance)===Math.floor((items.length-1)/distance)) return;
      target = items.length-1;
    } else if (mobile.matches) {
      await refresh(false,true);
    } else {
      query.offset = Math.floor(absolute / query.limit)*query.limit;
      await refresh(true);
      if (failed) { query.offset = previousOffset; writeQuery(); return; }
      target = absolute - query.offset;
    }
  }
  const next = items[target];
  if (!next) return;
  if (extend && canEdit() && pos >= 0 && !box.open) {
    if (!selecting || !items.some(a=>a.id===anchor)) anchor = current.id;
    const start = items.findIndex(a=>a.id===anchor);
    const range = items.slice(Math.min(start,target),Math.max(start,target)+1);
    if (range.length > 200) return announce(t("tooMany"));
    selecting = true;
    selected = new Set(range.map(a=>a.id));
  } else if (!selecting) anchor = next.id;
  current = next;
  renderDetails();
  updateSelection();
  if (box.open) preview();
  const tile = currentTile();
  if (!box.open) tile?.focus({preventScroll:true});
  tile?.scrollIntoView({block:"nearest"});
}

function spatialStep(key) {
  const tile = currentTile(), index = items.findIndex(a=>a.id===current?.id);
  const vertical = key==="ArrowUp" || key==="ArrowDown";
  const sign = key==="ArrowUp" || key==="ArrowLeft" ? -1 : 1;
  if (!tile || !vertical && view==="justified") return sign;
  const here = tile.getBoundingClientRect();
  let distance = 0, best = Infinity;
  for (let i=0;i<gallery.children.length;i++) {
    if (i===index) continue;
    const rect = gallery.children[i].getBoundingClientRect();
    const dx = rect.x+rect.width/2 - (here.x+here.width/2);
    const dy = rect.y+rect.height/2 - (here.y+here.height/2);
    // Only consider the next row or column along the requested axis.
    if (vertical ? sign*dy < (rect.height+here.height)/2 : sign*dx < (rect.width+here.width)/2) continue;
    if (vertical && view==="masonry" && Math.abs(dx)>1) continue;
    const cross = vertical ? Math.abs(dx) : Math.abs(dy);
    const outside = Math.max(0,cross-(vertical ? rect.width : rect.height)/2);
    const score = Math.hypot(dx,dy) + outside*2;
    if (score<best) { best=score; distance=i-index; }
  }
  if (distance) return distance;
  if (!vertical || (sign>0 ? index===items.length-1 : index===0)) return sign;
  return 0;
}
$("#before").onclick = ()=>step(-1);
$("#after").onclick = ()=>step(1);
document.addEventListener("keydown",event=>{
  if (!session || event.ctrlKey || event.altKey || event.metaKey || event.isComposing || event.target.matches("textarea,input,[contenteditable=true]")) return;
  const box = $("#lightbox");
  if ($("dialog:modal:not(#lightbox)") && !box.matches(":modal")) return;
  if (event.key === "Escape" && (box.open || selecting)) {
    event.preventDefault();
    if (box.open) closeDialog("lightbox");
    else { selecting = false; selected.clear(); updateSelection(); }
    return;
  }
  if (event.target.matches("video,audio")) return;
  if (event.key.startsWith("Arrow")) {
    const cols = box.open || view==="list" ? 1 : getComputedStyle(gallery).gridTemplateColumns.split(" ").length;
    const distance = !box.open && variableAspect() ? spatialStep(event.key) :
      {ArrowLeft:-1, ArrowRight:1, ArrowUp:-cols, ArrowDown:cols}[event.key];
    event.preventDefault();
    if (distance) step(distance,event.shiftKey);
    return;
  }
  if (event.repeat || event.target.closest("button:not(.tile),a")) return;
  if ((event.code === "Space" || event.key==="Enter") && !selecting && !mobile.matches) {
    event.preventDefault();
    const focusedTile = event.target.closest(".tile");
    if (!box.open && focusedTile && +focusedTile.dataset.id !== current?.id) pick(+focusedTile.dataset.id);
    const player = $("#stage video,#stage audio");
    if (box.open && player && event.code === "Space") {
      if (player.paused) player.play().catch(()=>announce(t("playError")));
      else player.pause();
    } else if (box.open) closeDialog("lightbox");
    else preview();
  }
});

// Use one generation per request. An aborted search cannot replace a newer result.
async function refresh(reset = false, append = false, updating = false) {
  if (!session) return;
  if (append && (pending || !mobile.matches || items.length >= total)) return;
  pending?.abort();
  const controller = pending = new AbortController(), signal = controller.signal;
  const oldFocus = document.activeElement;
  const delayed = setTimeout(()=>{
    $("#center").setAttribute("aria-busy","true");
    if (!items.length) {
      $("#empty").hidden = true;
      gallery.replaceChildren(...Array.from({length:12},()=>node("span","skeleton")));
    }
    if (append) $("#more").textContent = t("loading");
  },300);
  writeQuery();
  failed = false;
  setError();
  try {
    let info = session;
    if (updating) info = await api("session",undefined,signal);
    if (signal.aborted) return;
    const q = {...query};
    if (mobile.matches) {
      q.offset = append ? items.length : 0;
      q.limit = reset || append ? query.limit : Math.min(500,Math.max(items.length,query.limit));
    }
    const [page,counts] = await Promise.all([
      api("search",q,signal),
      !facets || updating || facets.scope !== query.libraries.join(",")
        ? api("facets",{libraries:query.libraries},signal) : facets
    ]);
    if (signal.aborted) return;
    session = info;
    revision = info.revision;
    if (!page.items.length && page.total && q.offset >= page.total && !append) {
      query.offset = Math.floor((page.total-1)/query.limit)*query.limit;
      return refresh(true);
    }
    const keep = !reset && !append && mobile.matches && items.length > q.limit;
    const loaded = append ? [...items,...page.items] : keep ? [...page.items,...items.slice(q.limit)] : page.items;
    items = Array.from(new Map(loaded.map(a=>[a.id,a])).values()).slice(0,page.total);
    total = page.total;
    const previous = current;
    current = items.find(a=>a.id===previous?.id) || (mobile.matches ? null : items[0]);
    if (!current && $("#mobileInfo").open) closeDialog("mobileInfo");
    const ids = new Set(items.map(a=>a.id));
    selected = new Set([...selected].filter(id=>ids.has(id)));
    if (reset || counts !== facets || !$("#folders").childElementCount) {
      facets = counts;
      facets.scope = query.libraries.join(",");
      renderNav();
    }
    renderHeader();
    renderGallery();
    if (reset || !previous || !current || previous.id !== current.id || previous.revision !== current.revision || previous.color !== current.color) {
      const position = $("#details").scrollTop;
      renderDetails();
      if (!reset && previous?.id===current?.id) $("#details").scrollTop = position;
    }
    if ($("#lightbox").open && !reset) current ? preview() : closeDialog("lightbox");
    if (reset) viewport.scrollTop = 0;
    if (oldFocus?.classList.contains("tile") && !oldFocus.isConnected && !$("dialog[open]")) {
      const el = $('.tile[data-id="' + current?.id + '"]',gallery);
      (el || viewport).focus({preventScroll:true});
    }
  } catch (e) {
    if (!signal.aborted && session) {
      failed = true;
      $$(".skeleton",gallery).forEach(el=>el.remove());
      setError(errorText(e.status));
      if (append) $("#more").replaceChildren(button(t("retry"),()=>refresh(false,true)));
      if (e.status === 403 || e.status === 400) {
        $("#reset").hidden = false;
        $("#empty").hidden = false;
        $("#empty h2").textContent = t(e.status===403?"forbidden":"bad");
        $("#empty p").textContent = t("access");
      }
    }
  } finally {
    clearTimeout(delayed);
    if (pending === controller) {
      pending = null;
      $("#center").removeAttribute("aria-busy");
    }
  }
}
$("#refresh").onclick = $("#network button").onclick = ()=>refresh(false,false,true);
viewport.addEventListener("scroll",()=>{
  if (mobile.matches && !failed && viewport.scrollTop+viewport.clientHeight>viewport.scrollHeight-320) refresh(false,true);
},{passive:true});
let pull;
viewport.addEventListener("touchstart",e=>{pull = !viewport.scrollTop ? e.touches[0].clientY : null;},{passive:true});
viewport.addEventListener("touchend",e=>{
  if (mobile.matches && pull !== null && e.changedTouches[0].clientY - pull > 88 && !pending) refresh(false,false,true);
  pull = null;
},{passive:true});
let polling = false;
async function poll() {
  if (!session || pending || polling || saving || document.hidden) return;
  const stamp = generation;
  polling = true;
  try {
    const latest = await api("revision");
    if (stamp !== generation || !session || pending || $("dialog[open]") || $("#folders").contains(document.activeElement) && document.activeElement.matches("input")) return;
    if (latest.revision !== revision || failed) await refresh(false,false,true);
  } catch (e) {
    if (stamp === generation && session) { failed = true; setError(errorText(e.status)); }
  } finally { polling = false; }
}
setInterval(poll,4000);
document.addEventListener("visibilitychange",poll);


async function patchOne(asset,patch) {
  if (saving || !canEdit()) return;
  const stamp = generation;
  const buttons = $$(".rating button");
  saving = true;
  buttons.forEach(b=>b.disabled = true);
  try {
    await api("assets",{ids:[asset.id],patch:{...patch,expected_revision:asset.revision}},undefined,"PATCH");
    if (stamp !== generation) return;
    announce(t("saved"));
    await refresh(false,false,true);
  } catch (e) {
    if (stamp !== generation) return;
    if (e.status === 409) await refresh(false,false,true);
    setError(errorText(e.status,true));
  } finally {
    if (stamp === generation) saving = false;
    buttons.forEach(b=>b.disabled = false);
  }
}
let editing, editIds;
const tagsOf = text=>[...new Set(text.split(/[,，\r\n]+/).map(s=>s.trim()).filter(Boolean))];
function validate(el, batch) {
  const v = el.value.trim();
  let key = "";
  if (el.name === "name" && (!v || /[\\/]/.test(v))) key = "invalidName";
  if (el.name === "tags") {
    const tags = tagsOf(v);
    if (tags.length>100 || tags.some(s=>[...s].length>96) || batch && !tags.length) key = "tagLimit";
  }
  if (el.name === "url" && v && (!/^https?:\/\//.test(v) || el.validity.typeMismatch)) key = "invalidURL";
  el.setAttribute("aria-invalid",String(!!key));
  $("#error-"+el.name).textContent = t(key);
  return !key;
}
function editDialog(asset, ids) {
  if (!canEdit() || saving) return;
  editing = asset;
  editIds = ids;
  dirty = false;
  $("#conflict").hidden = true;
  $("#saveError").textContent = "";
  $("#editTitle").textContent = asset ? t("edit") : t("addTags") + " · " + countLabel(ids.length);
  const fields = $("#fields");
  fields.replaceChildren();
  const limits = {name:255,folder:512,url:2048,note:16384};
  for (const key of asset ? ["name","tags","folder","url","note"] : ["tags"]) {
    const block = node("div","field-row"), caption = node("label","",t(key));
    const input = node(["note","tags"].includes(key)?"textarea":"input");
    const size = node("small");
    if (key === "url") input.type = "url";
    input.name = key;
    input.id = "edit-"+key;
    input.autocomplete = "off";
    caption.htmlFor = input.id;
    caption.append(size);
    if (limits[key]) input.maxLength = limits[key];
    if (key === "tags") input.placeholder = t("tagHint");
    input.value = asset ? key === "tags" ? asset.tags.join(", ") : asset[key] : "";
    input.dataset.original = input.value;
    const count = ()=>size.textContent = key === "tags" ? tagsOf(input.value).length + " / 100" : input.value.length + " / " + limits[key];
    count();
    input.oninput = e=>{
      if (e.isComposing) return;
      count();
      dirty = $$("input,textarea",fields).some(el=>el.value!==el.dataset.original);
      if (input.getAttribute("aria-invalid")==="true") validate(input,!asset);
    };
    input.onblur = ()=>validate(input,!asset);
    const error = node("small");
    error.id = "error-"+key;
    error.setAttribute("role","alert");
    input.setAttribute("aria-describedby",error.id);
    block.append(caption,input,error);
    fields.append(block);
  }
  if (!asset) fields.append(node("small","",t("addHint")));
  openDialog("editor");
}
$("#edit").onclick = ()=>editDialog(current,[current.id]);
$("#batch").onclick = ()=>editDialog(null,[...selected]);
$("#abandon").onclick = ()=>{
  dirty = false;
  closeDialog("discard");
  closeDialog("editor");
};
$("#reload").onclick = async ()=>{
  if ($("#reload").disabled) return;
  busy($("#reload"),true);
  try {
    const fresh = await api("assets/"+editing.id);
    if ($("#editor").open && editing?.id===fresh.id) editDialog(fresh,[fresh.id]);
  } catch (e) { $("#saveError").textContent = errorText(e.status); }
  finally { busy($("#reload"),false); }
};
$("#editorForm").onsubmit = async event=>{
  event.preventDefault();
  if (saving || !canEdit()) return;
  const inputs = $$("#fields input,#fields textarea");
  const invalid = inputs.filter(el=>!validate(el,!editing));
  if (invalid.length) { invalid[0].focus(); return; }
  if (!dirty) { closeDialog("editor"); return; }
  const patch = {};
  for (const el of inputs) {
    if (el.dataset.original === el.value) continue;
    if (el.name==="tags") patch[editing?"tags":"add_tags"] = tagsOf(el.value);
    else patch[el.name] = el.name==="note" ? el.value : el.value.trim();
  }
  if (editing) patch.expected_revision = editing.revision;
  const stamp = generation;
  saving = true;
  $("#saveError").textContent = "";
  busy($("#commit"),true);
  inputs.forEach(el=>el.disabled = true);
  try {
    await api("assets",{ids:editIds,patch},undefined,"PATCH");
    if (stamp !== generation) return;
    dirty = saving = false;
    closeDialog("editor");
    if (!editing) { selecting = false; selected.clear(); }
    announce(t("saved"));
    await refresh(false,false,true);
  } catch (e) {
    if (stamp !== generation) return;
    if (e.status===409) $("#conflict").hidden = false;
    else $("#saveError").textContent = errorText(e.status,true);
  } finally {
    if (stamp === generation) saving = false;
    inputs.forEach(el=>el.disabled = false);
    busy($("#commit"),false);
  }
};

// Transfers are serial so large media files never need to be buffered in JS memory.
const extensions = "jpg jpeg png gif webp bmp avif mp4 m4v mov webm mkv mp3 wav ogg oga ogv opus flac m4a".split(" ");
const files = $("#files"), queue = [], send = $("#send");
let destination, uploading = false, activeUpload;
files.accept = extensions.map(ext=>"."+ext).join(",");
function clearQueue() {
  queue.forEach(item=>{if (item.url) URL.revokeObjectURL(item.url);});
  queue.length = 0;
  $("#queue").replaceChildren();
  send.disabled = true;
}
function cancelUploads() {
  uploading = false;
  activeUpload?.abort();
  activeUpload = undefined;
}
function transferControls() {
  send.disabled = !uploading && !queue.some(item=>item.ready && !item.done);
  send.textContent = t(uploading?"stop":"send");
  $("#drop").disabled = uploading;
  $$("#transfer [data-close]").forEach(el=>el.disabled = uploading);
  $$("#destinations button").forEach(el=>el.disabled = uploading || queue.some(item=>item.done));
  for (const item of queue) {
    item.remove.disabled = uploading;
    item.retry.disabled = uploading;
  }
}
function addFiles(picked) {
  if (uploading || !session?.upload) return;
  for (const file of picked) {
    const ext = file.name.split(".").pop().toLowerCase();
    const row = node("div","queued"), status = node("small"), title = node("div","ellipsis",file.name);
    title.title = file.name;
    const problem = !extensions.includes(ext) ? "typeError" : !file.size || file.size>2**31 ? "sizeError" : "";
    const item = {file,ready:!problem,status,done:false};
    status.textContent = problem ? t(problem) : bytes(file.size);
    if (problem) status.classList.add("danger");
    if (!problem && /^(jpg|jpeg|png|webp|gif|bmp|avif)$/.test(ext) && file.size < 32*1024*1024) {
      const img = node("img");
      item.url = URL.createObjectURL(file);
      img.alt = "";
      img.onerror = ()=>img.replaceWith(icon("image"));
      img.src = item.url;
      row.append(img);
    } else row.append(icon("document"));
    const info = node("div","file-info");
    info.append(title,status);
    item.retry = button(t("retry"),()=>upload([item]));
    item.retry.hidden = true;
    item.remove = button("",()=>{
      if (item.url) URL.revokeObjectURL(item.url);
      queue.splice(queue.indexOf(item),1);
      row.remove();
      transferControls();
    },"icon","close");
    label(item.remove,t("remove"));
    row.append(info,item.retry,item.remove);
    $("#queue").append(row);
    queue.push(item);
  }
  transferControls();
}
$("#upload").onclick = ()=>{
  if (!session?.upload || !session.libraries.length) return;
  destination = query.libraries.find(id=>session.libraries.some(lib=>lib.id===id)) || session.libraries[0].id;
  function chooseLibrary() {
    const buttons = session.libraries.map(lib=>{
      const b = button(lib.name,()=>{ destination=lib.id; chooseLibrary(); },"");
      pressed(b,lib.id===destination);
      return b;
    });
    $("#destinations").replaceChildren(...buttons);
  }
  chooseLibrary();
  $("#limits").textContent = t("limit") + " · " + extensions.join(", ");
  transferControls();
  openDialog("transfer");
};
$("#drop").onclick = ()=>files.click();
files.onchange = ()=>{ addFiles(files.files); files.value = ""; };
const drop = $("#drop");
drop.ondragover = event=>{
  if (!uploading && event.dataTransfer.types.includes("Files")) {
    event.preventDefault();
    drop.classList.add("dragging");
  }
};
drop.ondragleave = ()=>drop.classList.remove("dragging");
drop.ondrop = event=>{
  event.preventDefault();
  drop.classList.remove("dragging");
  addFiles(event.dataTransfer.files);
};
function transfer(item) {
  return new Promise(resolve=>{
    const xhr = activeUpload = new XMLHttpRequest();
    const params = new URLSearchParams({library_id:destination,name:item.file.name});
    xhr.open("POST","/api/upload?"+params);
    xhr.responseType = "json";
    xhr.upload.onprogress = e=>{
      const amount = e.lengthComputable ? Math.floor(e.loaded/e.total*100) : 0;
      item.status.textContent = amount===100 ? t("processing") : t("sending") + (amount?" " + amount + "%":"");
    };
    xhr.onloadend = ()=>{
      item.done = xhr.status===200 && typeof xhr.response?.imported === "boolean";
      item.status.textContent = item.done ? t(xhr.response.imported?"done":"duplicate") : errorText(xhr.status,true);
      item.status.classList.toggle("danger",!item.done);
      item.retry.hidden = item.done;
      if (xhr.status===401 && activeUpload===xhr) signOut(t("expired"));
      resolve();
    };
    item.retry.hidden = true;
    item.status.textContent = t("sending");
    xhr.send(item.file);
  });
}
async function upload(entries) {
  if (uploading || !session?.upload) return;
  const stamp = generation;
  uploading = true;
  transferControls();
  for (const item of entries) {
    if (!uploading || stamp !== generation) break;
    if (item.ready && !item.done) await transfer(item);
  }
  if (stamp !== generation) return;
  uploading = false;
  activeUpload = undefined;
  transferControls();
  await refresh(false,false,true);
}
send.onclick = ()=>uploading ? cancelUploads() : upload(queue);

api("session").then(connect).catch(e=>signOut(e.status===401?"":errorText(e.status)));
