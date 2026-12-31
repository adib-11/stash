import assert from "node:assert/strict";

const event = () => ({ addListener(fn) { this.fire = fn; }, removeListener(fn) { assert.equal(this.fire, fn); delete this.fire; } });
const tab = {id:1,windowId:2,url:"https://example.org/",title:"Read"};
let active=tab, screenshots=true, details=false, images=0, scripts=0, badge;
const sent=[], opened=[];
let session;
const chrome = {
  action:{onClicked:event(),setTitle(){},setBadgeText({text}){badge=text;}},
  contextMenus:{onClicked:event(),update(){}},
  storage:{local:{get:()=>({screenshots,details}),set:v=>{({screenshots=screenshots,details=details}=v);}},
    session:{set:v=>{session=v;},remove(){session=null;}}},
  windows:{create(options){opened.push(options);}},
  runtime:{getURL:path=>"chrome-extension://stash/"+path,onInstalled:event(),sendNativeMessage(_,item){sent.push(item);return {};}},
  scripting:{executeScript(){scripts++;return [{result:"text"}];}},
  tabs:{query:()=>[active],captureVisibleTab(){images++;return "jpeg";}},
};
globalThis.chrome = chrome;
await import("../extension/save.js");
const menu=(menuItemId,extra={})=>chrome.contextMenus.onClicked.fire({menuItemId,...extra},tab);
await menu("url");
assert.deepEqual(Object.keys(sent[0]),["url"]);
await menu("selection",{selectionText:"highlight"});
assert.equal(sent[1].notes,"highlight");
assert.equal(sent[1].highlight,true);
assert.equal(scripts+images,0);
await chrome.action.onClicked.fire(tab);
assert.equal(sent[2].capture,"jpeg");
await menu("screenshots",{checked:false});
await chrome.action.onClicked.fire(tab);
assert.equal(sent[3].capture,undefined);
assert.equal(images,1);
active={...tab,url:"https://changed.org"};
await menu("url");
assert.equal(badge,"!");
await menu("screenshots",{checked:true});
active=tab;
chrome.tabs.captureVisibleTab=()=>{active={...tab,id:3};return "wrong";};
await chrome.action.onClicked.fire(tab);
assert.equal(sent.length,4);
assert.equal(badge,"!");
await chrome.action.onClicked.fire({...tab,url:"chrome://settings"});
assert.equal(sent.length,4);
await menu("selection",{selectionText:"a".repeat(12001)});
assert.equal(sent.length,4);
active=tab;
chrome.tabs.captureVisibleTab=()=>"a".repeat(11000001);
await chrome.action.onClicked.fire(tab);
assert.equal(sent.length,4);
chrome.scripting.executeScript=()=>{throw new Error("permission denied");};
await chrome.action.onClicked.fire(tab);
assert.equal(sent.length,4);
assert.equal(badge,"!");
chrome.scripting.executeScript=({func})=>[{result:func()}];
globalThis.document={querySelector:()=>({getClientRects:()=>[{}],innerText:"Unicode বাংলা"})};
globalThis.confirm=()=>false;
await menu("reader");
assert.equal(sent.length,4);
globalThis.confirm=()=>true;
await menu("reader");
assert.equal(sent[4].reader,"Unicode বাংলা");
assert.equal(sent[4].capture,undefined);
await menu("image", {srcUrl:"data:image/png,forbidden"});
assert.equal(sent.length, 5);
await menu("image", {srcUrl:"https://example.org/art.png"});
assert.deepEqual(sent[5], {url:"https://example.org/art.png"});

// Notes before saving: the finished capture waits in memory, nothing is sent yet.
await menu("details", {checked:true});
await menu("image", {srcUrl:"https://example.org/art.png"});
assert.equal(sent.length, 6);
const [[token, waiting]] = Object.entries(session);
assert.deepEqual(waiting.item, {url:"https://example.org/art.png"});
assert.equal(opened[0].url, "chrome-extension://stash/review.html#" + token);
assert.ok(!opened[0].url.includes("example.org"));
// A private page never reaches a normal window or session storage.
session = null;
badge = "";
await chrome.contextMenus.onClicked.fire({menuItemId:"url"}, {...tab, incognito:true});
assert.deepEqual([sent.length, opened.length, session, badge], [6, 1, null, "!"]);
await menu("details", {checked:false});
await menu("library");
assert.equal(opened[1].url, "chrome-extension://stash/review.html#library");
assert.equal(opened[1].incognito, false);

