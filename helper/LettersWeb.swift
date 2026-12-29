// Draws a message's page and says where its links are. Started by Letters, once for each page:
// LettersWeb <page.html> <folder> <width> <scale>. Prints JSON.
import AppKit
import WebKit

let args = CommandLine.arguments
if args.count != 5 { exit(2) }
let html: String = (try? String(contentsOfFile: args[1], encoding: .utf8)) ?? ""
let width: Double = Double(args[3]) ?? 680
let scale: Double = Double(args[4]) ?? 2
let folder = URL(fileURLWithPath: args[2])
let tallest = 6000.0
let step = 1500.0

final class Drawer: NSObject, WKNavigationDelegate {
    let web: WKWebView
    let window: NSWindow
    var began = false

    override init() {
        let config = WKWebViewConfiguration()
        config.websiteDataStore = .nonPersistent()
        config.defaultWebpagePreferences.allowsContentJavaScript = false
        config.suppressesIncrementalRendering = true
        let frame = NSRect(x: 0, y: 0, width: width, height: 800)
        web = WKWebView(frame: frame, configuration: config)
        window = NSWindow(contentRect: frame, styleMask: [.borderless], backing: .buffered, defer: false)
        super.init()
        web.appearance = NSAppearance(named: .aqua)
        window.contentView = web
        web.navigationDelegate = self
        web.loadHTMLString(html, baseURL: nil)
    }

    // Only the page itself loads. Nothing in it can go anywhere else.
    func webView(_ w: WKWebView, decidePolicyFor action: WKNavigationAction, decisionHandler: @escaping (WKNavigationActionPolicy) -> Void) {
        decisionHandler(began ? .cancel : .allow)
        began = true
    }

    func webView(_ w: WKWebView, didFinish navigation: WKNavigation!) { Task { @MainActor in await draw() } }
    func webView(_ w: WKWebView, didFail navigation: WKNavigation!, withError error: Error) { exit(3) }
    func webView(_ w: WKWebView, didFailProvisionalNavigation navigation: WKNavigation!, withError error: Error) { exit(3) }

    @MainActor func draw() async {
        let measure = "Math.max(document.body.scrollHeight, document.documentElement.getBoundingClientRect().height)"
        guard let full = try? await web.evaluateJavaScript(measure) as? Double else { exit(4) }
        let height = min(max(full.rounded(.up), 20), tallest)
        web.setFrameSize(NSSize(width: width, height: height))
        window.setContentSize(NSSize(width: width, height: height))
        try? await Task.sleep(nanoseconds: 150_000_000)
        let find = """
        Array.from(document.querySelectorAll('a[href]')).slice(0, 400).flatMap(a =>
          Array.from(a.querySelectorAll('img').length ? [a, ...a.querySelectorAll('img')] : [a]).flatMap(e => Array.from(e.getClientRects()))
            .filter(r => r.width > 3 && r.height > 3).map(r => ({x: r.x, y: r.y, w: r.width, h: r.height, url: a.href})))
        """
        let links = (try? await web.evaluateJavaScript(find)) as? [[String: Any]] ?? []
        var tiles: [[String: Any]] = []
        var y = 0.0
        while y < height {
            let h = min(step, height - y)
            let config = WKSnapshotConfiguration()
            config.rect = NSRect(x: 0, y: y, width: width, height: h)
            config.snapshotWidth = NSNumber(value: width)
            guard let shot = try? await web.takeSnapshot(configuration: config) else { exit(5) }
            let (pw, ph) = (Int(width * scale), Int((h * scale).rounded()))
            var bytes = [UInt8](repeating: 255, count: pw * ph * 4)
            let drawn = bytes.withUnsafeMutableBytes { b -> Bool in
                guard let c = CGContext(data: b.baseAddress, width: pw, height: ph, bitsPerComponent: 8, bytesPerRow: pw * 4,
                                        space: CGColorSpace(name: CGColorSpace.sRGB)!, bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue)
                else { return false }
                NSGraphicsContext.saveGraphicsState()
                NSGraphicsContext.current = NSGraphicsContext(cgContext: c, flipped: false)
                shot.draw(in: NSRect(x: 0, y: 0, width: pw, height: ph))
                NSGraphicsContext.restoreGraphicsState()
                return true
            }
            let name = "tile\(tiles.count).rgba"
            guard drawn, (try? Data(bytes).write(to: folder.appendingPathComponent(name))) != nil else { exit(6) }
            tiles.append(["file": name, "width": pw, "height": ph])
            y += h
        }
        let said: [String: Any] = ["height": height, "cut": full > tallest, "tiles": tiles, "links": links]
        FileHandle.standardOutput.write(try! JSONSerialization.data(withJSONObject: said))
        exit(0)
    }
}

let app = NSApplication.shared
app.setActivationPolicy(.prohibited)
let drawer = Drawer()
DispatchQueue.main.asyncAfter(deadline: .now() + 25) { exit(7) }
app.run()
