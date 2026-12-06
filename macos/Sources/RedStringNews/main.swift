// Red String News for macOS: start-up (spec/ui.md §3) and the window (§4.1, §4.2).
import AppKit
import RedStringUI
import SwiftUI

enum CrashLog {
    nonisolated(unsafe) static var folder = ""

    /// Appends `{local time ISO 8601 to seconds}\n{full exception text}\n\n` to crash.log; IO errors ignored.
    static func write(_ text: String) {
        guard !folder.isEmpty else { return }
        let entry = str("app.crashLog.entry", ["timestampIsoLocal": Fmt.isoLocalSeconds(), "exception": text])
        let path = (folder as NSString).appendingPathComponent("crash.log")
        guard let data = entry.data(using: .utf8) else { return }
        if let h = FileHandle(forWritingAtPath: path) {
            h.seekToEndOfFile()
            h.write(data)
            try? h.close()
        } else {
            try? data.write(to: URL(fileURLWithPath: path))
        }
    }
}

@MainActor
final class AppDelegate: NSObject, NSApplicationDelegate, NSWindowDelegate {
    var window: NSWindow!
    var app: AppModel!
    var tray: TrayController!
    var quitting = false
    var askedUnlock = false

    func applicationDidFinishLaunching(_ notification: Notification) {
        // 1. Crash log first.
        NSSetUncaughtExceptionHandler { e in
            CrashLog.write("\(e.name.rawValue): \(e.reason ?? "")\n\(e.callStackSymbols.joined(separator: "\n"))")
        }
        // 2. Newsroom folder.
        let env = ProcessInfo.processInfo.environment["REDSTRING_HOME"] ?? ""
        let root = env.isEmpty
            ? (NSSearchPathForDirectoriesInDomains(.applicationSupportDirectory, .userDomainMask, true).first ?? NSHomeDirectory() + "/Library/Application Support")
                + "/RedStringNews"
            : env
        try? FileManager.default.createDirectory(atPath: root, withIntermediateDirectories: true)
        CrashLog.folder = root
        Fonts.register()
        // 3. Pending restore and encryption change before anything opens the database.
        let restored = Core.applyPendingBackup(root: root)
        let protectedNote = Core.applyPendingProtection(root: root)
        // 4–5. Desk and models.
        let core = Core(root: root)
        core.activateRuntimes()
        core.context = Int(core.setting("context")) ?? 8192
        core.gpuLayers = Int(core.setting("gpu-layers"))
        core.projector = ModelsState.projectorSetting(core, core.setting("model"))
        app = AppModel(core: core)
        // A new newsroom opens on the fictional sample; one with work is caught up (guide.md 1, 2.2).
        // Never in snapshot mode, which draws the newsroom as it is.
        if !SnapshotMode.active, let sample = core.firstStart() {
            app.selectedCase = sample
            app.section = .cases
        }

        // 6. Window.
        let visible = NSScreen.main?.visibleFrame ?? NSRect(x: 0, y: 0, width: 1440, height: 900)
        var size = Layouts.windowSize(visibleWidth: Double(visible.width), visibleHeight: Double(visible.height))
        if SnapshotMode.active { size = LSize(Double(SnapshotMode.size.width), Double(SnapshotMode.size.height)) }
        window = AppWindow(contentRect: NSRect(x: 0, y: 0, width: size.width, height: size.height),
                          styleMask: [.titled, .closable, .miniaturizable, .resizable, .fullSizeContentView],
                          backing: .buffered, defer: false)
        window.title = str("app.title")
        window.titleVisibility = .hidden
        window.titlebarAppearsTransparent = true
        window.isMovableByWindowBackground = false
        window.appearance = NSAppearance(named: .darkAqua)
        window.backgroundColor = NSColor(Th.p.bg)
        window.contentMinSize = NSSize(width: Layouts.windowMinimum.width, height: Layouts.windowMinimum.height)
        window.isReleasedWhenClosed = false
        window.delegate = self
        // 7. Shell, lock overlay, menu bar extra.
        let host = NSHostingView(rootView: RootView().environmentObject(app))
        window.contentView = host
        tray = TrayController(app: app, window: window)
        app.tray = tray
        app.mainWindow = window
        app.installBoardKeys()
        buildMenu()
        // 8. Lock at start when the setting is on; Unlock is asked on first activation.
        if app.lockWanted && !SnapshotMode.active { app.lock() }
        if SnapshotMode.active { askedUnlock = true }
        // 9. Desk.
        window.center()
        window.makeKeyAndOrderFront(nil)
        placeTrafficLights()
        NSApp.activate(ignoringOtherApps: true)
        // 10. After the first frame.
        DispatchQueue.main.async { [self] in
            if !core.openError.isEmpty {
                app.notify(str("shell.work.failed.title"), core.openError, .error)
            }
            if !restored.isEmpty {
                app.notify(str("shell.startup.restored.title"),
                           str("shell.startup.restored.body", ["fileName": (restored as NSString).lastPathComponent]))
            }
            if !SnapshotMode.active { app.startUpdates() }
            if !protectedNote.isEmpty {
                app.notify(str("shell.startup.encryption.title"), protectedNote,
                           protectedNote.contains("could not") ? .warning : .success)
            }
        }
        // 11. Timer.
        if SnapshotMode.active {
            window.setContentSize(SnapshotMode.size)
            SnapshotMode.run(app: app, window: window)
        } else {
            app.startTimer()
        }
    }

