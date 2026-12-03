using System.IO;
using System.Runtime.InteropServices;
using System.Text;
using PearUI.Native;

namespace PearUI.Core;

/// <summary>
/// Brings back an app that has "closed to the tray". With the Windows taskbar hidden its tray icon cannot be clicked, and the app's only
/// window is parked off-screen, so the Dock and the Background apps list would start the program a second time (which can show a
/// login screen, "already logged in", instead of the app). A click on the tray icon is what the user would have done: this sends it.
///
/// Only Electron apps (QQ, Discord, Slack, VS Code, WhatsApp…) are handled: each has a small hidden window of class
/// "Electron_NotifyIconHostWindow" that receives its tray icon's mouse messages. Other programs are not touched, so they still start as before.
/// </summary>
public static class TrayActivator
{
    private const string HostClass = "Electron_NotifyIconHostWindow";
    private const uint WM_APP = 0x8000, WM_LBUTTONUP = 0x0202;
    private static readonly IntPtr HWND_MESSAGE = new(-3);

    [DllImport("user32.dll", CharSet = CharSet.Unicode)]
    private static extern IntPtr FindWindowEx(IntPtr parent, IntPtr after, string cls, string title);
    [DllImport("user32.dll")] private static extern bool PostMessage(IntPtr hwnd, uint msg, IntPtr wParam, IntPtr lParam);

    /// <summary>
    /// True when the program at <paramref name="exePath"/> has a tray icon host and a click was sent to it: the caller must not start the
    /// program again. False when there is nothing to click (not running, not an Electron app), so the caller opens the program as usual.
    /// </summary>
    public static bool TryRestore(string exePath)
    {
        if (string.IsNullOrEmpty(exePath)) return false;
        try
        {
            bool sent = false;
            foreach (var host in FindHosts())
            {
                Win32.GetWindowThreadProcessId(host, out uint pid);
                string path = Win32.GetProcessPath(pid);
                if (path == null || !SameProgram(path, exePath)) continue;
                // Electron's host window gets (WM_APP + 1, wParam = the icon's number, lParam = the mouse message), the same as a real click.
                // Its icons are numbered from 1; a number it does not know is ignored.
                foreach (int id in new[] { 1, 2 })
                    sent |= PostMessage(host, WM_APP + 1, new IntPtr(id), new IntPtr(WM_LBUTTONUP));
            }
            return sent;
        }
        catch { return false; }
    }

    private static bool SameProgram(string running, string wanted)
    {
        if (running.Equals(wanted, StringComparison.OrdinalIgnoreCase)) return true;
        // An app's Start menu entry often points at its updater or launcher (Update.exe, Discord.exe) while the program that runs is
        // in the same folder tree: accept the same folder.
        try
        {
            string a = Path.GetDirectoryName(running), b = Path.GetDirectoryName(wanted);
            return a != null && b != null && (a.Equals(b, StringComparison.OrdinalIgnoreCase)
                || a.StartsWith(b + "\\", StringComparison.OrdinalIgnoreCase) || b.StartsWith(a + "\\", StringComparison.OrdinalIgnoreCase));
        }
        catch { return false; }
    }

    /// <summary>The tray host windows of every running Electron app: some are ordinary hidden windows, some are message-only.</summary>
    private static List<IntPtr> FindHosts()
    {
        var hosts = new List<IntPtr>();
        Win32.EnumWindows((hwnd, _) => { if (Win32.GetClass(hwnd) == HostClass) hosts.Add(hwnd); return true; }, IntPtr.Zero);
        IntPtr h = IntPtr.Zero;
        while ((h = FindWindowEx(HWND_MESSAGE, h, HostClass, null)) != IntPtr.Zero)
            if (!hosts.Contains(h)) hosts.Add(h);
        return hosts;
    }
}
