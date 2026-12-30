import Cocoa
import WebKit

// Short-lived, isolated renderer. No access to the Stash webview or browser cookies.
let app = NSApplication.shared
app.setActivationPolicy(.prohibited)
guard CommandLine.arguments.count == 2 else { exit(1) }
let input = CommandLine.arguments[1]
let post = !input.isEmpty && input.allSatisfy { $0.isNumber }
guard let url = URL(string: post ? "https://platform.twitter.com/embed/Tweet.html?dnt=true&lang=en&id=\(input)" : input),
      ["https","http"].contains(url.scheme ?? ""),url.host != nil else {exit(1)}
let config = WKWebViewConfiguration()
config.websiteDataStore = .nonPersistent()
config.mediaTypesRequiringUserActionForPlayback = .all
config.preferences.javaScriptCanOpenWindowsAutomatically = false
let web = WKWebView(frame:NSRect(x:0,y:0,width:post ? 550 : 1200,height:post ? 900 : 680),configuration:config)
class Delegate:NSObject, WKNavigationDelegate {
 var allowed:String?
 func webView(_ w:WKWebView,decidePolicyFor a:WKNavigationAction,decisionHandler decide:@escaping(WKNavigationActionPolicy)->Void){
    guard let u=a.request.url, ["https","http"].contains(u.scheme ?? ""),u.host == allowed,
          a.targetFrame?.isMainFrame == true else {decide(.cancel);return}
    decide(.allow)
 }
}
let delegate=Delegate()
delegate.allowed=url.host
web.navigationDelegate=delegate
var attempts=0
func poll() {
    attempts += 1
    web.evaluateJavaScript("""
    JSON.stringify({title:document.title,text:document.body.innerText.trim().slice(0,500),images:[...document.images].map(i=>i.src).concat([...document.querySelectorAll('video')].map(i=>i.poster),performance.getEntriesByType('resource').map(e=>e.name)).filter(u=>/^https:\\/\\/pbs\\.twimg\\.com\\/(media|ext_tw_video_thumb|amplify_video_thumb|tweet_video_thumb|card_img)\\//.test(u))})
    """){result,_ in
        if let data=result as? String,let obj=try? JSONSerialization.jsonObject(with:Data(data.utf8)) as? [String:Any] {
          if post {
            if let list=obj["images"] as? [String],!list.isEmpty {print(data);exit(0)}
          } else if attempts>=5, let text=obj["text"] as? String,text.count>12 {
            let cfg=WKSnapshotConfiguration()
            cfg.snapshotWidth=800
            web.takeSnapshot(with:cfg){image,_ in
              guard let tiff=image?.tiffRepresentation,let bitmap=NSBitmapImageRep(data:tiff),
                let jpg=bitmap.representation(using:.jpeg,properties:[.compressionFactor:0.82]) else {exit(1)}
              print(jpg.base64EncodedString());exit(0)
            }
            return
          }
        }
        DispatchQueue.main.asyncAfter(deadline:.now()+0.5){poll()}
    }
}
DispatchQueue.main.asyncAfter(deadline:.now() + (post ? 50 : 14)){exit(1)}
let rules = #"""
[{"trigger": {"url-filter": ".*", "resource-type": ["media", "popup"]}, "action": {"type": "block"}}, {"trigger": {"url-filter": "^https?://localhost"}, "action": {"type": "block"}}, {"trigger": {"url-filter": "^https?://[0-9]+[.]"}, "action": {"type": "block"}}, {"trigger": {"url-filter": "^https?://[^/]+[.]local[:/]"}, "action": {"type": "block"}}, {"trigger": {"url-filter": "^https?://\\["}, "action": {"type": "block"}}]
"""#
WKContentRuleListStore.default().compileContentRuleList(forIdentifier:"StashPreview",encodedContentRuleList:rules){list,error in
 guard let list=list else {fputs(String(describing:error),stderr);exit(1)}
 config.userContentController.add(list)
 web.load(URLRequest(url:url))
 DispatchQueue.main.asyncAfter(deadline:.now()+0.5){poll()}
}
app.run()
