import Cocoa
import WebKit
import Vision

// This branch runs before AppKit or the web renderer starts. No requests,
// temporary screenshots, or filenames are needed for text recognition.
let mode = CommandLine.arguments.dropFirst()
if mode.first == "--pdf" {
    let page = mode.count == 1 ? 1 : (Int(mode.last ?? "") ?? 0)
    let scale: CGFloat = mode.count == 1 ? 800 : 1800
    let data = FileHandle.standardInput.readDataToEndOfFile()
    guard data.count <= 6_000_000, let provider = CGDataProvider(data: data as CFData),
          let document = CGPDFDocument(provider), !document.isEncrypted,
          page > 0, page <= document.numberOfPages, let first = document.page(at: page) else { exit(1) }
    let box = first.getBoxRect(.cropBox)
    guard box.width.isFinite, box.height.isFinite, box.width > 0, box.height > 0 else { exit(1) }
    let rotated = first.rotationAngle % 180 != 0
    let aspect = rotated ? box.height / box.width : box.width / box.height
    guard (0.02...50).contains(aspect) else { exit(1) }
    let w = Int(min(scale, scale * aspect)), h = Int(min(scale, scale / aspect))
    guard let context = CGContext(data: nil, width: w, height: h, bitsPerComponent: 8,
          bytesPerRow: 0, space: CGColorSpaceCreateDeviceRGB(),
          bitmapInfo: CGImageAlphaInfo.noneSkipLast.rawValue) else { exit(1) }
    let rect = CGRect(x: 0, y: 0, width: w, height: h)
    context.setFillColor(gray: 1, alpha: 1)
    context.fill(rect)
    context.concatenate(first.getDrawingTransform(.cropBox, rect: rect, rotate: 0, preserveAspectRatio: true))
    context.drawPDFPage(first)
    guard let image = context.makeImage(),
          let jpeg = NSBitmapImageRep(cgImage: image).representation(using: .jpeg, properties: [.compressionFactor: 0.9])
          else { exit(1) }
    FileHandle.standardOutput.write(jpeg)
    exit(0)
}
if mode.elementsEqual(["--picture"]) {
    // Both models ship with macOS. Nothing is downloaded.
    let imageData = FileHandle.standardInput.readDataToEndOfFile()
    guard !imageData.isEmpty, imageData.count <= 2_000_000 else { exit(1) }
    let labels = VNClassifyImageRequest(), features = VNGenerateImageFeaturePrintRequest()
    features.imageCropAndScaleOption = .scaleFill
    do {
        try VNImageRequestHandler(data: imageData, options: [:]).perform([labels, features])
        guard let vector = features.results?.first, vector.elementType == .float else { exit(1) }
        // Prefer few reliable labels over many guesses.
        print((labels.results ?? []).filter { $0.hasMinimumRecall(0.01, forPrecision: 0.9) }
            .prefix(20).map { $0.identifier.replacingOccurrences(of: "_", with: " ") }.joined(separator: ", "))
        print(vector.data.base64EncodedString())
        exit(0)
    } catch { exit(1) }
}
if mode.elementsEqual(["--ocr"]) {
    let imageData = FileHandle.standardInput.readDataToEndOfFile()
    guard !imageData.isEmpty, imageData.count <= 2_000_000 else { exit(1) }
    let request = VNRecognizeTextRequest()
    request.recognitionLevel = .accurate
    request.usesLanguageCorrection = false
    do {
        try VNImageRequestHandler(data: imageData, options: [:]).perform([request])
        for observation in request.results ?? [] {
            if let text = observation.topCandidates(1).first { print(text.string) }
        }
        exit(0)
    } catch { exit(1) }
}

// Short-lived, isolated renderer. No access to the Stash webview or browser cookies.
let app = NSApplication.shared
// No Dock icon and no focus. With .prohibited, macOS treats the page as hidden inside Stash.app.
app.setActivationPolicy(.accessory)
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

// WebKit pauses animations in hidden pages, so pages that fade in would be captured blank.
// The window stays far off screen. Without this WebKit setting, capture still works as before.
let window = NSWindow(contentRect:NSRect(x:-20000,y:-20000,width:web.frame.width,height:web.frame.height),styleMask:.borderless,backing:.buffered,defer:false)
window.collectionBehavior = [.transient,.ignoresCycle]
window.contentView = web
let occlusion = NSSelectorFromString("_setWindowOcclusionDetectionEnabled:")
if web.responds(to:occlusion) {
    typealias Setter = @convention(c)(NSObject,Selector,Bool)->Void
    unsafeBitCast(web.method(for:occlusion),to:Setter.self)(web,occlusion,false)
}
window.orderBack(nil)

