using System.Runtime.InteropServices;
using Microsoft.UI.Windowing;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using static RedString.Theme;

namespace RedString;

/// <summary>
/// The notification area. Minimizing (and, when the editor chooses, closing) hides the window
/// there so the wire, follow-ups and long investigations keep running. The icon's tooltip shows
/// what is running, finished work and notices appear as Windows notifications, and a click
/// brings the window back, behind the lock when the lock is on.
/// </summary>
public sealed partial class DeskWindow
{
    const uint TrayMessage = 0x8000 + 41; // WM_APP + 41
    const uint TrayId = 1;
    const string TraySetting = "tray-minimize";
    const string TrayCloseSetting = "tray-close";

    nint hwnd;
    nint trayIcon;
    bool inTray;
    bool quitting;
    bool trayHintShown;
    uint taskbarCreated;
    SubclassProc? trayProc;

    /// <summary>Minimizing hides to the notification area. On unless the editor turned it off.</summary>
    bool TrayOnMinimize => desk.Setting(TraySetting) != "off";

    /// <summary>Closing hides to the notification area instead of quitting. Off unless turned on.</summary>
    bool TrayOnClose => desk.Setting(TrayCloseSetting) == "on";

    void BuildTray()
    {
        hwnd = WinRT.Interop.WindowNative.GetWindowHandle(this);
        taskbarCreated = RegisterWindowMessageW("TaskbarCreated");
        trayProc = TrayWindowProc;
        SetWindowSubclass(hwnd, trayProc, 41, 0);
        AppWindow.Closing += (_, e) =>
        {
            if (quitting || !TrayOnClose)
                return;
            e.Cancel = true;
            HideToTray();
        };
    }

    void HideToTray()
    {
        if (inTray || closing)
            return;
        inTray = true;
        AddTrayIcon();
        AppWindow.Hide();
        if (LockWanted)
            Lock();
        if (!trayHintShown && desk.Setting("tray-hint") != "shown")
        {
            trayHintShown = true;
            desk.Set("tray-hint", "shown");
            Balloon("Still running", "Red String News is in the notification area. Click its icon to open it; right-click to quit.", InfoBarSeverity.Informational);
        }
    }

    void ShowFromTray()
    {
        if (!inTray)
            return;
        inTray = false;
        AppWindow.Show(true);
        if (AppWindow.Presenter is OverlappedPresenter p && p.State == OverlappedPresenterState.Minimized)
            p.Restore(true);
        Activate();
        SetForegroundWindow(hwnd);
        RemoveTrayIcon();
        if (locked)
            _ = Unlock();
    }

    /// <summary>Quits for real, even when closing normally hides to the notification area.</summary>
    void Quit()
    {
        quitting = true;
        if (inTray)
        {
            inTray = false;
            RemoveTrayIcon();
        }
        Close();
    }

    /// <summary>Called as work reports progress, so the tooltip says what is running.</summary>
    void TrayStatus(string s)
    {
        if (inTray)
            ModifyTray(NIF_TIP, TrayTip(s), "", "", 0);
    }

    string TrayTip(string? status = null)
    {
        var tip = "Red String News";
        if (active != null && !string.IsNullOrWhiteSpace(status ?? this.status.Text))
            tip += " — " + (status ?? this.status.Text);
        return tip.Length > 127 ? tip[..126] + "…" : tip;
    }

    /// <summary>A Windows notification from the tray icon, while the window is hidden.</summary>
    void Balloon(string title, string message, InfoBarSeverity severity)
    {
        if (!inTray)
            return;
        uint flags = severity switch
        {
            InfoBarSeverity.Error => NIIF_ERROR,
            InfoBarSeverity.Warning => NIIF_WARNING,
            InfoBarSeverity.Informational => NIIF_INFO,
            _ => NIIF_USER,
        };
        ModifyTray(NIF_INFO, "", TrayClip(title, 63), TrayClip(message, 255), flags);
    }

    static string TrayClip(string s, int max) => s.Length <= max ? s : s[..(max - 1)] + "…";

