using System;
using System.Runtime.InteropServices;
using System.Threading;
using static TabWheel.Native;

namespace TabWheel;

internal enum WheelCommand
{
    Open,
    OpenReverse,
    Next,
    Prev,
    Commit,
    Cancel,
    TabPrev,
    TabNext,
    TogglePin,
}

/// <summary>
/// Global low-level keyboard hook that takes over Alt+Tab.
/// Runs on its own thread with its own message loop so that a busy UI thread
/// (e.g. while capturing the screen) can never make Windows drop the hook.
/// </summary>
internal sealed class KeyboardHook : IDisposable
{
    /// <summary>Raised on the hook thread. Handlers must return quickly (marshal to the UI thread).</summary>
    public event Action<WheelCommand>? Command;

    private readonly ManualResetEventSlim _ready = new(false);
    private readonly LowLevelKeyboardProc _proc; // keep delegate alive
    private Thread? _thread;
    private uint _threadId;
    private IntPtr _hook;

    private volatile bool _active;
    private volatile bool _enabled = true;
    private bool _lAlt, _rAlt, _shift;

    public KeyboardHook() => _proc = HookProc;

    /// <summary>True while the wheel is open via the keyboard. The UI sets it false when it closes the wheel itself (mouse click).</summary>
    public bool Active { get => _active; set => _active = value; }

    /// <summary>When false, Alt+Tab passes through to Windows untouched.</summary>
    public bool Enabled { get => _enabled; set => _enabled = value; }

    public void Start()
    {
        _thread = new Thread(Run) { IsBackground = true, Name = "TabWheel keyboard hook" };
        _thread.Start();
        _ready.Wait();
        if (_hook == IntPtr.Zero)
            throw new InvalidOperationException("Could not install the keyboard hook (error " + Marshal.GetLastWin32Error() + ").");
    }

    private void Run()
    {
        _threadId = GetCurrentThreadId();
        _hook = SetWindowsHookEx(WH_KEYBOARD_LL, _proc, GetModuleHandle(null), 0);
        _ready.Set();
        if (_hook == IntPtr.Zero) return;

        while (GetMessage(out MSG msg, IntPtr.Zero, 0, 0) > 0)
        {
            TranslateMessage(ref msg);
            DispatchMessage(ref msg);
        }

        UnhookWindowsHookEx(_hook);
        _hook = IntPtr.Zero;
    }

    private IntPtr HookProc(int nCode, IntPtr wParam, IntPtr lParam)
    {
        if (nCode < 0) return CallNextHookEx(_hook, nCode, wParam, lParam);

        var k = Marshal.PtrToStructure<KBDLLHOOKSTRUCT>(lParam);
        int msg = wParam.ToInt32();
        bool down = msg == WM_KEYDOWN || msg == WM_SYSKEYDOWN;
        int vk = (int)k.vkCode;

        if (vk == VK_DUMMY) return CallNextHookEx(_hook, nCode, wParam, lParam);

        switch (vk)
        {
            case VK_LMENU: _lAlt = down; break;
            case VK_RMENU: _rAlt = down; break;
            case VK_MENU: _lAlt = down; break;
            case VK_LSHIFT:
            case VK_RSHIFT:
            case VK_SHIFT: _shift = down; break;
        }

        // Alt released: equip the selected app. Let the key-up through so Windows' key state stays correct.
        if ((vk == VK_LMENU || vk == VK_RMENU || vk == VK_MENU) && !down)
        {
            if (_active && !_lAlt && !_rAlt)
            {
                _active = false;
                Raise(WheelCommand.Commit);
            }
            return CallNextHookEx(_hook, nCode, wParam, lParam);
        }

        if (!_enabled) return CallNextHookEx(_hook, nCode, wParam, lParam);

        bool alt = _lAlt || _rAlt || (k.flags & LLKHF_ALTDOWN) != 0;

        if (vk == VK_TAB && (alt || _active))
        {
            if (down)
            {
                if (!_active)
                {
                    _active = true;
                    Raise(_shift ? WheelCommand.OpenReverse : WheelCommand.Open);
                }
                else
                {
                    Raise(_shift ? WheelCommand.Prev : WheelCommand.Next);
                }
            }
            return (IntPtr)1; // swallow: Windows never sees Alt+Tab
        }

        if (_active)
        {
            WheelCommand? cmd = vk switch
            {
                VK_ESCAPE => WheelCommand.Cancel,
                VK_RETURN => WheelCommand.Commit,
                VK_Q => WheelCommand.TabPrev,
                VK_E => WheelCommand.TabNext,
                VK_P => WheelCommand.TogglePin,
                VK_LEFT or VK_UP => WheelCommand.Prev,
                VK_RIGHT or VK_DOWN => WheelCommand.Next,
                _ => null,
            };

            if (cmd is { } c)
            {
                if (down)
                {
                    if (c is WheelCommand.Cancel or WheelCommand.Commit) _active = false;
                    Raise(c);
                }
                return (IntPtr)1;
            }
        }

        return CallNextHookEx(_hook, nCode, wParam, lParam);
    }

    private void Raise(WheelCommand cmd)
    {
        try { Command?.Invoke(cmd); }
        catch { /* never let an exception escape into the hook chain */ }
    }

    public void Dispose()
    {
        if (_threadId != 0) PostThreadMessage(_threadId, WM_QUIT, IntPtr.Zero, IntPtr.Zero);
        _thread?.Join(1000);
    }
}
