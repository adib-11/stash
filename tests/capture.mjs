import assert from "node:assert/strict";

const event = () => ({ addListener(fn) { this.fire = fn; } });
const tab = {id:1,windowId:2,url:"https://example.org/",title:"Read"};
let active=tab, screenshots=true, images=0, scripts=0, badge;
const sent=[];
const chrome = {
  action:{onClicked:event(),setTitle(){},setBadgeText({text}){badge=text;}},
  contextMenus:{onClicked:event()},
  storage:{local:{get:()=>({screenshots}),set:v=>{screenshots=v.screenshots;}}},
  runtime:{onInstalled:event(),sendNativeMessage(_,item){sent.push(item);return {};}},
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
console.log("Capture checks passed");