    func applicationDidBecomeActive(_ notification: Notification) {
        if app.locked && !askedUnlock && !tray.hidden {
            askedUnlock = true
            Task { await app.unlock() }
        }
    }

    func applicationShouldHandleReopen(_ sender: NSApplication, hasVisibleWindows flag: Bool) -> Bool {
        if tray.hidden { tray.showFromTray() }
        return true
    }

    func applicationShouldTerminateAfterLastWindowClosed(_ sender: NSApplication) -> Bool { false }

    func applicationShouldTerminate(_ sender: NSApplication) -> NSApplication.TerminateReply {
        quitting = true
        app.shutDown()
        return .terminateNow
    }

    // MARK: closing and minimizing hide to the menu bar (§4.13)

    func windowShouldClose(_ sender: NSWindow) -> Bool {
        if !quitting && tray.closeHides {
            tray.hideToTray()
            return false
        }
        NSApp.terminate(nil)
        return false
    }

    func windowDidMiniaturize(_ notification: Notification) {
        if tray.minimizeHides { tray.hideToTray() }
    }

    func windowDidResize(_ notification: Notification) { placeTrafficLights() }
    func windowDidBecomeKey(_ notification: Notification) { placeTrafficLights() }
    func windowDidEnterFullScreen(_ notification: Notification) { app.windowFullScreenChanged(entered: true) }
    func windowDidExitFullScreen(_ notification: Notification) {
        placeTrafficLights()
        app.windowFullScreenChanged(entered: false)
    }

    /// Traffic lights stay at their standard place on the left, centred in the 44-point strip.
    func placeTrafficLights() {
        guard let window, !window.styleMask.contains(.fullScreen),
              let close = window.standardWindowButton(.closeButton),
              let container = close.superview?.superview else { return }
        var f = container.frame
        f.size.height = 44
        f.origin.y = window.frame.height - 44
        container.frame = f
        for kind: NSWindow.ButtonType in [.closeButton, .miniaturizeButton, .zoomButton] {
            guard let b = window.standardWindowButton(kind) else { continue }
            b.setFrameOrigin(NSPoint(x: b.frame.origin.x, y: (44 - b.frame.height) / 2))
        }
    }

    // MARK: menu

    func buildMenu() {
        let main = NSMenu()
        let appItem = NSMenuItem()
        main.addItem(appItem)
        let appMenu = NSMenu()
        let name = str("app.title")
        appMenu.addItem(withTitle: "About \(name)", action: #selector(NSApplication.orderFrontStandardAboutPanel(_:)), keyEquivalent: "")
        appMenu.addItem(.separator())
        appMenu.addItem(withTitle: "Hide \(name)", action: #selector(NSApplication.hide(_:)), keyEquivalent: "h")
        appMenu.addItem(.separator())
        appMenu.addItem(withTitle: "Quit \(name)", action: #selector(NSApplication.terminate(_:)), keyEquivalent: "q")
        appItem.submenu = appMenu

        let editItem = NSMenuItem()
        main.addItem(editItem)
        let edit = NSMenu(title: "Edit")
        edit.addItem(withTitle: "Undo", action: Selector(("undo:")), keyEquivalent: "z")
        edit.addItem(withTitle: "Redo", action: Selector(("redo:")), keyEquivalent: "Z")
        edit.addItem(.separator())
        edit.addItem(withTitle: "Cut", action: #selector(NSText.cut(_:)), keyEquivalent: "x")
        edit.addItem(withTitle: "Copy", action: #selector(NSText.copy(_:)), keyEquivalent: "c")
        edit.addItem(withTitle: "Paste", action: #selector(NSText.paste(_:)), keyEquivalent: "v")
        edit.addItem(withTitle: "Select All", action: #selector(NSText.selectAll(_:)), keyEquivalent: "a")
        editItem.submenu = edit

        let windowItem = NSMenuItem()
        main.addItem(windowItem)
        let win = NSMenu(title: "Window")
        win.addItem(withTitle: "Minimize", action: #selector(NSWindow.performMiniaturize(_:)), keyEquivalent: "m")
        win.addItem(withTitle: "Close", action: #selector(NSWindow.performClose(_:)), keyEquivalent: "w")
        windowItem.submenu = win
        NSApp.windowsMenu = win
        NSApp.mainMenu = main
    }
}

let application = NSApplication.shared
let delegate = MainActor.assumeIsolated { AppDelegate() }
application.delegate = delegate
application.setActivationPolicy(.regular)
application.run()
