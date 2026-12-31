"""Capture a screenshot of a window (by title fragment) or the full screen.

Usage: python tools/shot.py --out docs/main.png [--title "DL8"] [--process dl8.exe] [--full]
"""
import argparse, ctypes, os, subprocess, sys, time
from ctypes import wintypes
from PIL import ImageGrab

user32 = ctypes.windll.user32
user32.SetProcessDPIAware()

def find_windows(pid=None, title_sub=None, class_name=None):
    res = []
    EnumWindowsProc = ctypes.WINFUNCTYPE(ctypes.c_bool, wintypes.HWND, wintypes.LPARAM)

    def cb(hwnd, lparam):
        if not user32.IsWindowVisible(hwnd):
            return True
        p = wintypes.DWORD()
        user32.GetWindowThreadProcessId(hwnd, ctypes.byref(p))
        if pid is not None and p.value != pid:
            return True
        buf = ctypes.create_unicode_buffer(256)
        user32.GetWindowTextW(hwnd, buf, 256)
        if title_sub is not None and title_sub not in buf.value:
            return True
        cls = ctypes.create_unicode_buffer(256)
        user32.GetClassNameW(hwnd, cls, 256)
        if class_name is not None and cls.value != class_name:
            return True
        res.append((hwnd, buf.value, cls.value))
        return True

    user32.EnumWindows(EnumWindowsProc(cb), 0)
    return res

def pids_of(exe):
    out = subprocess.run(["tasklist", "/FI", "IMAGENAME eq " + exe, "/FO", "CSV", "/NH"], capture_output=True, text=True).stdout
    pids = []
    for line in out.splitlines():
        parts = [x.strip('"') for x in line.split('","')]
        if len(parts) > 1 and parts[0].lower() == exe.lower():
            pids.append(int(parts[1]))
    return pids

def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--out", required=True)
    ap.add_argument("--title", default=None)
    ap.add_argument("--class", dest="cls", default=None)
    ap.add_argument("--process", default=None)
    ap.add_argument("--full", action="store_true")
    ap.add_argument("--pad", type=int, default=0)
    ap.add_argument("--activate", action="store_true")
    a = ap.parse_args()
    img = None
    if not a.full:
        pid = None
        if a.process:
            pids = pids_of(a.process)
            if pids:
                pid = pids[0]
        wins = find_windows(pid=pid, title_sub=a.title, class_name=a.cls)
        wins = [w for w in wins if w[2] not in ("Progman", "Shell_TrayWnd")]
        if wins:
            hwnd = wins[0][0]
            if a.activate:
                user32.ShowWindow(hwnd, 9)
                user32.SetForegroundWindow(hwnd)
                time.sleep(0.4)
            rc = wintypes.RECT()
            user32.GetWindowRect(hwnd, ctypes.byref(rc))
            img = ImageGrab.grab(bbox=(rc.left - a.pad, rc.top - a.pad, rc.right + a.pad, rc.bottom + a.pad), all_screens=True)
        else:
            print("window not found; capturing full screen")
    if img is None:
        img = ImageGrab.grab(all_screens=True)
    os.makedirs(os.path.dirname(os.path.abspath(a.out)), exist_ok=True)
    img.save(a.out)
    print("saved", a.out, img.size)

if __name__ == "__main__":
    main()