func fail(_ reason:String) -> Never {
    fputs(reason+"\n",stderr)
    exit(1)
}
// Every address of the host must be public. Mirrors `fetch` in main.rs.
func isPublic(_ url:URL) -> Bool {
    guard ["https","http"].contains(url.scheme ?? ""),url.port == nil,let host=url.host else {return false}
    var hints=addrinfo()
    hints.ai_socktype=SOCK_STREAM
    var list:UnsafeMutablePointer<addrinfo>?
    guard getaddrinfo(host,nil,&hints,&list) == 0 else {return false}
    defer {freeaddrinfo(list)}
    var next=list,found=false
    while let item=next {
        next=item.pointee.ai_next
        found=true
        if item.pointee.ai_family == AF_INET {
            let ip=item.pointee.ai_addr.withMemoryRebound(to:sockaddr_in.self,capacity:1){UInt32(bigEndian:$0.pointee.sin_addr.s_addr)}
            let a=ip>>24,b=(ip>>16)&255
            if a==0 || a==10 || a==127 || a>=224 || (a==169 && b==254) || (a==192 && b==168)
                || (a==172 && (16..<32).contains(b)) || (a==100 && (64..<128).contains(b)) {return false}
        } else if item.pointee.ai_family == AF_INET6 {
            // 2000::/3 is the public range. 6to4 (2002::/16) can wrap a private IPv4 address.
            let ip=item.pointee.ai_addr.withMemoryRebound(to:sockaddr_in6.self,capacity:1){withUnsafeBytes(of:$0.pointee.sin6_addr){Array($0)}}
            if ip[0]>>5 != 1 || (ip[0]==0x20 && ip[1]==0x02) {return false}
        }
    }
    return found
}
// Website rules by hostname, "*" for all others. Mirrors `follows` in enrichment.rs.
let rulesByHost=(try? JSONDecoder().decode([String:Int].self,from:Data((ProcessInfo.processInfo.environment["STASH_RULES"] ?? "").utf8))) ?? [:]
func site(_ url:URL) -> String {
    var host=(url.host ?? "").lowercased()
    if host.hasSuffix(".") {host.removeLast()}
    return host.hasPrefix("www.") && host.dropFirst(4).contains(".") ? String(host.dropFirst(4)) : host
}
func isLimited(_ to:URL) -> Bool {
    guard !post,let saved=URL(string:input),site(to) != site(saved) else {return false}
    return (rulesByHost[site(to)] ?? rulesByHost["*"] ?? 0) > 0
}
class Delegate:NSObject, WKNavigationDelegate {
    func webView(_ w:WKWebView,decidePolicyFor a:WKNavigationAction,decisionHandler decide:@escaping(WKNavigationActionPolicy)->Void){
        guard a.targetFrame?.isMainFrame == true,let url=a.request.url,["https","http"].contains(url.scheme ?? "") else {decide(.cancel);return}
        if isLimited(url) {print("limited");exit(0)}
        DispatchQueue.global().async {
            let ok=isPublic(url)
            DispatchQueue.main.async {
                if !ok {fail("Not a public address")}
                decide(.allow)
            }
        }
    }
    func webView(_ w:WKWebView,decidePolicyFor r:WKNavigationResponse,decisionHandler decide:@escaping(WKNavigationResponsePolicy)->Void){
        // An error page is not a preview of the link.
        if let code=(r.response as? HTTPURLResponse)?.statusCode,code>=400 {fail("HTTP \(code)")}
        decide(r.canShowMIMEType ? .allow : .cancel)
    }
    func webView(_ w:WKWebView,didFailProvisionalNavigation n:WKNavigation!,withError e:Error){
        let code=(e as NSError).code
        // -999: a newer navigation replaced this one.
        if code != NSURLErrorCancelled {fail("Load failed: \(code)")}
    }
}
let delegate=Delegate()
web.navigationDelegate=delegate