    void AddTrayIcon()
    {
        if (trayIcon == 0)
        {
            var dpi = GetDpiForWindow(hwnd);
            var size = GetSystemMetricsForDpi(49 /* SM_CXSMICON */, dpi);
            trayIcon = LoadImageW(0, Path.Combine(AppContext.BaseDirectory, "Assets", "newsroom.ico"), 1 /* IMAGE_ICON */, size, size, 0x10 /* LR_LOADFROMFILE */);
        }
        var data = Data(NIF_MESSAGE | NIF_ICON | NIF_TIP);
        data.uCallbackMessage = TrayMessage;
        data.hIcon = trayIcon;
        data.szTip = TrayTip();
        Shell_NotifyIconW(NIM_ADD, ref data);
    }

    void RemoveTrayIcon()
    {
        var data = Data(0);
        Shell_NotifyIconW(NIM_DELETE, ref data);
    }

    void ModifyTray(uint flags, string tip, string infoTitle, string info, uint infoFlags)
    {
        var data = Data(flags);
        data.szTip = tip;
        data.szInfoTitle = infoTitle;
        data.szInfo = info;
        data.dwInfoFlags = infoFlags;
        if ((infoFlags & NIIF_USER) != 0)
            data.hBalloonIcon = trayIcon;
        Shell_NotifyIconW(NIM_MODIFY, ref data);
    }

    NOTIFYICONDATAW Data(uint flags) => new()
    {
        cbSize = (uint)Marshal.SizeOf<NOTIFYICONDATAW>(),
        hWnd = hwnd,
        uID = TrayId,
        uFlags = flags,
        szTip = "",
        szInfo = "",
        szInfoTitle = "",
    };

    nint TrayWindowProc(nint window, uint msg, nint wParam, nint lParam, nuint id, nuint data)
    {
        if (msg == TrayMessage)
        {
            switch ((uint)lParam & 0xFFFF)
            {
                case 0x0202: // WM_LBUTTONUP
                case 0x0405: // NIN_BALLOONUSERCLICK
                    DispatcherQueue.TryEnqueue(ShowFromTray);
                    break;
                case 0x0205: // WM_RBUTTONUP
                case 0x007B: // WM_CONTEXTMENU
                    TrayMenu();
                    break;
            }
            return 0;
        }
        if (msg == 0x0005 /* WM_SIZE */ && wParam == 1 /* SIZE_MINIMIZED */ && !inTray && TrayOnMinimize)
            DispatcherQueue.TryEnqueue(HideToTray);
        if (msg == taskbarCreated && inTray)
            AddTrayIcon(); // Explorer restarted; the icon has to be added again.
        if (msg == 0x0082 /* WM_NCDESTROY */)
        {
            RemoveTrayIcon();
            if (trayIcon != 0)
                DestroyIcon(trayIcon);
            trayIcon = 0;
            RemoveWindowSubclass(window, trayProc!, 41);
        }
        return DefSubclassProc(window, msg, wParam, lParam);
    }

    void TrayMenu()
    {
        var menu = CreatePopupMenu();
        AppendMenuW(menu, 0, 1, "Open Red String News");
        if (active != null)
            AppendMenuW(menu, 0, 2, "Stop what is running");
        AppendMenuW(menu, 0x800 /* MF_SEPARATOR */, 0, null);
        AppendMenuW(menu, 0, 3, "Quit");
        SetMenuDefaultItem(menu, 1, 0);
        GetCursorPos(out var at);
        // The menu only closes when clicking elsewhere if the window is in front first.
        SetForegroundWindow(hwnd);
        var chosen = TrackPopupMenu(menu, 0x0100 /* TPM_RETURNCMD */ | 0x0020 /* TPM_RIGHTBUTTON */ | 0x0008 /* TPM_BOTTOMALIGN */, at.X, at.Y, 0, hwnd, 0);
        DestroyMenu(menu);
        DispatcherQueue.TryEnqueue(() =>
        {
            switch (chosen)
            {
                case 1: ShowFromTray(); break;
                case 2: active?.Cancel(); break;
                case 3: Quit(); break;
            }
        });
    }

