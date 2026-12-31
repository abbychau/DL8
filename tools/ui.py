"""Tiny Win32 UI automation helpers (ctypes) used by the DL8 end-to-end tests.

All scripts drive the real dl8.exe through window messages: no test hooks in the app.
"""
import ctypes, os, time, subprocess
from ctypes import wintypes

user32 = ctypes.windll.user32
user32.SetProcessDPIAware()
user32.FindWindowW.restype = wintypes.HWND
user32.FindWindowW.argtypes = [wintypes.LPCWSTR, wintypes.LPCWSTR]
user32.GetDlgItem.restype = wintypes.HWND
user32.GetDlgItem.argtypes = [wintypes.HWND, ctypes.c_int]
user32.SendMessageW.restype = ctypes.c_ssize_t
user32.SendMessageW.argtypes = [wintypes.HWND, ctypes.c_uint, ctypes.c_size_t, ctypes.c_ssize_t]
user32.PostMessageW.argtypes = [wintypes.HWND, ctypes.c_uint, ctypes.c_size_t, ctypes.c_ssize_t]

WM_SETTEXT = 0x000C
WM_GETTEXT = 0x000D
WM_GETTEXTLENGTH = 0x000E
WM_COMMAND = 0x0111
WM_CLOSE = 0x0010
BM_CLICK = 0x00F5
BM_GETCHECK = 0x00F0
CB_SETCURSEL = 0x014E
CB_GETCOUNT = 0x0146
CB_GETCURSEL = 0x0147
LVM_GETITEMCOUNT = 0x1004
LVM_GETITEMTEXTW = 0x1073
LVM_GETCOLUMNWIDTH = 0x101D
LVM_SETCOLUMNWIDTH = 0x101E
LVM_GETSELECTEDCOUNT = 0x1032
LVM_SETITEMSTATE = 0x102B
TVM_GETCOUNT = 0x1105
ACCESSIBLE = 0


def find_main():
    return user32.FindWindowW("Dl8MainWindow", None)


def find_dialog(cls, timeout=3.0):
    end = time.time() + timeout
    while time.time() < end:
        h = user32.FindWindowW(cls, None)
        if h:
            return h
        time.sleep(0.05)
    return None


def wait_window_gone(hwnd, timeout=5.0):
    end = time.time() + timeout
    while time.time() < end:
        if not user32.IsWindow(hwnd):
            return True
        time.sleep(0.05)
    return False


def get_text(hwnd):
    n = user32.SendMessageW(hwnd, WM_GETTEXTLENGTH, 0, 0)
    buf = ctypes.create_unicode_buffer(n + 2)
    user32.SendMessageW(hwnd, WM_GETTEXT, n + 2, ctypes.addressof(buf))
    return buf.value


def set_text(hwnd, text):
    buf = ctypes.create_unicode_buffer(text)
    user32.SendMessageW(hwnd, WM_SETTEXT, 0, ctypes.addressof(buf))


def combo_select(hwnd, idx):
    user32.SendMessageW(hwnd, CB_SETCURSEL, idx, 0)


def check(hwnd, on=True):
    # BM_SETCHECK = 0xF1
    user32.SendMessageW(hwnd, 0x00F1, 1 if on else 0, 0)


def is_checked(hwnd):
    return user32.SendMessageW(hwnd, BM_GETCHECK, 0, 0) == 1


def click(dlg, ctrl_id):
    """Send the BN_CLICKED command for a control id directly to the dialog."""
    user32.PostMessageW(dlg, WM_COMMAND, ctrl_id, user32.GetDlgItem(dlg, ctrl_id))


def cmd(cmd_id):
    h = find_main()
    if h:
        user32.PostMessageW(h, WM_COMMAND, cmd_id, 0)


def list_count():
    h = find_main()
    lv = user32.GetDlgItem(h, 1002)
    return user32.SendMessageW(lv, LVM_GETITEMCOUNT, 0, 0)