func isBlank(_ bitmap:NSBitmapImageRep) -> Bool {
    guard let first=bitmap.colorAt(x:2,y:2) else {return true}
    for y in stride(from:2,to:bitmap.pixelsHigh,by:6) {
        for x in stride(from:2,to:bitmap.pixelsWide,by:6) {
            guard let c=bitmap.colorAt(x:x,y:y) else {continue}
            if abs(c.redComponent-first.redComponent)+abs(c.greenComponent-first.greenComponent)+abs(c.blueComponent-first.blueComponent)>0.06 {return false}
        }
    }
    return true
}
let start=Date()
let deadline=post ? 45.0 : 60.0
var page:[String:Any]=[:]
var contentSince:Date?
func finish() -> Never {
    let keys=["title","description","text"]
    let useful=page["image"] != nil || keys.contains{!((page[$0] as? String) ?? "").isEmpty}
    guard useful else {fail("Nothing rendered")}
    page["image"]=page["image"] ?? ""
    page.removeValue(forKey:"state")
    page.removeValue(forKey:"unstyled")
    guard let data=try? JSONSerialization.data(withJSONObject:page) else {fail("Bad page data")}
    print(String(decoding:data,as:UTF8.self))
    exit(0)
}
func again() {DispatchQueue.main.asyncAfter(deadline:.now()+0.5){poll()}}
func snapshot(last:Bool) {
    // Without any words, the picture is a loading screen. A sign-in form is not the saved page.
    if page["login"] as? Bool == true || ["description","text"].allSatisfy({((page[$0] as? String) ?? "").isEmpty}) {finish()}
    let cfg=WKSnapshotConfiguration()
    if post {cfg.rect=NSRect(x:0,y:0,width:550,height:380)}
    cfg.snapshotWidth=800
    web.takeSnapshot(with:cfg){image,_ in
        if let tiff=image?.tiffRepresentation,let bitmap=NSBitmapImageRep(data:tiff),!isBlank(bitmap),
           let jpg=bitmap.representation(using:.jpeg,properties:[.compressionFactor:0.82]) {
            page["image"]=jpg.base64EncodedString()
            finish()
        }
        if last {finish()}
        again()
    }
}
let quoted=String(decoding:try! JSONEncoder().encode(url.absoluteString),as:UTF8.self)
func poll() {
    let late=Date().timeIntervalSince(start)>deadline
    web.evaluateJavaScript("""
    JSON.stringify({state:document.readyState,title:document.title.trim(),
      description:(document.querySelector('meta[name=description],meta[property="og:description"]')||{content:''}).content.trim(),
      text:(document.body?document.body.innerText:'').trim().slice(0,600),
      // Text without its style sheets looks broken, so a missing sheet means the page is not ready.
      unstyled:[...document.querySelectorAll('link[rel=stylesheet][href]')].some(l=>!l.sheet && !l.disabled && (!l.media || matchMedia(l.media).matches)),
      // A redirect that ends at a sign-in form.
      login:(u=>u.hostname.replace(/^www\\./,'')+u.pathname.replace(/\\/$/,''))(new URL(\(quoted)))!==location.hostname.replace(/^www\\./,'')+location.pathname.replace(/\\/$/,'') && (!!document.querySelector('input[type=password]') || /log-?in|sign-?in|sso|saml/i.test(location.pathname)),
      images:[...document.images].map(i=>i.src).concat([...document.querySelectorAll('video')].map(i=>i.poster),performance.getEntriesByType('resource').map(e=>e.name)).filter(u=>/^https:\\/\\/pbs\\.twimg\\.com\\/(media|ext_tw_video_thumb|amplify_video_thumb|tweet_video_thumb|card_img)\\//.test(u))})
    """){result,_ in
        if let json=result as? String,let now=try? JSONSerialization.jsonObject(with:Data(json.utf8)) as? [String:Any] {
            page=now
            if !post {page.removeValue(forKey:"images")}
            if post,let list=now["images"] as? [String],!list.isEmpty {finish()}
            if !((now["text"] as? String) ?? "").isEmpty {contentSince=contentSince ?? Date()} else {contentSince=nil}
            // Finished pages settle quickly. Slow ones, and pages with only a few words so far, get longer.
            let state=now["state"] as? String,short=((now["text"] as? String) ?? "").count<80
            let wait=post ? 12.0 : state=="loading" || now["unstyled"] as? Bool == true ? 25.0 : short ? 25.0 : state=="complete" ? 2.5 : 8.0
            if let since=contentSince,Date().timeIntervalSince(since)>=wait {snapshot(last:late);return}
        }
        if late {snapshot(last:true);return}
        again()
    }
}
// The web process may hang. Never keep the queue waiting for it.
DispatchQueue.main.asyncAfter(deadline:.now()+deadline+8){finish()}
let rules = #"""
[{"trigger": {"url-filter": ".*", "resource-type": ["media", "popup"]}, "action": {"type": "block"}}, {"trigger": {"url-filter": "^https?://localhost"}, "action": {"type": "block"}}, {"trigger": {"url-filter": "^https?://[0-9]+[.]"}, "action": {"type": "block"}}, {"trigger": {"url-filter": "^https?://[^/]+[.]local[:/]"}, "action": {"type": "block"}}, {"trigger": {"url-filter": "^https?://\\["}, "action": {"type": "block"}}]
"""#
WKContentRuleListStore.default().compileContentRuleList(forIdentifier:"StashPreview",encodedContentRuleList:rules){list,error in
 guard let list=list else {fputs(String(describing:error),stderr);exit(1)}
 config.userContentController.add(list)
 web.load(URLRequest(url:url))
 again()
}
app.run()