    UIElement TraySettings()
    {
        var minimize = new ToggleSwitch { Header = "Minimizing hides the newsroom in the notification area", IsOn = TrayOnMinimize };
        minimize.Toggled += (_, _) => desk.Set(TraySetting, minimize.IsOn ? "on" : "off");
        var close = new ToggleSwitch { Header = "Closing keeps it running there too", IsOn = TrayOnClose };
        close.Toggled += (_, _) => desk.Set(TrayCloseSetting, close.IsOn ? "on" : "off");
        return Column(6, minimize, close,
            Text("Work keeps going while it is hidden. Click the icon to bring it back; right-click it to quit. With the lock on, hiding locks it.", 12, Muted));
    }

    // ---- Win32 -----------------------------------------------------------------------

    const uint NIM_ADD = 0, NIM_MODIFY = 1, NIM_DELETE = 2;
    const uint NIF_MESSAGE = 1, NIF_ICON = 2, NIF_TIP = 4, NIF_INFO = 0x10;
    const uint NIIF_INFO = 1, NIIF_WARNING = 2, NIIF_ERROR = 3, NIIF_USER = 4;

    [StructLayout(LayoutKind.Sequential, CharSet = CharSet.Unicode)]
    struct NOTIFYICONDATAW
    {
        public uint cbSize;
        public nint hWnd;
        public uint uID;
        public uint uFlags;
        public uint uCallbackMessage;
        public nint hIcon;
        [MarshalAs(UnmanagedType.ByValTStr, SizeConst = 128)] public string szTip;
        public uint dwState;
        public uint dwStateMask;
        [MarshalAs(UnmanagedType.ByValTStr, SizeConst = 256)] public string szInfo;
        public uint uTimeoutOrVersion;
        [MarshalAs(UnmanagedType.ByValTStr, SizeConst = 64)] public string szInfoTitle;
        public uint dwInfoFlags;
        public Guid guidItem;
        public nint hBalloonIcon;
    }

    [StructLayout(LayoutKind.Sequential)]
    struct POINT { public int X, Y; }

    delegate nint SubclassProc(nint hWnd, uint msg, nint wParam, nint lParam, nuint id, nuint data);

    [DllImport("shell32.dll", CharSet = CharSet.Unicode)] static extern bool Shell_NotifyIconW(uint message, ref NOTIFYICONDATAW data);
    [DllImport("comctl32.dll")] static extern bool SetWindowSubclass(nint hWnd, SubclassProc proc, nuint id, nuint data);
    [DllImport("comctl32.dll")] static extern bool RemoveWindowSubclass(nint hWnd, SubclassProc proc, nuint id);
    [DllImport("comctl32.dll")] static extern nint DefSubclassProc(nint hWnd, uint msg, nint wParam, nint lParam);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern uint RegisterWindowMessageW(string name);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern nint LoadImageW(nint instance, string name, uint type, int cx, int cy, uint load);
    [DllImport("user32.dll")] static extern bool DestroyIcon(nint icon);
    [DllImport("user32.dll")] static extern int GetSystemMetricsForDpi(int index, uint dpi);
    [DllImport("user32.dll")] static extern nint CreatePopupMenu();
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern bool AppendMenuW(nint menu, uint flags, nuint id, string? text);
    [DllImport("user32.dll")] static extern bool SetMenuDefaultItem(nint menu, uint item, uint byPosition);
    [DllImport("user32.dll")] static extern int TrackPopupMenu(nint menu, uint flags, int x, int y, int reserved, nint hWnd, nint rect);
    [DllImport("user32.dll")] static extern bool DestroyMenu(nint menu);
    [DllImport("user32.dll")] static extern bool GetCursorPos(out POINT point);
    [DllImport("user32.dll")] static extern bool SetForegroundWindow(nint hWnd);
}
