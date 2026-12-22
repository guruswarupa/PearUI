// What PearUI and the hook DLL agree on. PearUI.exe (C#) mirrors PearBlock in WindowHookInjector.cs: keep them in step.
#pragma once
#include <windows.h>

// A small block of settings that PearUI publishes as a named file mapping. The DLL (inside other apps) only reads it.
#define PEAR_BLOCK_NAME   L"Local\\PearUI.WindowControls.v3"
// Posted to a hooked thread (PostThreadMessage) to make the DLL look at the block again: attach to new windows,
// or let go of everything when the feature was switched off.
#define PEAR_REFRESH_MSG  L"PearUI.WindowControls.Refresh"
// Set on every window that already has our buttons. PearUI's own overlay hides itself for such a window.
#define PEAR_LIGHTS_PROP  L"PearUI.Lights"
// Posted by the DLL's own watchdog to a window when PearUI is gone: the window takes its buttons away on its own thread.
// (An old copy of the DLL stays in an app after PearUI is updated, and nothing else would ever remove its buttons.)
#define PEAR_DETACH_MSG   L"PearUI.WindowControls.Detach"
// Sent by the DLL to PearUI's dedicated message window (PearBlock::animHwnd) when a close or minimise button is pressed:
// wParam = the window, lParam = 0 close / 1 minimise. PearUI replies 1 when it accepts the action; otherwise (or on timeout)
// the DLL acts directly so a click on close/minimise never silently fails.
#define PEAR_ANIMATE_MSG  L"PearUI.WindowControls.Animate"
// Title of every strip window. PearUI closes strips with another title: they belong to an older copy of the DLL that is still loaded
// in an app (a loaded DLL cannot be replaced) and that would keep the app on the old behaviour. Change it when behaviour changes.
#define PEAR_OVERLAY_TITLE L"PearUI Window Buttons v23"

#define PEAR_BLOCK_VERSION 3

struct PearBlock
{
    DWORD   size;          // sizeof(PearBlock); a different size means a different version, so the DLL stays out
    DWORD   version;
    LONG    enabled;       // 0 = off: every overlay lets go
    LONG    position;      // 0 = fixed left; 1 = fixed right; 2 = follow the window's caption buttons
    DWORD   ownerPid;      // PearUI's process: when it is gone the overlays hide themselves
    wchar_t excluded[512]; // ";name.exe;other.exe;" in lower case: apps the user wants left alone
    DWORD   reserved;      // explicit padding so animHwnd starts on an 8-byte boundary (offset 1048)
    UINT64  animHwnd;      // PearUI's message-only HWND, receiver of PEAR_ANIMATE_MSG. 0 = no animation: the DLL acts itself
};
static_assert(sizeof(PearBlock) == 1056, "Keep PearBlock in sync with WindowHookInjector.cs");