const { snapshot, captureTabs } = await import("../extension/tabs.js");
const source = {...tab, active:true, groupId:5, incognito:false};
const peer = {...source, active:false, id:2, url:"https://example.org/peer", title:"পড়া"};
const other = {...peer, groupId:6, id:3, url:"https://example.org/other"};
const tabs = [
  source, peer, other, {...peer, id:4},
  {...peer, url:"chrome://settings"},
  {...peer, url:"https://name:secret@example.org"},
  {...peer, url:"https://other.example.org", windowId:3},
  {...peer, url:"https://private.example.org", incognito:true},
  {...peer, url:"https://navigation.example.org", pendingUrl:"https://example.org/next"},
  {...peer, url:undefined},
];
assert.deepEqual(snapshot(tabs, source, "group"), [
  {url:source.url, title:source.title}, {url:peer.url, title:peer.title},
]);
assert.equal(snapshot(tabs, source, "window").length, 3);
assert.throws(()=>snapshot(tabs, {...source, groupId:-1}, "group"));
const groups = [{id:5, title:" Thesis "}, {id:6, title:""}];
assert.deepEqual(snapshot(tabs, source, "window", groups).map(t=>t.group), ["Thesis","Thesis",undefined]);
let granted = false, reads = 0, releases = 0;
chrome.permissions = {
  request(access) { assert.deepEqual(access, {permissions:["tabs","tabGroups"]}); return granted; },
  remove() { releases++; return true; },
};
chrome.tabGroups = {query:()=>groups};
chrome.tabs.query = ({windowId}) => { reads++; assert.equal(windowId, 2); return tabs; };
await assert.rejects(captureTabs(source, "window"), /denied/);
assert.equal(reads, 0);
granted = true;
assert.equal((await captureTabs(source, "group")).length, 2);
assert.equal(releases, 1);
await assert.rejects(captureTabs({...source, id:8}, "window"), /changed/);
await assert.rejects(captureTabs({...source, groupId:8}, "group"), /changed/);
chrome.tabs.query = () => { throw new Error("window closed"); };
await assert.rejects(captureTabs(source, "window"), /closed/);
assert.equal(releases, 4);
assert.equal(sent.length, 6);
// Synthetic MV3 worker and canvas. Never touch a browser profile or native host.
const region = () => menu("region");
const rect = { left: 10.2, top: 15, width: 30, height: 20, view: [100, 80, 2, 0, 0] };
let choose = () => rect;
let viewport = true;
let frames = 0;
let captured = () => {};
chrome.tabs.onActivated = event();
chrome.tabs.onUpdated = event();
chrome.tabs.query = () => [active];
chrome.tabs.captureVisibleTab = (windowId, options) => {
  assert.equal(windowId, tab.windowId);
  assert.equal(options.format, "png");
  frames++;
  captured();
  return "data:image/png;base64,AAAA";
};
chrome.scripting.executeScript = ({target, args}) => {
  if (!args) return [{result:choose(), documentId:"original"}];
  assert.deepEqual(target, {tabId:1, documentIds:["original"]});
  return [{result:viewport}];
};
screenshots = false;
await region();
screenshots = true;
for (const value of [null, {...rect,width:0}, {...rect,left:-1}, {...rect,width:200},
                     {...rect,left:0,top:0,width:100,height:80}]) {
  choose = () => value;
  await region();
}
choose = () => { screenshots = false; return rect; };
await region();
screenshots = true;
choose = () => { chrome.tabs.onActivated.fire({windowId:2}); return rect; };
await region();
choose = () => { active = {...tab,pendingUrl:"https://changed.org"}; return rect; };
await region();
active = tab;
choose = () => rect;
viewport = false;
await region();
viewport = true;
assert.equal(frames, 0);
captured = () => { active = {...tab,id:3}; };
await region();
active = tab;
captured = () => {};
let closed = 0, draw;
const bitmap = {width:2010,height:160,close(){closed++;}};
globalThis.createImageBitmap = async () => bitmap;
globalThis.OffscreenCanvas = class {
  constructor(w,h) { assert.deepEqual([w,h],[59,40]); }
  getContext() { return {drawImage(...args){ draw=args; }}; }
  convertToBlob() { return new Blob(["crop"], {type:"image/jpeg"}); }
};
globalThis.FileReader = class {
  async readAsDataURL(blob) {
    const bytes = await blob.text();
    this.result = "data:image/jpeg;base64," + btoa(bytes);
    this.onload();
  }
};
await region();
assert.equal(closed, 1);
assert.equal(sent.length, 6);
bitmap.width = 200;
await region();
assert.equal(closed, 2);
assert.deepEqual(draw, [bitmap,21,30,59,40,0,0,59,40]);
assert.equal(sent.length, 7);
assert.deepEqual(sent[6], {url:tab.url,title:tab.title,capture:"data:image/jpeg;base64,Y3JvcA=="});
assert.equal(chrome.tabs.onActivated.fire, undefined);
assert.equal(chrome.tabs.onUpdated.fire, undefined);
// Exercise the injected picker with synthetic DOM events, including untrusted
// page events that must not be able to authorize a screenshot.
const { selectRegion } = await import("../extension/region.js");
let dialog, removed = 0;
class Element {
  style = {};
  listeners = {};
  addEventListener(key, fn) { this.listeners[key] = fn; }
  append() {}
  setAttribute() {}
  attachShadow() { return new Element(); }
  setPointerCapture() {}
  showModal() {}
  close() {}
  remove() { removed++; }
}
Object.assign(globalThis, {
  window:new Element(), innerWidth:100, innerHeight:80, devicePixelRatio:2,
  scrollX:0, scrollY:0, requestAnimationFrame:fn=>fn(),
  document:Object.assign(new Element(), {
    documentElement:new Element(),
    createElement(tag) { return tag === "dialog" ? (dialog = new Element()) : new Element(); },
  }),
});
const drag = (isTrusted, x, y) => {
  const start = {isTrusted,isPrimary:true,button:0,pointerId:1,clientX:40,clientY:35};
  dialog.listeners.pointerdown(start);
  dialog.listeners.pointerup({...start,type:"pointerup",clientX:x,clientY:y});
};
let choice = selectRegion();
drag(false,10,15);
assert.equal(removed,0);
dialog.listeners.cancel();
assert.equal(await choice,null);
choice = selectRegion();
drag(true,40,35);
assert.equal(await choice,null);
choice = selectRegion();
drag(true,10,15);
assert.deepEqual(await choice,{...rect,left:10});
assert.equal(removed,3);
// Offline presets never load a remote asset. A blocked image must not
// discard the article, and cancelled consent must not copy any pixels.
const before = sent.length;
let draws = 0;
let textReads = 0;
const picture = { complete:true, checkVisibility:()=>true, naturalWidth:2048, naturalHeight:1280 };
globalThis.document = {
  querySelector:()=>({getClientRects:()=>[{}],get innerText(){textReads++;return "<script>offline</script>";},
    querySelectorAll:()=>[{...picture,complete:false},picture,picture]}),
  createElement:()=>({
    getContext:()=>({fillRect(){},drawImage(){draws++;}}),
    toDataURL(){
      assert.equal(this.width,1024);
      if (draws===1) throw Error("blocked canvas");
      return "data:image/jpeg;base64,YWJj";
    }
  })
};
chrome.scripting.executeScript=({func,args})=>[{result:func(...args)}];
globalThis.confirm=()=>false;
await menu("complete");
assert.equal(draws,0);
assert.equal(textReads,0);
assert.equal(sent.length,before);
globalThis.confirm=()=>true;
await menu("complete");
assert.equal(draws,2);
assert.equal(textReads,1);
assert.equal(sent.at(-1).reader,"<script>offline</script>");
assert.deepEqual(sent.at(-1).readerImages,["YWJj"]);
await menu("research");
assert.equal(sent.length,before+1);
assert.equal(Object.values(session)[0].item.reader,"<script>offline</script>");
console.log("Capture checks passed");