kernel32 = ctypes.windll.kernel32
kernel32.OpenProcess.restype = wintypes.HANDLE
kernel32.OpenProcess.argtypes = [wintypes.DWORD, wintypes.BOOL, wintypes.DWORD]
kernel32.VirtualAllocEx.restype = ctypes.c_void_p
kernel32.VirtualAllocEx.argtypes = [wintypes.HANDLE, ctypes.c_void_p, ctypes.c_size_t, wintypes.DWORD, wintypes.DWORD]
kernel32.VirtualFreeEx.argtypes = [wintypes.HANDLE, ctypes.c_void_p, ctypes.c_size_t, wintypes.DWORD]
kernel32.WriteProcessMemory.argtypes = [wintypes.HANDLE, ctypes.c_void_p, ctypes.c_void_p, ctypes.c_size_t, ctypes.POINTER(ctypes.c_size_t)]
kernel32.ReadProcessMemory.argtypes = [wintypes.HANDLE, ctypes.c_void_p, ctypes.c_void_p, ctypes.c_size_t, ctypes.POINTER(ctypes.c_size_t)]
kernel32.CloseHandle.argtypes = [wintypes.HANDLE]


class LVITEMW(ctypes.Structure):
    _fields_ = [
        ("mask", ctypes.c_uint), ("iItem", ctypes.c_int), ("iSubItem", ctypes.c_int),
        ("state", ctypes.c_uint), ("stateMask", ctypes.c_uint), ("pszText", ctypes.c_uint64),
        ("cchTextMax", ctypes.c_int), ("iImage", ctypes.c_int), ("lParam", ctypes.c_ssize_t),
        ("iIndent", ctypes.c_int), ("iGroupId", ctypes.c_int), ("cColumns", ctypes.c_uint),
        ("puColumns", ctypes.c_uint64), ("piColFmt", ctypes.c_uint64), ("iGroup", ctypes.c_int),
    ]


def list_cell(row, col):
    """Read a ListView cell text out of the dl8.exe process (LVM_GETITEMTEXTW + remote buffer)."""
    h = find_main()
    lv = user32.GetDlgItem(h, 1002)
    pid = wintypes.DWORD()
    user32.GetWindowThreadProcessId(h, ctypes.byref(pid))
    proc = kernel32.OpenProcess(0x0008 | 0x0010 | 0x0020 | 0x0400, False, pid.value)  # VM_OPERATION|VM_READ|VM_WRITE|QUERY_INFORMATION
    if not proc:
        return None
    try:
        size = ctypes.sizeof(LVITEMW) + 4096
        remote = kernel32.VirtualAllocEx(proc, None, size, 0x3000, 0x04)
        if not remote:
            return None
        item = LVITEMW()
        item.mask = 1  # LVIF_TEXT
        item.iItem = row
        item.iSubItem = col
        item.pszText = remote + ctypes.sizeof(LVITEMW)
        item.cchTextMax = 2048
        written = ctypes.c_size_t(0)
        kernel32.WriteProcessMemory(proc, remote, ctypes.byref(item), ctypes.sizeof(item), ctypes.byref(written))
        user32.SendMessageW(lv, LVM_GETITEMTEXTW, row, remote)
        buf = ctypes.create_unicode_buffer(2048)
        read = ctypes.c_size_t(0)
        kernel32.ReadProcessMemory(proc, remote + ctypes.sizeof(LVITEMW), buf, 4000, ctypes.byref(read))
        kernel32.VirtualFreeEx(proc, remote, 0, 0x8000)
        return buf.value
    finally:
        kernel32.CloseHandle(proc)


def list_row(row, cols=12):
    return [list_cell(row, c) for c in range(cols)]


def wait_until(pred, timeout=15.0, interval=0.2):
    end = time.time() + timeout
    while time.time() < end:
        v = pred()
        if v:
            return v
        time.sleep(interval)
    return None


