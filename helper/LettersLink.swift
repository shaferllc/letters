// A small app inside Letters.app that takes what macOS hands to an app: letters:// and mailto: links,
// and results chosen in Spotlight. It passes each to Letters and ends. Letters also runs it to fill
// Spotlight's index, which belongs to whichever app opens its results.
//   LettersLink index    puts the messages on its input in Spotlight, as JSON lines
//   LettersLink clear    takes everything out again
//   LettersLink default  asks macOS to send mailto: links here
import AppKit
import CoreSpotlight

let index = CSSearchableIndex.default()

func fill() {
    guard CSSearchableIndex.isIndexingAvailable() else { exit(9) }
    var items: [CSSearchableItem] = []
    while let line = readLine() {
        guard let v = (try? JSONSerialization.jsonObject(with: Data(line.utf8))) as? [String: Any], let id = v["id"] as? String else { continue }
        let about = CSSearchableItemAttributeSet(contentType: .emailMessage)
        about.title = v["subject"] as? String
        about.displayName = about.title
        about.contentDescription = v["about"] as? String
        about.textContent = v["text"] as? String
        about.authorNames = [v["name"] as? String ?? ""]
        about.authorEmailAddresses = [v["address"] as? String ?? ""]
        about.contentCreationDate = Date(timeIntervalSince1970: v["at"] as? Double ?? 0)
        items.append(CSSearchableItem(uniqueIdentifier: id, domainIdentifier: "mail", attributeSet: about))
    }
    index.indexSearchableItems(items) { error in exit(error == nil ? 0 : 9) }
    RunLoop.main.run(until: Date(timeIntervalSinceNow: 120))
    exit(9)
}

final class Taker: NSObject, NSApplicationDelegate {
    func pass(_ link: String) {
        // …/Letters.app/Contents/Library/LettersLink.app
        let app = Bundle.main.bundleURL.deletingLastPathComponent().deletingLastPathComponent().deletingLastPathComponent()
        let how = NSWorkspace.OpenConfiguration()
        how.activates = true
        NSWorkspace.shared.openApplication(at: app, configuration: how) { _, _ in
            let run = Process()
            run.executableURL = app.appendingPathComponent("Contents/MacOS/Letters")
            run.arguments = ["link", link]
            try? run.run()
            run.waitUntilExit()
            exit(0)
        }
    }

    func application(_ application: NSApplication, open urls: [URL]) {
        if let link = urls.first { pass(link.absoluteString) }
    }

    func application(_ application: NSApplication, continue activity: NSUserActivity, restorationHandler: @escaping ([NSUserActivityRestoring]) -> Void) -> Bool {
        guard activity.activityType == CSSearchableItemActionType, let id = activity.userInfo?[CSSearchableItemActivityIdentifier] as? String else { return false }
        pass("letters://message/" + id)
        return true
    }

    func applicationDidFinishLaunching(_ notification: Notification) {
        // Opened with nothing to pass on.
        DispatchQueue.main.asyncAfter(deadline: .now() + 30) { exit(0) }
    }
}

switch CommandLine.arguments.dropFirst().first {
case "index": fill()
case "clear":
    index.deleteAllSearchableItems { error in exit(error == nil ? 0 : 9) }
    RunLoop.main.run(until: Date(timeIntervalSinceNow: 60))
    exit(9)
case "default":
    NSWorkspace.shared.setDefaultApplication(at: Bundle.main.bundleURL, toOpenURLsWithScheme: "mailto") { error in exit(error == nil ? 0 : 7) }
    RunLoop.main.run(until: Date(timeIntervalSinceNow: 120))
    exit(9)
default:
    let app = NSApplication.shared
    let taker = Taker()
    app.delegate = taker
    app.setActivationPolicy(.accessory)
    app.run()
}
