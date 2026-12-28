import AppKit
import Foundation

final class URLHandlerDelegate: NSObject, NSApplicationDelegate {
    private var handledURL = false

    func application(_ application: NSApplication, open urls: [URL]) {
        handledURL = true
        for url in urls {
            guard url.scheme?.lowercased() == "zbx-hub" else { continue }
            let helper = (NSHomeDirectory() as NSString).appendingPathComponent(".dotfiles/bin/zbx-hub-open-in-rex")
            let process = Process()
            process.executableURL = URL(fileURLWithPath: helper)
            process.arguments = [url.absoluteString]
            var env = ProcessInfo.processInfo.environment
            let defaultPath = "/opt/homebrew/bin:/usr/local/bin:/usr/bin:/bin:/usr/sbin:/sbin"
            env["PATH"] = "\(NSHomeDirectory())/.dotfiles/bin:\(defaultPath)"
            process.environment = env
            do {
                try process.run()
                process.waitUntilExit()
            } catch {
                NSLog("ZbxHubLink failed to launch helper: %@", error.localizedDescription)
            }
        }
        DispatchQueue.main.async {
            NSApp.terminate(nil)
        }
    }

    func applicationDidFinishLaunching(_ notification: Notification) {
        // Exit promptly if launched directly without a URL event.
        DispatchQueue.main.asyncAfter(deadline: .now() + 1.0) { [weak self] in
            if self?.handledURL == false {
                NSApp.terminate(nil)
            }
        }
    }
}

let app = NSApplication.shared
app.setActivationPolicy(.accessory)
let delegate = URLHandlerDelegate()
app.delegate = delegate
app.run()