def get_tree_text():
    """Dump all SysTreeView32 item texts via TVM_GETNEXTITEM/TVM_GETITEMW (same-process only not needed: use remote buffer)."""
    h = find_main()
    tv = user32.GetDlgItem(h, 1001)
    pid = wintypes.DWORD()
    user32.GetWindowThreadProcessId(h, ctypes.byref(pid))
    proc = kernel32.OpenProcess(0x0008 | 0x0010 | 0x0020 | 0x0400, False, pid.value)
    out = []
    if not proc:
        return out
    try:
        # TVM_GETNEXTITEM = 0x110A; TVGN_ROOT=0, TVGN_NEXT=1, TVGN_CHILD=4, TVGN_CARET=9
        def walk(hitem, depth):
            while hitem:
                # TVITEMW: mask(4) hItem(8) state(4) stateMask(4) pszText(8) cchTextMax(4) iImage(4) iSelectedImage(4) cChildren(4) lParam(8)
                size = 64 + 512
                remote = kernel32.VirtualAllocEx(proc, None, 1024, 0x3000, 0x04)
                buf = (ctypes.c_byte * 64)()
                # set mask=TVIF_TEXT(1), hItem, pszText=remote+64, cchTextMax=256
                mask = ctypes.c_uint(1)
                ctypes.memmove(ctypes.addressof(buf) + 0, ctypes.byref(mask), 4)
                ctypes.memmove(ctypes.addressof(buf) + 8, ctypes.byref(ctypes.c_longlong(hitem)), 8)
                ctypes.memmove(ctypes.addressof(buf) + 24, ctypes.byref(ctypes.c_uint64(remote + 64)), 8)
                ctypes.memmove(ctypes.addressof(buf) + 32, ctypes.byref(ctypes.c_int(256)), 4)
                written = ctypes.c_size_t(0)
                kernel32.WriteProcessMemory(proc, remote, buf, 64, ctypes.byref(written))
                user32.SendMessageW(tv, 0x113E, 0, remote)  # TVM_GETITEMW
                text = ctypes.create_unicode_buffer(256)
                read = ctypes.c_size_t(0)
                kernel32.ReadProcessMemory(proc, remote + 64, text, 512, ctypes.byref(read))
                kernel32.VirtualFreeEx(proc, remote, 0, 0x8000)
                out.append((depth, hitem, text.value))
                child = user32.SendMessageW(tv, 0x110A, 4, hitem)  # TVGN_CHILD
                if child:
                    walk(child, depth + 1)
                hitem = user32.SendMessageW(tv, 0x110A, 1, hitem)  # TVGN_NEXT
        root = user32.SendMessageW(tv, 0x110A, 0, 0)
        if root:
            walk(root, 0)
    finally:
        kernel32.CloseHandle(proc)
    return out


def status_text(part):
    """Read a status bar part's text via SB_GETTEXTW using a buffer in the target process."""
    h = find_main()
    sb = user32.GetDlgItem(h, 1005)
    pid = wintypes.DWORD()
    user32.GetWindowThreadProcessId(sb, ctypes.byref(pid))
    proc = kernel32.OpenProcess(0x0008 | 0x0010 | 0x0020 | 0x0400, False, pid.value)
    if not proc:
        return ""
    try:
        remote = kernel32.VirtualAllocEx(proc, None, 4096, 0x3000, 0x04)
        if not remote:
            return ""
        user32.SendMessageW(sb, 0x040D, part, remote)
        buf = ctypes.create_unicode_buffer(2048)
        read = ctypes.c_size_t(0)
        kernel32.ReadProcessMemory(proc, remote, buf, 4000, ctypes.byref(read))
        kernel32.VirtualFreeEx(proc, remote, 0, 0x8000)
        return buf.value
    finally:
        kernel32.CloseHandle(proc)


