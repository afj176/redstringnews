// Development aid, the same as the Linux app's: `REDSTRING_SNAPSHOT=out.png` renders the window to
// a PNG after a moment and exits. Inactive unless the variable is set.
//   REDSTRING_SNAPSHOT_SECTION=<n>      section n in rail order (desk, wire, memory, cases, archive, models, log)
//   REDSTRING_SNAPSHOT_SAMPLE=<tab>     loads the fictional sample and opens it on that case tab
//                                       (0 board, 1 dossier, 2 review, 3 connections, 4 hypotheses)
//   REDSTRING_SNAPSHOT_WEAK=1           the Connections filter also shows weak leads
//   REDSTRING_SNAPSHOT_MEMORY_TAB=<n>   0 search, 1 collections, 2 safekeeping, 3 packs, or the tab's name
//   REDSTRING_SNAPSHOT_MODELS_TAB=<n>
//   REDSTRING_SNAPSHOT_LOCK=1           shows the lock (never asks Touch ID)
//   REDSTRING_SNAPSHOT_DELAY=<ms>       default 2500
// The window content is 1385 × 912 points and the PNG is drawn at scale 1.
import AppKit
import RedStringUI

@MainActor
enum SnapshotMode {
    static let env = ProcessInfo.processInfo.environment
    static var path: String? {
        guard let p = env["REDSTRING_SNAPSHOT"], !p.isEmpty else { return nil }
        return p
    }
    static var active: Bool { path != nil }
    static let size = NSSize(width: 1385, height: 912)

    static func int(_ key: String) -> Int? { env[key].flatMap { Int($0) } }

    /// Puts the app in the requested state, then captures after the delay.
    static func run(app: AppModel, window: NSWindow) {
        guard let path else { return }
        if let n = int("REDSTRING_SNAPSHOT_SECTION"), n >= 0, n < Section.allCases.count {
            app.go(Section.allCases[n])
        }
        if let tab = env["REDSTRING_SNAPSHOT_SAMPLE"] {
            do {
                let id = try app.core.loadSample()
                if let i = Int(tab) {
                    app.casesState.tab = i
                    if env["REDSTRING_SNAPSHOT_WEAK"] != nil {
                        app.casesState.show(id)
                        app.casesState.linkFilter.weak = true
                    }
                    app.openCase(id)
                } else {
                    app.draw()
                }
            } catch {
                FileHandle.standardError.write("snapshot: sample failed: \(error)\n".data(using: .utf8)!)
            }
        }
        if let tab = env["REDSTRING_SNAPSHOT_MEMORY_TAB"],
           let i = Int(tab) ?? ["search", "collections", "safekeeping", "packs"].firstIndex(of: tab.lowercased()) {
            app.memory.tab = i
            app.draw()
        }
        if let i = int("REDSTRING_SNAPSHOT_MODELS_TAB") {
            app.modelsState.tab = i
            app.draw()
        }
        if env["REDSTRING_SNAPSHOT_LOCK"] != nil {
            app.lock()
        }
        let delay = int("REDSTRING_SNAPSHOT_DELAY") ?? 2500
        DispatchQueue.main.asyncAfter(deadline: .now() + .milliseconds(delay)) {
            capture(window: window, to: path)
            exit(0)
        }
    }

    static func capture(window: NSWindow, to path: String) {
        guard let view = window.contentView else { return }
        // The traffic lights live in the frame view, above the content view: draw that whole view.
        let target = view.superview ?? view
        let bounds = target.bounds
        let w = Int(bounds.width.rounded()), h = Int(bounds.height.rounded())
        FileHandle.standardError.write("snapshot: \(w)x\(h) backing \(window.backingScaleFactor)\n".data(using: .utf8)!)
        guard let rep = NSBitmapImageRep(bitmapDataPlanes: nil, pixelsWide: w, pixelsHigh: h, bitsPerSample: 8,
                                         samplesPerPixel: 4, hasAlpha: true, isPlanar: false, colorSpaceName: .deviceRGB,
                                         bytesPerRow: 0, bitsPerPixel: 0) else { return }
        rep.size = bounds.size
        target.layoutSubtreeIfNeeded()
        target.cacheDisplay(in: bounds, to: rep)
        guard let png = rep.representation(using: .png, properties: [:]) else { return }
        do {
            try png.write(to: URL(fileURLWithPath: path))
        } catch {
            FileHandle.standardError.write("snapshot: write failed: \(error)\n".data(using: .utf8)!)
        }
    }
}

/// The app window. In snapshot mode it keeps the exact size asked for, even past a small screen.
final class AppWindow: NSWindow {
    override func constrainFrameRect(_ frameRect: NSRect, to screen: NSScreen?) -> NSRect {
        if MainActor.assumeIsolated({ SnapshotMode.active }) { return frameRect }
        return super.constrainFrameRect(frameRect, to: screen)
    }
}
