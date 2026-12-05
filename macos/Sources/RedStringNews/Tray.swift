// Menu bar extra, hiding to the menu bar, system notifications (spec/ui.md §4.13) and the lock
// (LocalAuthentication, §4.9).
import AppKit
import LocalAuthentication
import RedStringUI
import UserNotifications

/// Touch ID or the login password.
struct LockController {
    var available: Bool {
        var error: NSError?
        return LAContext().canEvaluatePolicy(.deviceOwnerAuthentication, error: &error)
    }

    /// True on success; false when the person cancels; throws on other failures.
    func authenticate(reason: String) async throws -> Bool {
        do {
            return try await LAContext().evaluatePolicy(.deviceOwnerAuthentication, localizedReason: reason)
        } catch let e as LAError where e.code == .userCancel || e.code == .appCancel || e.code == .systemCancel {
            return false
        }
    }
}

@MainActor
final class TrayController: NSObject, NSMenuDelegate, UNUserNotificationCenterDelegate {
    weak var app: AppModel?
    weak var window: NSWindow?
    private var item: NSStatusItem?
    private var stopItem: NSMenuItem?
    private(set) var hidden = false
    private var tooltip = Texts.trayTooltip(status: nil)
    private var askedForNotifications = false

    init(app: AppModel, window: NSWindow) {
        self.app = app
        self.window = window
        super.init()
        if Self.canNotify { UNUserNotificationCenter.current().delegate = self }
    }

    /// System notifications need an app bundle: `swift run` starts a bare executable, where
    /// UNUserNotificationCenter throws. Notifications are left out there.
    static var canNotify: Bool {
        Bundle.main.bundleIdentifier != nil && Bundle.main.bundleURL.pathExtension == "app"
    }

    var minimizeHides: Bool { app?.core.setting("tray-minimize") != "off" }
    var closeHides: Bool { app?.core.setting("tray-close") == "on" }

    // MARK: hide and show

    /// Hide to the menu bar: add the icon, hide the window, lock if the lock is on.
    func hideToTray() {
        guard let app, let window else { return }
        addItem()
        hidden = true
        window.orderOut(nil)
        NSApp.setActivationPolicy(.accessory)
        if app.lockWanted { app.lock() }
        if app.core.setting("tray-hint") != "shown" {
            app.core.set("tray-hint", "shown")
            systemNotify(str("tray.hint.title"), str("tray.hint.body"), .informational)
        }
    }

    /// Show the window, remove the icon, and if locked start Unlock.
    func showFromTray() {
        guard let window else { return }
        NSApp.setActivationPolicy(.regular)
        if window.isMiniaturized { window.deminiaturize(nil) }
        window.makeKeyAndOrderFront(nil)
        NSApp.activate(ignoringOtherApps: true)
        hidden = false
        removeItem()
        if let app, app.locked { Task { await app.unlock() } }
    }

    private func addItem() {
        guard item == nil else { return }
        let it = NSStatusBar.system.statusItem(withLength: NSStatusItem.squareLength)
        if let button = it.button {
            let icon = NSImage(size: NSSize(width: 18, height: 18))
            if let app = NSApp.applicationIconImage {
                icon.lockFocus()
                app.draw(in: NSRect(x: 0, y: 0, width: 18, height: 18))
                icon.unlockFocus()
            }
            button.image = icon
            button.toolTip = tooltip
            button.setAccessibilityLabel(str("app.title"))
        }
        let menu = NSMenu()
        menu.delegate = self
        let open = NSMenuItem(title: str("tray.menu.open"), action: #selector(openClicked), keyEquivalent: "")
        open.target = self
        open.attributedTitle = NSAttributedString(string: str("tray.menu.open"),
                                                  attributes: [.font: NSFont.boldSystemFont(ofSize: NSFont.systemFontSize)])
        menu.addItem(open)
        let stop = NSMenuItem(title: str("tray.menu.stop"), action: #selector(stopClicked), keyEquivalent: "")
        stop.target = self
        menu.addItem(stop)
        stopItem = stop
        menu.addItem(.separator())
        let quit = NSMenuItem(title: str("tray.menu.quit"), action: #selector(quitClicked), keyEquivalent: "")
        quit.target = self
        menu.addItem(quit)
        it.menu = menu
        item = it
    }

    private func removeItem() {
        if let item { NSStatusBar.system.removeStatusItem(item) }
        item = nil
    }

    nonisolated func menuNeedsUpdate(_ menu: NSMenu) {
        MainActor.assumeIsolated {
            stopItem?.isHidden = !(app?.working ?? false)
        }
    }

    @objc func openClicked() { showFromTray() }
    @objc func stopClicked() { app?.cancelWork() }
    @objc func quitClicked() { NSApp.terminate(nil) }

    /// "Red String News" or "Red String News — {status}", at most 127 characters.
    func updateTooltip(_ status: String?) {
        tooltip = Texts.trayTooltip(status: status)
        item?.button?.toolTip = tooltip
    }

    // MARK: notifications

    /// Title cut to 63 characters, message to 255.
    func systemNotify(_ title: String, _ message: String, _ severity: Severity) {
        guard Self.canNotify else { return }
        let center = UNUserNotificationCenter.current()
        let post = {
            let content = UNMutableNotificationContent()
            content.title = Fmt.cut(title, 63)
            content.body = Fmt.cut(message, 255)
            if severity == .warning || severity == .error { content.sound = .default }
            center.add(UNNotificationRequest(identifier: UUID().uuidString, content: content, trigger: nil))
        }
        if askedForNotifications {
            post()
        } else {
            askedForNotifications = true
            center.requestAuthorization(options: [.alert, .sound]) { granted, _ in
                if granted { DispatchQueue.main.async { post() } }
            }
        }
    }

    nonisolated func userNotificationCenter(_ center: UNUserNotificationCenter, didReceive response: UNNotificationResponse,
                                            withCompletionHandler completionHandler: @escaping () -> Void) {
        Task { @MainActor [weak self] in
            self?.showFromTray()
            completionHandler()
        }
    }

    nonisolated func userNotificationCenter(_ center: UNUserNotificationCenter, willPresent notification: UNNotification,
                                            withCompletionHandler completionHandler: @escaping (UNNotificationPresentationOptions) -> Void) {
        completionHandler([.banner, .sound])
    }
}