def window_text(hwnd):
    buf = ctypes.create_unicode_buffer(1024)
    user32.GetWindowTextW(hwnd, buf, 1024)
    return buf.value


def post_cmd_to(hwnd, cmd_id):
    user32.PostMessageW(hwnd, WM_COMMAND, cmd_id, 0)


def copy_to_clipboard(text):
    import tkinter
    r = tkinter.Tk()
    r.withdraw()
    r.clipboard_clear()
    r.clipboard_append(text)
    r.update()
    time.sleep(0.3)
    r.destroy()


def activate(hwnd):
    user32.ShowWindow(hwnd, 9)
    user32.BringWindowToTop(hwnd)
    user32.keybd_event(0x12, 0, 0, 0)
    user32.SetForegroundWindow(hwnd)
    user32.keybd_event(0x12, 0, 2, 0)
    time.sleep(0.25)


def click_screen(x, y, right=False):
    user32.SetCursorPos(int(x), int(y))
    time.sleep(0.06)
    if right:
        user32.mouse_event(0x0008, 0, 0, 0, 0)
        user32.mouse_event(0x0010, 0, 0, 0, 0)
    else:
        user32.mouse_event(0x0002, 0, 0, 0, 0)
        user32.mouse_event(0x0004, 0, 0, 0, 0)
    time.sleep(0.25)


def click_control(hwnd, ctrl_id, x_off=None, y_off=None):
    """Click a child control with the real mouse (at its centre, or an offset if given)."""
    ch = user32.GetDlgItem(hwnd, ctrl_id)
    if not ch:
        return False
    rc = wintypes.RECT()
    user32.GetWindowRect(ch, ctypes.byref(rc))
    x = (rc.left + rc.right) // 2
    y = (rc.top + rc.bottom) // 2
    if x_off is not None:
        x = rc.left + x_off
    if y_off is not None:
        y = rc.top + y_off
    click_screen(x, y)
    return True


def dlg_cmd(hwnd, ctrl_id):
    user32.PostMessageW(hwnd, WM_COMMAND, ctrl_id, user32.GetDlgItem(hwnd, ctrl_id))


def rect_of(hwnd):
    rc = wintypes.RECT()
    user32.GetWindowRect(hwnd, ctypes.byref(rc))
    return rc.left, rc.top, rc.right, rc.bottom


def find_msgbox(timeout=1.0):
    end = time.time() + timeout
    while time.time() < end:
        h = user32.FindWindowW("#32770", None)
        if h and user32.IsWindowVisible(h):
            return h
        time.sleep(0.05)
    return None


def close_msgbox():
    """Click the default button of the visible message box and return its static text."""
    h = find_msgbox(1.0)
    if not h:
        return None
    texts = []
    btns = []
    EnumChildProc = ctypes.WINFUNCTYPE(ctypes.c_bool, wintypes.HWND, wintypes.LPARAM)
    def cb(ch, lp):
        cls = ctypes.create_unicode_buffer(64)
        user32.GetClassNameW(ch, cls, 64)
        if cls.value == "Static":
            buf = ctypes.create_unicode_buffer(1024)
            user32.GetWindowTextW(ch, buf, 1024)
            if buf.value:
                texts.append(buf.value)
        elif cls.value == "Button":
            btns.append(ch)
        return True
    user32.EnumChildWindows(h, EnumChildProc(cb), 0)
    if btns:
        user32.PostMessageW(btns[0], BM_CLICK, 0, 0)
    time.sleep(0.35)
    return " | ".join(texts)


def pids_of(exe):
    out = subprocess.run(["tasklist", "/FI", "IMAGENAME eq " + exe, "/FO", "CSV", "/NH"], capture_output=True, text=True).stdout
    pids = []
    for line in out.splitlines():
        parts = [x.strip('"') for x in line.split('","')]
        if len(parts) > 1 and parts[0].lower() == exe.lower():
            pids.append(int(parts[1]))
    return pids
