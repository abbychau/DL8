# -*- coding: utf-8 -*-
"""DL8 end-to-end test driver (drives the real release exe through window messages & mouse input).

Usage:  python tests/e2e.py [scenario ...]
Scenarios: s1_download s2_pause_resume s3_restart s4_speed s5_error s6_clipboard s7_cli
           s8_ui s9_options_i18n s10_tray s11_bt s12_chrome s13_about s14_drag_link
"""
import ctypes, hashlib, json, os, re, shutil, struct, subprocess, sys, threading, time, winreg
from ctypes import wintypes

try:
    sys.stdout.reconfigure(encoding="utf-8", errors="replace")
    sys.stderr.reconfigure(encoding="utf-8", errors="replace")
except Exception:
    pass

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
sys.path.insert(0, os.path.join(ROOT, "tools"))
import ui  # noqa: E402

EXE = os.path.join(ROOT, "dist", "dl8.exe")
SERVE = os.path.join(ROOT, "tests", "serve")
LOG_DIR = os.path.join(ROOT, "tests", "logs")
SHOT_DIR = os.path.join(ROOT, "docs")
TMP_SHOTS = os.path.join(os.environ.get("TEMP", "."), "dl8_e2e")
DOWNLOADS = os.path.join(os.environ["USERPROFILE"], "Downloads", "DL8")
DATA = os.path.join(os.environ["LOCALAPPDATA"], "DL8")
REG_KEY = r"Software\DL8"
CHROME_NM_KEY = r"Software\Google\Chrome\NativeMessagingHosts\com.dl8.nmhost"
NMHOST = os.path.join(ROOT, "dist", "dl8-nmhost.exe")
PY = sys.executable
SERVER_SCRIPT = os.path.join(ROOT, "tools", "testserver.py")
GRAB = os.path.join(os.environ.get("TEMP", "."), "grabwin_e2e.py")

CMD = dict(
    ADD=1001, ADD_CLIP=1002, IMPORT=1003, EXIT=1004,
    SELECT_ALL=1010, COPY_URL=1011, PASTE_ADD=1012,
    TOGGLE_TREE=1020, TOGGLE_DETAILS=1021, TOGGLE_FLOAT=1022, TOGGLE_TRAY=1023, REFRESH=1024,
    RESUME=1030, PAUSE=1031, RESUME_ALL=1032, PAUSE_ALL=1033, DELETE=1034, REMOVE=1035,
    REDOWNLOAD=1036, OPEN_FILE=1037, OPEN_FOLDER=1038, PROPERTIES=1039,
    OPTIONS=1050, LIMIT_NONE=1051, LIMIT_128=1052, LIMIT_256=1053, LIMIT_512=1054, LIMIT_1024=1055,
    LIMIT_CUSTOM=1056, ARIA2_LOG=1057, ABOUT=1070, SHOW_MAIN=1080,
)
WM_APP_TRAY = 0x8000 + 11
WM_CLOSE = 0x0010
WM_SYSCOMMAND = 0x0112
SC_MINIMIZE = 0xF020
WM_LBUTTONDBLCLK = 0x0203

# Add dialog control ids
ADD_URL, ADD_PASTE, ADD_CLEAR, ADD_DIR, ADD_BROWSE, ADD_OUT, ADD_CAT, ADD_SPLIT, ADD_CONN, ADD_START = 201, 202, 203, 204, 205, 206, 207, 208, 209, 210
ADD_REFERER, ADD_UA, ADD_COOKIE, ADD_USER, ADD_PASS, ADD_LIMIT, ADD_CHECK_ALGO, ADD_CHECK_VAL = 220, 221, 222, 223, 224, 225, 226, 227
ADD_MIRRORS, ADD_TAB = 230, 240


class Ctx:
    def __init__(self):
        self.app = None
        self.app_pid = None
        self.servers = []
        self.results = []


def make_grab_script():
    with open(GRAB, "w", encoding="utf-8") as f:
        f.write(
            "import ctypes, sys, time\n"
            "from ctypes import wintypes\n"
            "from PIL import ImageGrab\n"
            "user32 = ctypes.windll.user32\n"
            "user32.SetProcessDPIAware()\n"
            "user32.FindWindowW.restype = wintypes.HWND\n"
            "user32.FindWindowW.argtypes = [wintypes.LPCWSTR, wintypes.LPCWSTR]\n"
            "cls, out = sys.argv[1], sys.argv[2]\n"
            "pad = int(sys.argv[3]) if len(sys.argv) > 3 else 0\n"
            "full = len(sys.argv) > 4 and sys.argv[4] == 'full'\n"
            "h = user32.FindWindowW(cls, None)\n"
            "if not h:\n"
            "    print('window not found', cls); sys.exit(1)\n"
            "user32.ShowWindow(h, 9); user32.BringWindowToTop(h)\n"
            "user32.keybd_event(0x12,0,0,0); user32.SetForegroundWindow(h); user32.keybd_event(0x12,0,2,0)\n"
            "time.sleep(0.45)\n"
            "if full:\n"
            "    img = ImageGrab.grab(all_screens=True)\n"
            "else:\n"
            "    rc = wintypes.RECT(); user32.GetWindowRect(h, ctypes.byref(rc))\n"
            "    img = ImageGrab.grab(all_screens=True).crop((rc.left-pad, rc.top-pad, rc.right+pad, rc.bottom+pad))\n"
            "img.save(out); print('saved', out, img.size)\n"
        )


def shot(cls, name, pad=0, full=False):
    os.makedirs(TMP_SHOTS, exist_ok=True)
    out = os.path.join(TMP_SHOTS, name)
    args = [PY, GRAB, cls, out, str(pad)]
    if full:
        args.append("full")
    r = subprocess.run(args, capture_output=True, text=True)
    return out if os.path.exists(out) else None


def copy_doc_shot(src, dst_name):
    os.makedirs(SHOT_DIR, exist_ok=True)
    shutil.copyfile(src, os.path.join(SHOT_DIR, dst_name))


def sha256_file(path):
    h = hashlib.sha256()
    with open(path, "rb") as f:
        for b in iter(lambda: f.read(1 << 20), b""):
            h.update(b)
    return h.hexdigest()


def reset_data():
    """Remove DL8's own data folder, downloads folder and settings registry key."""
    for d in (DATA, DOWNLOADS):
        if os.path.isdir(d):
            for name in os.listdir(d):
                p = os.path.join(d, name)
                try:
                    if os.path.isdir(p):
                        shutil.rmtree(p)
                    else:
                        os.remove(p)
                except Exception as e:
                    print("  cleanup warn:", e)
    try:
        winreg.DeleteKey(winreg.HKEY_CURRENT_USER, REG_KEY + r"\Settings")
    except FileNotFoundError:
        pass
    try:
        winreg.DeleteKey(winreg.HKEY_CURRENT_USER, REG_KEY + r"\AssocBackup")
    except FileNotFoundError:
        pass
    try:
        winreg.DeleteKey(winreg.HKEY_CURRENT_USER, REG_KEY + r"\Capabilities")
    except (FileNotFoundError, OSError):
        pass
    try:
        winreg.DeleteKey(winreg.HKEY_CURRENT_USER, CHROME_NM_KEY)
    except (FileNotFoundError, OSError):
        pass
    try:
        winreg.DeleteKey(winreg.HKEY_CURRENT_USER, r"Software\Google\Chrome\NativeMessagingHosts")
    except (FileNotFoundError, OSError):
        pass


def reg_set(name, value, kind=winreg.REG_DWORD):
    with winreg.CreateKey(winreg.HKEY_CURRENT_USER, REG_KEY + r"\Settings") as k:
        winreg.SetValueEx(k, name, 0, kind, value)


def reg_get(name, default=None):
    try:
        with winreg.OpenKey(winreg.HKEY_CURRENT_USER, REG_KEY + r"\Settings") as k:
            v, _ = winreg.QueryValueEx(k, name)
            return v
    except Exception:
        return default


def start_servers(ctx):
    os.makedirs(SERVE, exist_ok=True)
    os.makedirs(LOG_DIR, exist_ok=True)
    specs = [
        ("unlimited", 8799, []),
        ("slow", 8798, ["--rate", "600000"]),
    ]
    for name, port, extra in specs:
        log = os.path.join(LOG_DIR, "server_%s.log" % name)
        open(log, "w").close()
        args = [PY, SERVER_SCRIPT, "--port", str(port), "--dir", SERVE, "--log", log] + extra
        p = subprocess.Popen(args, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
        ctx.servers.append(p)
    time.sleep(0.9)
    import urllib.request
    for name, port, _ in specs:
        r = urllib.request.urlopen(urllib.request.Request("http://127.0.0.1:%d/report.pdf" % port, method="HEAD"), timeout=4)
        assert r.status == 200, "test server on %d not reachable" % port


def stop_servers(ctx):
    for p in ctx.servers:
        try:
            p.terminate()
            p.wait(timeout=3)
        except Exception:
            try:
                p.kill()
            except Exception:
                pass
    ctx.servers = []


def start_app(ctx, args=None, wait=5.0):
    args = args or []
    ctx.app = subprocess.Popen([EXE] + args)
    ctx.app_pid = ctx.app.pid
    end = time.time() + wait
    while time.time() < end:
        h = ui.find_main()
        if h:
            break
        time.sleep(0.1)
    assert ui.find_main(), "main window did not appear"
    # wait until aria2c child process is up
    end = time.time() + 8
    while time.time() < end:
        if aria2_children(ctx.app_pid):
            break
        time.sleep(0.1)
    time.sleep(0.35)


def aria2_children(pid):
    """Return PIDs of aria2c.exe processes whose command line mentions --stop-with-process=<pid>."""
    ps = (
        "Get-CimInstance Win32_Process -Filter \"Name='aria2c.exe'\" | "
        "Select-Object ProcessId, CommandLine | ConvertTo-Json -Compress"
    )
    out = subprocess.run(["powershell", "-NoProfile", "-Command", ps], capture_output=True, text=True, encoding="utf-8", errors="replace").stdout.strip()
    if not out:
        return []
    try:
        data = json.loads(out)
    except Exception:
        return []
    if isinstance(data, dict):
        data = [data]
    res = []
    for item in data:
        cl = item.get("CommandLine") or ""
        if "--stop-with-process=%d" % pid in cl:
            res.append(int(item["ProcessId"]))
    return res


def exit_app(ctx, timeout=10.0):
    """Exit via File -> Exit (CMD_EXIT); confirms the 'unfinished downloads' prompt if shown."""
    h = ui.find_main()
    if h:
        ui.user32.PostMessageW(h, 0x0111, CMD["EXIT"], 0)
        end = time.time() + 4.0
        while time.time() < end and ctx.app.poll() is None:
            mb = ui.find_msgbox(0.25)
            if mb:
                ui.close_msgbox()
            time.sleep(0.1)
    end = time.time() + timeout
    while time.time() < end:
        if ctx.app.poll() is not None:
            break
        time.sleep(0.1)
    assert ctx.app.poll() is not None, "app did not exit (exit code %s)" % ctx.app.poll()
    # aria2c must not linger
    end = time.time() + 6
    while time.time() < end:
        if not aria2_children(ctx.app_pid):
            break
        time.sleep(0.15)
    kids = aria2_children(ctx.app_pid)
    assert not kids, "orphan aria2c.exe left behind: %s" % kids
    time.sleep(0.3)


def kill_app_tree(ctx):
    """Force-kill only the processes started by this test."""
    if ctx.app and ctx.app.poll() is None:
        kids = aria2_children(ctx.app_pid)
        for k in kids:
            subprocess.run(["taskkill", "/PID", str(k), "/F"], capture_output=True)
        ctx.app.kill()
        ctx.app.wait(timeout=5)
    time.sleep(0.3)


def rows():
    """Return list of (row_index, cells) for the main list view."""
    n = ui.list_count()
    return [(i, ui.list_row(i)) for i in range(n)]


def find_row(name, timeout=6.0, pred=None):
    end = time.time() + timeout
    while time.time() < end:
        for i, cells in rows():
            if cells and cells[0] == name and (pred is None or pred(cells)):
                return i, cells
        time.sleep(0.15)
    return None, None


def select_row_by_name(name):
    """Select a row with a real Ctrl+click so it is the only selected row."""
    idx, cells = find_row(name, 5)
    assert idx is not None, "row not found: %s" % name
    h = ui.find_main()
    lv = ui.user32.GetDlgItem(h, 1002)
    l, t, r, b = ui.rect_of(lv)
    # unselect all first via Ctrl+A? simpler: click empty area below the rows
    y = t + 33 + idx * 41 + 20
    ui.click_screen(l + 150, y)
    time.sleep(0.2)
    return idx


def selected_count():
    h = ui.find_main()
    lv = ui.user32.GetDlgItem(h, 1002)
    return ui.user32.SendMessageW(lv, 0x1032, 0, 0)  # LVM_GETSELECTEDCOUNT


def clear_selection():
    ui.activate(ui.find_main())
    h = ui.find_main()
    lv = ui.user32.GetDlgItem(h, 1002)
    l, t, r, b = ui.rect_of(lv)
    n = ui.list_count()
    # click below the last row inside the list
    y = min(b - 10, t + 33 + n * 41 + 30)
    ui.click_screen(l + 300, y)
    time.sleep(0.15)


def size_to_bytes(text):
    if not text:
        return 0
    t = text.replace("—", "0").strip()
    m = re.match(r"([0-9.]+)\s*(B|KB|MB|GB)", t)
    if not m:
        return 0
    v = float(m.group(1))
    mult = {"B": 1, "KB": 1024, "MB": 1024 ** 2, "GB": 1024 ** 3}[m.group(2)]
    return int(v * mult)


def wait_status(pred, timeout=6.0):
    end = time.time() + timeout
    while time.time() < end:
        v = pred()
        if v:
            return v
        time.sleep(0.15)
    return None


def add_via_dialog(url="", out="", dir_=None, start=True, limit=None, split=None, conn=None, tab_idx=0, extra=None, timeout=4.0):
    """Open the Add Download dialog, fill it with real input and press OK."""
    ui.cmd(CMD["ADD"])
    dlg = ui.find_dialog("Dl8AddDlg", timeout)
    assert dlg, "Add dialog did not open"
    ui.activate(dlg)
    if url:
        ui.set_text(ui.user32.GetDlgItem(dlg, ADD_URL), url)
    if dir_ is not None:
        ui.set_text(ui.user32.GetDlgItem(dlg, ADD_DIR), dir_)
    if out:
        ui.set_text(ui.user32.GetDlgItem(dlg, ADD_OUT), out)
    if split is not None:
        ui.set_text(ui.user32.GetDlgItem(dlg, ADD_SPLIT), str(split))
    if conn is not None:
        ui.set_text(ui.user32.GetDlgItem(dlg, ADD_CONN), str(conn))
    if not start:
        ui.click_control(dlg, ADD_START, x_off=14)
    ui.click_screen(*tab_center(dlg, 1 if (limit is not None or extra) else (2 if extra == "mirrors" else 0)))
    time.sleep(0.25)
    if limit is not None:
        ui.set_text(ui.user32.GetDlgItem(dlg, ADD_LIMIT), str(limit))
    if extra:
        for cid, val in extra.items():
            ui.set_text(ui.user32.GetDlgItem(dlg, cid), val)
    time.sleep(0.2)
    # press OK: real click first; if the button is disabled (URL empty) validation would block
    ui.click_control(dlg, 1, x_off=40)
    time.sleep(0.4)
    if ui.find_dialog("Dl8AddDlg", 0.2):
        ui.post_cmd_to(dlg, 1)
        time.sleep(0.4)
    # an error message box may have appeared (validation)
    if ui.find_msgbox(0.3):
        txt = ui.close_msgbox()
        raise AssertionError("Add dialog validation error: %r" % (txt,))
    assert not ui.find_dialog("Dl8AddDlg", 1.0), "Add dialog did not close"
    time.sleep(0.3)


def tab_center(dlg, idx):
    tab = ui.user32.GetDlgItem(dlg, ADD_TAB)
    l, t, r, b = ui.rect_of(tab)
    centers = [45, 90, 132]  # 基本, 進階, 鏡像 (logical px * 1.5)
    return l + centers[idx], t + 22


def check(results, name, cond, detail=""):
    results.append((name, bool(cond), detail))
    print(("  PASS  " if cond else "  FAIL  ") + name + ("  -- " + str(detail) if detail else ""))
    return bool(cond)


# ---------------------------------------------------------------------------
# Scenario 1: download 20 MB, verify progress, size, speed, ETA, SHA-256
# ---------------------------------------------------------------------------
def s1_download(ctx):
    print("[s1_download]")
    src = os.path.join(SERVE, "testfile.bin")
    add_via_dialog("http://127.0.0.1:8798/testfile.bin")
    seen_progress = {"bytes": set(), "pct": set(), "speed": set(), "eta": set(), "conns": set(), "status": set()}
    t0 = time.time()
    shot_taken = False
    while time.time() - t0 < 30:
        idx, cells = find_row("testfile.bin", 2.0)
        if cells:
            for key, col in (("bytes", 2), ("pct", 3), ("speed", 4), ("eta", 5), ("conns", 7), ("status", 6)):
                seen_progress[key].add(cells[col])
            if cells[6] == "已完成":
                break
        if not shot_taken and cells and cells[4] not in ("—", "0 B/s") and float((cells[3] or "0").rstrip("%")) >= 5.0:
            time.sleep(0.4)
            out = shot("Dl8MainWindow", "main_downloading.png")
            if out:
                copy_doc_shot(out, "main.png")
            shot_taken = True
        time.sleep(0.25)
    idx, cells = find_row("testfile.bin", 2.0) or (None, None)
    check(ctx.results, "s1 completed in list", cells and cells[6] == "已完成", cells)
    check(ctx.results, "s1 size 20.0 MB", cells and cells[1] == "20.0 MB", cells and cells[1])
    check(ctx.results, "s1 completed = 20.0 MB, 100.0%", cells and cells[2] == "20.0 MB" and cells[3] == "100.0%", cells and (cells[2], cells[3]))
    check(ctx.results, "s1 multiple connections (>=2)", len(seen_progress["conns"] - {"—"}) >= 1 and max(int(x) for x in seen_progress["conns"] if x.isdigit()) >= 2, seen_progress["conns"])
    check(ctx.results, "s1 speed seen", any(x not in ("—", "0 B/s") for x in seen_progress["speed"]), sorted(seen_progress["speed"])[:4])
    check(ctx.results, "s1 eta seen", any(x not in ("—", "0:00:00") for x in seen_progress["eta"]), sorted(seen_progress["eta"])[:4])
    check(ctx.results, "s1 progress updated over time", len(seen_progress["pct"]) >= 3, sorted(seen_progress["pct"])[:6])
    check(ctx.results, "s1 completed time present", bool(cells and re.match(r"\d{4}-\d\d-\d\d \d\d:\d\d:\d\d", cells[11] or "")), cells and cells[11])
    out = os.path.join(DOWNLOADS, "testfile.bin")
    check(ctx.results, "s1 file exists & sha256 matches", os.path.exists(out) and sha256_file(out) == sha256_file(src))
    check(ctx.results, "s1 .aria2 control file removed", not os.path.exists(out + ".aria2"))
    check(ctx.results, "s1 category auto = 其他", cells and cells[8] == "其他", cells and cells[8])
    sb = [ui.status_text(i) for i in range(5)]
    check(ctx.results, "s1 status bar completed count 1", sb[2] == "已完成 1", sb)
    check(ctx.results, "s1 status bar total speed 0 after finish", sb[3] == "總速度 0 B/s", sb[3])
    check(ctx.results, "s1 aria2c child process running", len(aria2_children(ctx.app_pid)) == 1, aria2_children(ctx.app_pid))
    out = shot("Dl8MainWindow", "main_completed.png")
    if out:
        copy_doc_shot(out, "main-completed.png")


# ---------------------------------------------------------------------------
# Scenario 2: pause -> resume (same session)
# ---------------------------------------------------------------------------
def s2_pause_resume(ctx):
    print("[s2_pause_resume]")
    src = os.path.join(SERVE, "testfile.bin")
    add_via_dialog("http://127.0.0.1:8798/testfile.bin", out="pause_test.bin")
    idx, cells = find_row("pause_test.bin", 8, pred=lambda c: c[6] == "下載中" and c[2] not in ("—",) and c[2] != "0 B")
    check(ctx.results, "s2 download started with progress", cells is not None, cells)
    assert cells is not None
    ui.cmd(CMD["PAUSE"])
    fast = wait_status(lambda: (find_row("pause_test.bin", 0.3)[1] or [""] * 12)[6] == "已暫停", 1.5)
    check(ctx.results, "s2 pause gives immediate feedback", bool(fast), fast)
    time.sleep(0.6)
    idx, c1 = find_row("pause_test.bin", 1.0)
    check(ctx.results, "s2 status shows 已暫停", c1 and c1[6] == "已暫停", c1 and c1[6])
    time.sleep(1.6)
    idx, c2 = find_row("pause_test.bin", 1.0)
    check(ctx.results, "s2 paused bytes do not grow", c1 and c2 and c1[2] == c2[2], (c1 and c1[2], c2 and c2[2]))
    check(ctx.results, "s2 paused speed is 0/—", c2 and c2[4] in ("—", "0 B/s"), c2 and c2[4])
    shot("Dl8MainWindow", "main_paused.png")
    ui.cmd(CMD["RESUME"])
    resumed = wait_status(lambda: (find_row("pause_test.bin", 0.3)[1] or ["", "", "", "", "", "", ""])[6] in ("下載中", "等待中"), 1.5)
    check(ctx.results, "s2 resume gives immediate feedback", bool(resumed), resumed)
    idx, done = find_row("pause_test.bin", 30, pred=lambda c: c[6] == "已完成")
    check(ctx.results, "s2 resumed download completes", done is not None and done[3] == "100.0%", done and done[3])
    out = os.path.join(DOWNLOADS, "pause_test.bin")
    check(ctx.results, "s2 resumed file sha256 matches", os.path.exists(out) and sha256_file(out) == sha256_file(src))


# ---------------------------------------------------------------------------
# Scenario 3: close app mid-download -> restart -> resumes, does not restart from zero
# ---------------------------------------------------------------------------
def s3_restart(ctx):
    print("[s3_restart]")
    src = os.path.join(SERVE, "testfile.bin")
    add_via_dialog("http://127.0.0.1:8798/testfile.bin", out="resume_test.bin")
    idx, cells = find_row("resume_test.bin", 10, pred=lambda c: c[6] == "下載中" and c[3] not in ("0.0%", "—"))
    assert cells, "download did not start"
    # wait for some progress (>= 15%)
    end = time.time() + 12
    last = None
    while time.time() < end:
        _, c = find_row("resume_test.bin", 0.5)
        if c and float(c[3].rstrip("%")) >= 15.0:
            last = c
            break
        time.sleep(0.2)
    assert last, "progress did not reach 15%"
    print("  before exit:", last[:8])
    ctrl = os.path.join(DOWNLOADS, "resume_test.bin.aria2")
    check(ctx.results, "s3 .aria2 control file exists mid-download", os.path.exists(ctrl))
    time.sleep(0.4)
    exit_app(ctx)
    check(ctx.results, "s3 app exited cleanly, no orphan aria2c", True)
    tasks = json.load(open(os.path.join(DATA, "tasks.json"), encoding="utf-8"))
    t = [x for x in tasks["tasks"] if x["name"] == "resume_test.bin"]
    check(ctx.results, "s3 task persisted in tasks.json", len(t) == 1 and t[0]["completed_length"] > 0, t[0]["completed_length"] if t else None)
    check(ctx.results, "s3 session.aria2 saved", os.path.getsize(os.path.join(DATA, "session.aria2")) > 0)
    # remember the log size, restart and inspect Range requests made after restart
    log = os.path.join(LOG_DIR, "server_slow.log")
    before_lines = len(open(log, encoding="utf-8").readlines())
    start_app(ctx)
    idx, cells = find_row("resume_test.bin", 8)
    check(ctx.results, "s3 task still listed after restart", cells is not None, cells and cells[:8])
    preserved = cells is not None and size_to_bytes(cells[2]) >= size_to_bytes(last[2]) - 512 * 1024
    check(ctx.results, "s3 partially downloaded bytes preserved", preserved, (cells and cells[2], last[2]))
    idx, done = find_row("resume_test.bin", 30, pred=lambda c: c[6] == "已完成")
    check(ctx.results, "s3 completes after restart", done is not None, done and done[6])
    out = os.path.join(DOWNLOADS, "resume_test.bin")
    check(ctx.results, "s3 resumed file sha256 matches", os.path.exists(out) and sha256_file(out) == sha256_file(src))
    # analyse ranges requested after restart
    new_lines = open(log, encoding="utf-8").readlines()[before_lines:]
    ranges = []
    for ln in new_lines:
        if "/testfile.bin" in ln and "GET" in ln and "range=bytes=" in ln:
            m = re.search(r"range=bytes=(\d+)-(\d*)", ln)
            if m and m.group(2):
                a, b = int(m.group(1)), int(m.group(2))
                ranges.append((a, b))
    total = 20 * 1024 * 1024
    fetched = sum((b - a + 1) for a, b in ranges)
    check(ctx.results, "s3 restart resumed via Range (not from scratch)", len(ranges) > 0 and 0 < fetched < total * 0.95, "requests=%d fetched=%.1fMB ranges=%s" % (len(ranges), fetched / 1048576.0, ranges[:6]))


# ---------------------------------------------------------------------------
# Scenario 4: speed limits (global preset, live change, per-task)
# ---------------------------------------------------------------------------
def s4_speed(ctx):
    print("[s4_speed]")
    # (a) global 512 KB/s via Tools menu command on 2 MB file -> ~4 s
    ui.cmd(CMD["LIMIT_128"])
    time.sleep(0.4)
    check(ctx.results, "s4 limit shown in status bar", "128 KB/s" in ui.status_text(4), ui.status_text(4))
    add_via_dialog("http://127.0.0.1:8799/file2m.bin", out="limit_global.bin")
    find_row("limit_global.bin", 6)
    _, c = find_row("limit_global.bin", 45, pred=lambda x: x[6] == "已完成")
    tasks = json.load(open(os.path.join(DATA, "tasks.json"), encoding="utf-8"))["tasks"]
    tg = [x for x in tasks if x["name"] == "limit_global.bin"]
    diff = (tg[0]["completed_at"] - tg[0]["added_at"]) if tg else 0
    avg_kb = (2048.0 / diff) if diff > 0 else 99999.0
    check(ctx.results, "s4 global 128 KB/s throttles 2 MB (avg speed ~128 KB/s)",
          c is not None and tg and tg[0]["completed_at"] > 0 and diff >= 9 and 60.0 <= avg_kb <= 230.0,
          "take=%ss avg=%.1f KB/s" % (diff, avg_kb))
    # (b) unlimited is clearly faster
    ui.cmd(CMD["LIMIT_NONE"])
    time.sleep(0.4)
    check(ctx.results, "s4 limit cleared in status bar", "不限" in ui.status_text(4), ui.status_text(4))
    add_via_dialog("http://127.0.0.1:8799/file2m.bin", out="limit_none.bin")
    _, c = find_row("limit_none.bin", 6)
    t0 = time.time()
    _, c = find_row("limit_none.bin", 10, pred=lambda x: x[6] == "已完成")
    elapsed_none = time.time() - t0
    check(ctx.results, "s4 unlimited finishes fast", c is not None and elapsed_none < 2.0, "elapsed=%.2fs" % elapsed_none)
    # (c) live change: start at 256 KB/s, then lift to unlimited; 6 MB would take 24 s at 256 KB/s
    ui.cmd(CMD["LIMIT_256"])
    time.sleep(0.4)
    add_via_dialog("http://127.0.0.1:8799/file6m.bin", out="limit_live.bin")
    find_row("limit_live.bin", 6)
    time.sleep(2.2)
    _, mid = find_row("limit_live.bin", 0.5)
    check(ctx.results, "s4 live: throttled mid-way", mid is not None and mid[6] == "下載中" and float(mid[3].rstrip("%")) < 60, mid and (mid[3], mid[4]))
    t_change = time.time()
    ui.cmd(CMD["LIMIT_NONE"])
    _, c = find_row("limit_live.bin", 10, pred=lambda x: x[6] == "已完成")
    after_change = time.time() - t_change
    check(ctx.results, "s4 live limit change takes effect immediately", c is not None and after_change < 4.5, "after change=%.2fs" % after_change)
    # (d) per-task limit 256 KB/s via the Add dialog's Advanced tab
    add_via_dialog("http://127.0.0.1:8799/file2m.bin", out="limit_task.bin", limit=256, tab_idx=1)
    _, c = find_row("limit_task.bin", 6)
    t_first = None
    t_done = None
    peak = 0.0
    end = time.time() + 30
    while time.time() < end:
        _, c = find_row("limit_task.bin", 0.4)
        if c and c[6] == "已完成":
            t_done = time.time()
            break
        if c and size_to_bytes(c[2]) > 0 and t_first is None:
            t_first = time.time()
        if c and c[4].endswith("KB/s"):
            try:
                peak = max(peak, float(c[4].split()[0]))
            except Exception:
                pass
        time.sleep(0.2)
    elapsed = (t_done - t_first) if (t_first and t_done) else 99.0
    _, c = find_row("limit_task.bin", 0.5)
    tasks = json.load(open(os.path.join(DATA, "tasks.json"), encoding="utf-8"))["tasks"]
    tt = [x for x in tasks if x["name"] == "limit_task.bin"]
    check(ctx.results, "s4 per-task 256 KB/s throttles 2 MB to ~8s", c and c[6] == "已完成" and 6.5 <= elapsed <= 11.5, "xfer=%.2fs peak=%s" % (elapsed, peak))
    check(ctx.results, "s4 per-task limit persisted in task options", bool(tt) and tt[0]["options"]["max_download_limit"] == 256 * 1024, tt and tt[0]["options"].get("max_download_limit"))


# ---------------------------------------------------------------------------
# Scenario 5: error state + localised message + retry succeeds
# ---------------------------------------------------------------------------
def s5_error(ctx):
    print("[s5_error]")
    flaky = os.path.join(SERVE, "flaky.bin")
    if os.path.exists(flaky):
        os.remove(flaky)
    add_via_dialog("http://127.0.0.1:8799/flaky.bin")
    idx, c = find_row("flaky.bin", 8, pred=lambda x: x[6].startswith("錯誤"))
    check(ctx.results, "s5 404 -> error state", c is not None, c and c[6])
    check(ctx.results, "s5 localised HTTP error message", c is not None and ("HTTP 回應錯誤" in c[6] or "找不到資源" in c[6]), c and c[6])
    shot("Dl8MainWindow", "main_error.png")
    # connection refused -> localised network error
    add_via_dialog("http://127.0.0.1:9/refused.png")
    idx, c = find_row("refused.png", 12, pred=lambda x: x[6].startswith("錯誤"))
    check(ctx.results, "s5 connection failure -> error state", c is not None, c and c[6])
    check(ctx.results, "s5 connection failure localised", c is not None and "網路問題" in c[6], c and c[6])
    # make flaky.bin available, then retry via Start/Resume
    shutil.copyfile(os.path.join(SERVE, "report.pdf"), flaky)
    # select flaky row only
    h = ui.find_main()
    lv = ui.user32.GetDlgItem(h, 1002)
    idx, _ = find_row("flaky.bin", 2)
    ui.activate(h)
    # click the row to select it (clears previous selection)
    l, t, r, b = ui.rect_of(lv)
    ui.click_screen(l + 120, t + 33 + idx * 41 + 20)
    time.sleep(0.25)
    ui.cmd(CMD["RESUME"])
    idx, c = find_row("flaky.bin", 15, pred=lambda x: x[6] == "已完成")
    check(ctx.results, "s5 retry after fix succeeds", c is not None and c[3] == "100.0%", c and c[6])
    out = os.path.join(DOWNLOADS, "flaky.bin")
    check(ctx.results, "s5 retried file sha256 matches source", os.path.exists(out) and sha256_file(out) == sha256_file(flaky))



# ---------------------------------------------------------------------------
# Scenario 6: clipboard monitor
# ---------------------------------------------------------------------------
def set_clipboard(text):
    """Set the Windows clipboard to `text` directly (CF_UNICODETEXT), independent of Tk."""
    k32 = ctypes.windll.kernel32
    k32.GlobalAlloc.restype = ctypes.c_void_p
    k32.GlobalAlloc.argtypes = [ctypes.c_uint, ctypes.c_size_t]
    k32.GlobalLock.restype = ctypes.c_void_p
    k32.GlobalLock.argtypes = [ctypes.c_void_p]
    k32.GlobalUnlock.argtypes = [ctypes.c_void_p]
    ui.user32.OpenClipboard.argtypes = [ctypes.c_void_p]
    ui.user32.SetClipboardData.restype = ctypes.c_void_p
    ui.user32.SetClipboardData.argtypes = [ctypes.c_uint, ctypes.c_void_p]
    data = (text + "\0").encode("utf-16-le")
    opened = False
    for _ in range(20):
        if ui.user32.OpenClipboard(None):
            opened = True
            break
        time.sleep(0.05)
    if not opened:
        raise RuntimeError("cannot open clipboard")
    try:
        ui.user32.EmptyClipboard()
        h = k32.GlobalAlloc(0x0002, len(data))
        p = k32.GlobalLock(h)
        ctypes.memmove(p, data, len(data))
        k32.GlobalUnlock(h)
        ui.user32.SetClipboardData(13, h)  # CF_UNICODETEXT
    finally:
        ui.user32.CloseClipboard()
    time.sleep(0.35)


def s6_clipboard(ctx):
    print("[s6_clipboard]")
    # defaults: monitor on, show dialog on, auto-start off
    url = "http://127.0.0.1:8799/report.pdf?clip=1"
    set_clipboard(url)
    dlg = ui.find_dialog("Dl8AddDlg", 4.0)
    check(ctx.results, "s6 copying URL opens Add dialog", bool(dlg))
    if dlg:
        txt = ui.get_text(ui.user32.GetDlgItem(dlg, ADD_URL))
        check(ctx.results, "s6 Add dialog prefilled with clipboard URL", txt.strip() == url, txt)
        ui.activate(dlg)
        ui.click_control(dlg, 2, x_off=40)  # Cancel
        time.sleep(0.5)
        check(ctx.results, "s6 dialog cancelled", not ui.find_dialog("Dl8AddDlg", 0.6))
    # same text again -> deduplicated, no dialog
    set_clipboard(url)
    time.sleep(1.2)
    check(ctx.results, "s6 same clipboard text not re-triggered", not ui.find_dialog("Dl8AddDlg", 0.2))
    # non-URL text ignored
    set_clipboard("just some random text without a link")
    time.sleep(0.8)
    check(ctx.results, "s6 non-URL clipboard ignored", not ui.find_dialog("Dl8AddDlg", 0.2))
    # enable direct start + hide dialog; change registry after exit (exit saves settings), then restart
    exit_app(ctx)
    reg_set("ClipboardAutoStart", 1)
    reg_set("ShowAddDialog", 0)
    start_app(ctx)
    url2 = "http://127.0.0.1:8799/song.mp3?clip=2"
    set_clipboard(url2)
    idx, c = find_row("song.mp3", 8)
    check(ctx.results, "s6 direct start adds download without dialog", c is not None and not ui.find_dialog("Dl8AddDlg", 0.2), c and c[:7])
    check(ctx.results, "s6 direct start shows no dialog", not ui.find_dialog("Dl8AddDlg", 0.2))
    # our own Copy URL action must not re-trigger the monitor
    idx, c = find_row("song.mp3", 6, pred=lambda x: x[6] == "已完成")
    n_before = ui.list_count()
    if idx is not None:
        # click the row to select it (row index in list: search by name again)
        h = ui.find_main()
        lv = ui.user32.GetDlgItem(h, 1002)
        cur_idx, _ = find_row("song.mp3", 2)
        l, t, r, b = ui.rect_of(lv)
        ui.click_screen(l + 120, t + 33 + cur_idx * 41 + 20)
        time.sleep(0.25)
        ui.cmd(CMD["COPY_URL"])
        time.sleep(1.2)
        check(ctx.results, "s6 own Copy URL does not trigger clipboard monitor", ui.list_count() == n_before and not ui.find_dialog("Dl8AddDlg", 0.2), (n_before, ui.list_count()))
    # restore defaults and restart
    exit_app(ctx)
    reg_set("ClipboardAutoStart", 0)
    reg_set("ShowAddDialog", 1)
    start_app(ctx)


# ---------------------------------------------------------------------------
# Scenario 7: command line & single instance hand-off
# ---------------------------------------------------------------------------
def s7_cli(ctx):
    print("[s7_cli]")
    # second instance hands the URL to the running instance via WM_COPYDATA
    second = subprocess.Popen([EXE, "http://127.0.0.1:8799/movie.mp4?cli=1"])
    try:
        rc = second.wait(timeout=5)
    except Exception:
        second.kill()
        rc = None
    check(ctx.results, "s7 second instance exits quickly", rc == 0, rc)
    dlg = ui.find_dialog("Dl8AddDlg", 4.0)
    check(ctx.results, "s7 single-instance hand-off opens Add dialog in first instance", bool(dlg))
    if dlg:
        txt = ""
        end = time.time() + 3.0
        while time.time() < end:
            txt = ui.get_text(ui.user32.GetDlgItem(dlg, ADD_URL))
            if "movie.mp4?cli=1" in txt:
                break
            time.sleep(0.1)
        check(ctx.results, "s7 dialog prefilled with handed-off URL", "movie.mp4?cli=1" in txt, txt)
        ui.activate(dlg)
        ui.click_control(dlg, 1, x_off=40)
        time.sleep(0.5)
    idx, c = find_row("movie.mp4", 12, pred=lambda x: x[6] == "已完成")
    check(ctx.results, "s7 handed-off task downloads & completes", c is not None and c[11] != "", c and c[:7])
    out = os.path.join(DOWNLOADS, "movie.mp4")
    check(ctx.results, "s7 handed-off file sha256 matches", os.path.exists(out) and sha256_file(out) == sha256_file(os.path.join(SERVE, "movie.mp4")))
    # fresh launch with a CLI URL + a local .txt URL list
    exit_app(ctx)
    lst = os.path.join(SERVE, "urls.txt")
    with open(lst, "w", encoding="utf-8") as f:
        f.write("# test list\nhttp://127.0.0.1:8799/archive.zip?cli=2\nhttp://127.0.0.1:8799/setup.exe?cli=3\n")
    start_app(ctx, args=["http://127.0.0.1:8799/report.pdf?cli=4", lst])
    dlg = ui.find_dialog("Dl8AddDlg", 5.0)
    check(ctx.results, "s7 CLI args open Add dialog on startup", bool(dlg))
    if dlg:
        txt = ""
        end = time.time() + 3.0
        while time.time() < end:
            txt = ui.get_text(ui.user32.GetDlgItem(dlg, ADD_URL))
            if "archive.zip?cli=2" in txt and "setup.exe?cli=3" in txt:
                break
            time.sleep(0.1)
        check(ctx.results, "s7 CLI URL + txt list expanded", ("cli=4" in txt and "archive.zip?cli=2" in txt and "setup.exe?cli=3" in txt), txt.replace("\r\n", " | "))
        ui.activate(dlg)
        ui.click_control(dlg, 1, x_off=40)
        time.sleep(0.5)
    idx, c = find_row("report.pdf", 12, pred=lambda x: x[6] == "已完成")
    check(ctx.results, "s7 CLI URL task completes", c is not None, c and c[:7])
    idx, c = find_row("archive.zip", 12, pred=lambda x: x[6] == "已完成")
    check(ctx.results, "s7 txt list task 1 completes", c is not None, c and c[:7])
    idx, c = find_row("setup.exe", 12, pred=lambda x: x[6] == "已完成")
    check(ctx.results, "s7 txt list task 2 completes", c is not None, c and c[:7])
    out = os.path.join(DOWNLOADS, "setup.exe")
    check(ctx.results, "s7 txt list file sha256 matches", os.path.exists(out) and sha256_file(out) == sha256_file(os.path.join(SERVE, "setup.exe")))


# ---------------------------------------------------------------------------
# Scenario 8: categories, filtering, sorting, multi-select, context menu,
#             double-click, properties, delete vs remove
# ---------------------------------------------------------------------------
def tree_items():
    return ui.get_tree_text()


def find_tree_hitem(label_prefix):
    items = tree_items()
    for depth, hitem, text in items:
        if text.startswith(label_prefix):
            return hitem, text
    return None, None


def tree_select(prefix):
    h = ui.find_main()
    tv = ui.user32.GetDlgItem(h, 1001)
    hitem, text = find_tree_hitem(prefix)
    if hitem:
        ui.user32.SendMessageW(tv, 0x110B, 9, hitem)  # TVM_SELECTITEM TVGN_CARET
        time.sleep(0.35)
    return text


def hscroll_to_start():
    h = ui.find_main()
    lv = ui.user32.GetDlgItem(h, 1002)
    # LVM_SCROLL (0x1014) with negative dx
    ui.user32.SendMessageW(lv, 0x1014, -5000, 0)
    time.sleep(0.1)


def click_cell(row, col):
    ui.activate(ui.find_main())
    """Click a list cell with the real mouse (handles horizontal scroll by scrolling to 0)."""
    hscroll_to_start()
    h = ui.find_main()
    lv = ui.user32.GetDlgItem(h, 1002)
    l, t, r, b = ui.rect_of(lv)
    widths = [ui.user32.SendMessageW(lv, 0x101D, c, 0) for c in range(12)]  # LVM_GETCOLUMNWIDTH
    x = l + 2 + sum(widths[:col]) + widths[col] // 2
    y = t + 33 + row * 41 + 20
    ui.click_screen(x, y)


def dblclick_row(row):
    ui.activate(ui.find_main())
    hscroll_to_start()
    h = ui.find_main()
    lv = ui.user32.GetDlgItem(h, 1002)
    l, t, r, b = ui.rect_of(lv)
    x, y = l + 120, t + 33 + row * 41 + 20
    ui.user32.SetCursorPos(x, y)
    time.sleep(0.05)
    for _ in range(2):
        ui.user32.mouse_event(0x0002, 0, 0, 0, 0)
        ui.user32.mouse_event(0x0004, 0, 0, 0, 0)
        time.sleep(0.04)
    time.sleep(0.5)


def rclick_row(row):
    ui.activate(ui.find_main())
    hscroll_to_start()
    h = ui.find_main()
    lv = ui.user32.GetDlgItem(h, 1002)
    l, t, r, b = ui.rect_of(lv)
    x, y = l + 120, t + 33 + row * 41 + 20
    ui.click_screen(x, y, right=True)
    time.sleep(0.45)


def grab_menu_shot(name):
    """Capture the main window + open context menu."""
    import ctypes
    from ctypes import wintypes
    from PIL import ImageGrab
    u = ui.user32
    u.FindWindowW.restype = wintypes.HWND
    u.FindWindowW.argtypes = [wintypes.LPCWSTR, wintypes.LPCWSTR]
    main = ui.find_main()
    menu = u.FindWindowW("#32768", None)
    rc = wintypes.RECT()
    u.GetWindowRect(main, ctypes.byref(rc))
    mr = wintypes.RECT()
    if menu:
        u.GetWindowRect(menu, ctypes.byref(mr))
    x0 = min(rc.left, mr.left if menu else rc.left) - 20
    y0 = min(rc.top, mr.top if menu else rc.top) - 20
    x1 = max(rc.right, mr.right if menu else rc.right) + 20
    y1 = max(rc.bottom, mr.bottom if menu else rc.bottom) + 20
    img = ImageGrab.grab(all_screens=True).crop((x0, y0, x1, y1))
    out = os.path.join(TMP_SHOTS, name)
    os.makedirs(TMP_SHOTS, exist_ok=True)
    img.save(out)
    return out


def s8_ui(ctx):
    print("[s8_ui]")
    ui.activate(ui.find_main())
    # make sure we have one completed task of each category
    for fname in ["report.pdf", "archive.zip", "setup.exe", "movie.mp4", "song.mp3"]:
        present = [c for _, c in rows() if c and c[0] == fname and c[6] == "已完成"]
        if not present:
            add_via_dialog("http://127.0.0.1:8799/%s?ui=1" % fname)
            find_row(fname, 12, pred=lambda x: x[6] == "已完成")
    time.sleep(0.8)
    hscroll_to_start()
    # --- totals from tasks.json & tree labels ---
    tasks = json.load(open(os.path.join(DATA, "tasks.json"), encoding="utf-8"))["tasks"]
    items = tree_items()
    texts = [x[2] for x in items]
    exp_all = sum(1 for t in tasks if t["status"] != "Removed")
    exp_done = sum(1 for t in tasks if t["status"] == "Complete")
    exp_active = sum(1 for t in tasks if t["status"] in ("Active", "Waiting"))
    exp_paused = sum(1 for t in tasks if t["status"] == "Paused")
    exp_err = sum(1 for t in tasks if t["status"] == "Error")
    def label_count(prefix):
        for x in texts:
            if x.startswith(prefix + " (") and x.endswith(")"):
                try:
                    return int(x[len(prefix) + 2:-1])
                except Exception:
                    return None
        return None
    check(ctx.results, "s8 tree root labels localised", "下載狀態" in texts and "檔案分類" in texts, texts[:3])
    check(ctx.results, "s8 tree 全部下載 count", label_count("全部下載") == exp_all, (exp_all, label_count("全部下載")))
    check(ctx.results, "s8 tree 正在下載 count", label_count("正在下載") == exp_active, (exp_active, label_count("正在下載")))
    check(ctx.results, "s8 tree 已完成 count", label_count("已完成") == exp_done, (exp_done, label_count("已完成")))
    check(ctx.results, "s8 tree 已暫停 count", label_count("已暫停") == exp_paused, (exp_paused, label_count("已暫停")))
    check(ctx.results, "s8 tree 錯誤 count", label_count("錯誤") == exp_err, (exp_err, label_count("錯誤")))
    # every category: tree count must equal the number of rows shown when filtering on it, and
    # every shown row must display that category label in the 分類 column
    tree_select("全部下載")
    all_rows = [c for _, c in rows()]
    cat_sum = 0
    for cat in ["影片", "音樂", "圖片", "文件", "壓縮檔", "軟體", "其他"]:
        n = label_count(cat)
        cat_sum += n or 0
        tree_select(cat)
        cnt = ui.list_count()
        cat_rows = [c for _, c in rows()]
        ok = n is not None and cnt == n and all(c[8] == cat for c in cat_rows)
        check(ctx.results, "s8 tree category %s count matches filtered rows" % cat, ok, (n, cnt, [c[0] for c in cat_rows]))
    check(ctx.results, "s8 category counts add up to all tasks", cat_sum == exp_all, (cat_sum, exp_all))
    tree_select("全部下載")
    # --- filter by tree click ---
    n_video = label_count("影片")
    tree_select("影片")
    cnt = ui.list_count()
    vids = [c for _, c in rows()]
    check(ctx.results, "s8 filter 影片 shows only video rows", cnt == n_video and cnt >= 1 and all(c[8] == "影片" for c in vids), (cnt, n_video, [c[0] for c in vids]))
    tree_select("已完成")
    done_rows = [c for _, c in rows()]
    check(ctx.results, "s8 filter 已完成 shows only completed", len(done_rows) == exp_done and all(c[6] == "已完成" for c in done_rows), len(done_rows))
    tree_select("全部下載")
    all_cnt = ui.list_count()
    check(ctx.results, "s8 filter 全部下載 restores all rows", all_cnt == exp_all, (all_cnt, exp_all))
    # --- sorting by clicking 檔名 header ---
    h = ui.find_main()
    lv = ui.user32.GetDlgItem(h, 1002)
    hdr = ui.user32.SendMessageW(lv, 0x1019, 0, 0)  # LVM_GETHEADER (0x101F?) check below
    l, t, r, b = ui.rect_of(lv)
    # click inside first header column (x = left + 60, y = top + 16)
    ui.click_screen(l + 60, t + 16)
    time.sleep(0.45)
    names_asc = [c[0] for _, c in rows()]
    check(ctx.results, "s8 click column header sorts ascending", names_asc == sorted(names_asc, key=lambda s: s.lower()) and len(names_asc) >= 3, names_asc[:5])
    ui.click_screen(l + 60, t + 16)
    time.sleep(0.45)
    names_desc = [c[0] for _, c in rows()]
    check(ctx.results, "s8 second click sorts descending", names_desc == sorted(names_desc, key=lambda s: s.lower(), reverse=True), names_desc[:5])
    # selection must survive polling updates (no jumping)
    click_cell(0, 0)
    time.sleep(0.2)
    sel_before = selected_count()
    first_sel = [c[0] for _, c in rows()][0]
    time.sleep(2.0)
    check(ctx.results, "s8 selection preserved during polls", selected_count() == sel_before == 1, (sel_before, selected_count()))
    # --- multi-select with ctrl+click ---
    clear_selection()
    click_cell(0, 0)
    time.sleep(0.15)
    lv_l, lv_t, _, _ = ui.rect_of(lv)
    x = lv_l + 120
    y = lv_t + 33 + 1 * 41 + 20
    ui.user32.SetCursorPos(x, y)
    ui.user32.keybd_event(0x11, 0, 0, 0)  # Ctrl down
    ui.user32.mouse_event(0x0002, 0, 0, 0, 0)
    ui.user32.mouse_event(0x0004, 0, 0, 0, 0)
    ui.user32.keybd_event(0x11, 0, 2, 0)
    time.sleep(0.3)
    check(ctx.results, "s8 ctrl+click multi-select", selected_count() == 2, selected_count())
    # --- right-click context menu ---
    rclick_row(0)
    menu = ui.user32.FindWindowW("#32768", None)
    check(ctx.results, "s8 right-click opens context menu", bool(menu))
    if menu:
        out = grab_menu_shot("context_menu.png")
        copy_doc_shot(out, "context-menu.png")
        ui.user32.keybd_event(0x1B, 0, 0, 0)
        ui.user32.keybd_event(0x1B, 0, 2, 0)
        time.sleep(0.35)
        check(ctx.results, "s8 context menu closes with Esc", not ui.user32.FindWindowW("#32768", None))
    # --- properties dialog from double-click on paused task ---
    add_via_dialog("http://127.0.0.1:8798/testfile.bin", out="props_test.bin", start=False)
    idx, c = find_row("props_test.bin", 8, pred=lambda x: x[6] == "已暫停")
    check(ctx.results, "s8 paused-on-add task appears as 已暫停", c is not None, c and c[6])
    tree_select("全部下載")
    time.sleep(0.2)
    idx, _ = find_row("props_test.bin", 3)
    # make sure nothing else is selected and it is the only selected row
    click_cell(idx, 0)
    time.sleep(0.2)
    dblclick_row(idx)
    dlg = ui.find_dialog("Dl8PropsDlg", 3.0)
    check(ctx.results, "s8 double-click on unfinished task opens Properties", bool(dlg))
    if dlg:
        out = shot("Dl8PropsDlg", "props.png")
        copy_doc_shot(out, "properties.png")
        lim = ui.user32.GetDlgItem(dlg, 401)
        ui.set_text(lim, "128")
        ui.activate(dlg)
        ui.click_control(dlg, 1, x_off=40)
        time.sleep(0.6)
        tasks = json.load(open(os.path.join(DATA, "tasks.json"), encoding="utf-8"))["tasks"]
        tp = [x for x in tasks if x["name"] == "props_test.bin"]
        check(ctx.results, "s8 Properties OK applies per-task speed limit", bool(tp) and tp[0]["options"]["max_download_limit"] == 128 * 1024, tp and tp[0]["options"].get("max_download_limit"))
        if ui.find_msgbox(0.3):
            check(ctx.results, "s8 unexpected message box after Properties OK", False, ui.close_msgbox())
    # --- open folder on completed task (no error dialog) ---
    tree_select("已完成")
    time.sleep(0.3)
    idx, _ = find_row("report.pdf", 3)
    if idx is not None:
        click_cell(idx, 0)
        time.sleep(0.2)
        ui.cmd(CMD["OPEN_FOLDER"])
        time.sleep(1.0)
        check(ctx.results, "s8 Open Folder on completed task shows no error", not ui.find_msgbox(0.3))
    # --- remove from list keeps file ---
    tree_select("已完成")
    time.sleep(0.2)
    idx, _ = find_row("archive.zip", 3)
    path_zip = os.path.join(DOWNLOADS, "archive.zip")
    if idx is not None:
        click_cell(idx, 0)
        time.sleep(0.2)
        ui.cmd(CMD["REMOVE"])
        time.sleep(0.5)
        tasks = json.load(open(os.path.join(DATA, "tasks.json"), encoding="utf-8"))["tasks"]
        check(ctx.results, "s8 remove from list removes record only", not any(t["name"] == "archive.zip" for t in tasks) and os.path.exists(path_zip) and find_row("archive.zip", 0.2)[0] is None)
    # --- delete: cancel, then delete without files, then delete with files ---
    idx, _ = find_row("setup.exe", 3)
    path_setup = os.path.join(DOWNLOADS, "setup.exe")
    if idx is not None:
        click_cell(idx, 0)
        time.sleep(0.2)
        ui.cmd(CMD["DELETE"])
        dlg = ui.find_dialog("Dl8DelDlg", 2.5)
        check(ctx.results, "s8 delete shows confirmation dialog", bool(dlg))
        if dlg:
            out = shot("Dl8DelDlg", "delete.png")
            copy_doc_shot(out, "delete-confirm.png")
            ui.activate(dlg)
            ui.click_control(dlg, 2, x_off=40)  # Cancel
            time.sleep(0.5)
            check(ctx.results, "s8 delete cancel keeps task", find_row("setup.exe", 1.0)[0] is not None)
        ui.cmd(CMD["DELETE"])
        dlg = ui.find_dialog("Dl8DelDlg", 2.5)
        if dlg:
            ui.activate(dlg)
            ui.click_control(dlg, 1, x_off=40)  # OK without erasing files
            time.sleep(0.6)
            tasks = json.load(open(os.path.join(DATA, "tasks.json"), encoding="utf-8"))["tasks"]
            check(ctx.results, "s8 delete without file option removes record, keeps file", not any(t["name"] == "setup.exe" for t in tasks) and os.path.exists(path_setup))
    tree_select("已完成")
    time.sleep(0.25)
    idx, _ = find_row("movie.mp4", 3)
    path_movie = os.path.join(DOWNLOADS, "movie.mp4")
    if idx is not None:
        click_cell(idx, 0)
        time.sleep(0.2)
        ui.cmd(CMD["DELETE"])
        dlg = ui.find_dialog("Dl8DelDlg", 2.5)
        if dlg:
            ui.activate(dlg)
            ui.click_control(dlg, 301, x_off=14)  # tick "also delete files"
            time.sleep(0.15)
            ui.click_control(dlg, 1, x_off=40)
            time.sleep(0.7)
            tasks = json.load(open(os.path.join(DATA, "tasks.json"), encoding="utf-8"))["tasks"]
            check(ctx.results, "s8 delete with file option removes file too", not any(t["name"] == "movie.mp4" for t in tasks) and not os.path.exists(path_movie))
    # --- delete a paused task with files (.aria2 control file) ---
    tree_select("已暫停")
    time.sleep(0.25)
    idx, c = find_row("props_test.bin", 3)
    if idx is not None:
        click_cell(idx, 0)
        time.sleep(0.2)
        ui.cmd(CMD["DELETE"])
        dlg = ui.find_dialog("Dl8DelDlg", 2.5)
        if dlg:
            ui.activate(dlg)
            ui.click_control(dlg, 301, x_off=14)
            time.sleep(0.15)
            ui.click_control(dlg, 1, x_off=40)
            time.sleep(0.7)
            check(ctx.results, "s8 paused task and its files deleted", not os.path.exists(os.path.join(DOWNLOADS, "props_test.bin")) and not os.path.exists(os.path.join(DOWNLOADS, "props_test.bin.aria2")))
    tree_select("全部下載")
    time.sleep(0.25)


# ---------------------------------------------------------------------------
# Scenario 9: options persistence + 4-language UI switching
# ---------------------------------------------------------------------------
def opt_tab_click(dlg, idx):
    tab = ui.user32.GetDlgItem(dlg, 500)
    l, t, r, b = ui.rect_of(tab)
    centers = [45, 105, 176, 250, 310, 365]
    ui.click_screen(l + centers[idx], t + 24)
    time.sleep(0.35)


def chrome_reg_value():
    try:
        with winreg.OpenKey(winreg.HKEY_CURRENT_USER, CHROME_NM_KEY) as k:
            v, _ = winreg.QueryValueEx(k, "")
            return v
    except Exception:
        return None


def nmhost_call(msg, timeout=15):
    data = json.dumps(msg).encode("utf-8")
    p = subprocess.Popen([NMHOST], stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.PIPE)
    out, _err = p.communicate(struct.pack("<I", len(data)) + data, timeout=timeout)
    if len(out) < 4:
        return {"ok": False, "error": "no framed reply", "raw": out.decode("utf-8", "replace")}
    n = struct.unpack("<I", out[:4])[0]
    return json.loads(out[4:4 + n].decode("utf-8"))


def child_texts(parent):
    res = []
    EnumProc = ctypes.WINFUNCTYPE(ctypes.c_bool, wintypes.HWND, wintypes.LPARAM)

    def cb(hwnd, _lp):
        t = ui.get_text(hwnd)
        if t:
            res.append(t)
        return True

    ui.user32.EnumChildWindows(parent, EnumProc(cb), 0)
    return res


def s9_options_i18n(ctx):
    print("[s9_options_i18n]")
    ui.activate(ui.find_main())
    ui.cmd(CMD["OPTIONS"])
    dlg = ui.find_dialog("Dl8OptionsDlg", 3.0)
    check(ctx.results, "s9 options dialog opens", bool(dlg))
    opt_tab_click(dlg, 1)
    conc = ui.user32.GetDlgItem(dlg, 520)
    ui.set_text(conc, "7")
    ui.click_control(dlg, 1, x_off=40)  # OK
    time.sleep(0.8)
    check(ctx.results, "s9 OK closes dialog and saves", not ui.find_dialog("Dl8OptionsDlg", 0.5) and reg_get("MaxConcurrent") == 7, reg_get("MaxConcurrent"))
    # restart and verify persistence
    exit_app(ctx)
    start_app(ctx)
    ui.cmd(CMD["OPTIONS"])
    dlg = ui.find_dialog("Dl8OptionsDlg", 3.0)
    opt_tab_click(dlg, 1)
    check(ctx.results, "s9 setting persisted across restart", ui.get_text(ui.user32.GetDlgItem(dlg, 520)) == "7", ui.get_text(ui.user32.GetDlgItem(dlg, 520)))
    # validation error does not close the dialog
    ui.set_text(ui.user32.GetDlgItem(dlg, 520), "0")
    ui.click_control(dlg, 3, x_off=45)  # Apply
    time.sleep(0.6)
    mb = ui.find_msgbox(1.2)
    msg = ui.close_msgbox() if mb else None
    check(ctx.results, "s9 invalid value shows localised error, dialog stays open", mb is not None and bool(ui.find_dialog("Dl8OptionsDlg", 0.3)) and reg_get("MaxConcurrent") == 7, msg)
    ui.set_text(ui.user32.GetDlgItem(dlg, 520), "5")
    # language switching via Apply (dialog reopens in the new language), one language per iteration
    expected = [
        (1, "Options", "Ready", "Downloading ", "Download Status", "File Categories", "en"),
        (2, "选项", "就绪", "下载中 ", "下载状态", "文件分类", "zhcn"),
        (3, "オプション", "準備完了", "ダウンロード中 ", "ダウンロード状態", "ファイル分類", "ja"),
        (0, "選項", "就緒", "下載中 ", "下載狀態", "檔案分類", "zhtw"),
    ]
    for num, (idx, title, ready, downloading, root1, root2, tag) in enumerate(expected):
        if not ui.find_dialog("Dl8OptionsDlg", 0.2):
            ui.activate(ui.find_main())
            ui.cmd(CMD["OPTIONS"])
            dlg = ui.find_dialog("Dl8OptionsDlg", 3.0)
        else:
            dlg = ui.find_dialog("Dl8OptionsDlg", 0.5)
        opt_tab_click(dlg, 0)
        ui.click_control(dlg, 501, x_off=40)  # open language combo
        time.sleep(0.3)
        ui.user32.keybd_event(0x24, 0, 0, 0)  # VK_HOME
        ui.user32.keybd_event(0x24, 0, 2, 0)
        time.sleep(0.1)
        for _ in range(idx):
            ui.user32.keybd_event(0x28, 0, 0, 0)  # VK_DOWN
            ui.user32.keybd_event(0x28, 0, 2, 0)
            time.sleep(0.08)
        ui.user32.keybd_event(0x0D, 0, 0, 0)  # VK_RETURN
        ui.user32.keybd_event(0x0D, 0, 2, 0)
        time.sleep(0.3)
        ui.click_control(dlg, 3, x_off=45)  # Apply
        time.sleep(1.0)
        dlg2 = ui.find_dialog("Dl8OptionsDlg", 2.0)
        check(ctx.results, "s9 Apply language %s reopens dialog translated" % tag, bool(dlg2) and ui.window_text(dlg2) == title, (ui.window_text(dlg2) if dlg2 else None, title))
        dlg = dlg2 or dlg
        if dlg:
            out = shot("Dl8OptionsDlg", "options_%s.png" % tag)
            if out:
                copy_doc_shot(out, "options-%s.png" % tag if tag != "zhtw" else "options.png")
        time.sleep(0.3)
        out = shot("Dl8MainWindow", "main_%s.png" % tag)
        if out:
            copy_doc_shot(out, "main-%s.png" % tag)
        t = tree_items()
        ttexts = [x[2] for x in t]
        sb0 = ui.status_text(0)
        sb1 = ui.status_text(1)
        check(ctx.results, "s9 main tree roots localised (%s)" % tag, root1 in ttexts and root2 in ttexts, ttexts[:3])
        check(ctx.results, "s9 status bar localised (%s)" % tag, sb1.startswith(downloading) and sb0 in (ready, "Connected to aria2" if tag == "en" else ("已連線至 aria2" if tag == "zhtw" else ("已连接到 aria2" if tag == "zhcn" else "aria2 に接続しました"))), (sb0, sb1))
        if dlg:
            ui.click_control(dlg, 1, x_off=40)  # OK closes
            time.sleep(0.7)
    time.sleep(0.4)
    check(ctx.results, "s9 back to Traditional Chinese", reg_get("Language") == 0 and ui.status_text(1).startswith("下載中 "), (reg_get("Language"), ui.status_text(1)))


# ---------------------------------------------------------------------------
# Scenario 10: floating window, tray hide/restore, exit confirmation, orphan check
# ---------------------------------------------------------------------------
def s10_tray(ctx):
    print("[s10_tray]")
    h = ui.find_main()
    fl = ui.user32.FindWindowW("Dl8Float", None)
    check(ctx.results, "s10 floating window visible", bool(fl) and ui.user32.IsWindowVisible(fl))
    if fl:
        out = shot("Dl8Float", "float.png", pad=6)
        copy_doc_shot(out, "floating.png")
    # enable minimize-to-tray and close-to-tray via Options -> 一般
    ui.activate(h)
    ui.cmd(CMD["OPTIONS"])
    dlg = ui.find_dialog("Dl8OptionsDlg", 3.0)
    check(ctx.results, "s10 options open", bool(dlg))
    if dlg:
        opt_tab_click(dlg, 0)
        ui.click_control(dlg, 509, x_off=14)  # 最小化到系統匣
        ui.click_control(dlg, 510, x_off=14)  # 關閉主視窗時最小化到系統匣
        time.sleep(0.15)
        ui.click_control(dlg, 1, x_off=40)
        time.sleep(0.8)
        check(ctx.results, "s10 tray options saved", reg_get("MinimizeToTray") == 1 and reg_get("CloseToTray") == 1)
    # minimize -> hidden, process & aria2 alive
    ui.user32.PostMessageW(h, WM_SYSCOMMAND, SC_MINIMIZE, 0)
    time.sleep(0.6)
    check(ctx.results, "s10 minimize hides to tray (process alive)", not ui.user32.IsWindowVisible(h) and ctx.app.poll() is None and len(aria2_children(ctx.app_pid)) == 1)
    # tray double click -> restore
    ui.user32.PostMessageW(h, WM_APP_TRAY, 0, WM_LBUTTONDBLCLK)
    time.sleep(0.6)
    check(ctx.results, "s10 tray double-click restores window", ui.user32.IsWindowVisible(h))
    # floating window click -> restore (hide first via close-to-tray)
    ui.user32.PostMessageW(h, WM_CLOSE, 0, 0)
    time.sleep(0.6)
    check(ctx.results, "s10 close hides to tray when option enabled", not ui.user32.IsWindowVisible(h) and ctx.app.poll() is None and len(aria2_children(ctx.app_pid)) == 1)
    if not ui.user32.IsWindowVisible(h) and fl:
        ui.user32.PostMessageW(fl, 0x0201, 1, 0)  # WM_LBUTTONDOWN
        time.sleep(0.15)
        ui.user32.PostMessageW(fl, 0x0202, 0, 0)  # WM_LBUTTONUP
        time.sleep(0.6)
        check(ctx.results, "s10 clicking floating window restores main window", ui.user32.IsWindowVisible(h))
    # Alt+F4 behaves like the close button: with close-to-tray enabled it hides to the tray
    ui.activate(h)
    ui.user32.keybd_event(0x12, 0, 0, 0)  # Alt down
    ui.user32.keybd_event(0x73, 0, 0, 0)  # F4 down
    ui.user32.keybd_event(0x73, 0, 2, 0)  # F4 up
    ui.user32.keybd_event(0x12, 0, 2, 0)  # Alt up
    time.sleep(0.9)
    check(
        ctx.results,
        "s10 Alt+F4 hides to tray when close-to-tray enabled (process alive, no confirm box)",
        not ui.user32.IsWindowVisible(h) and ctx.app.poll() is None and len(aria2_children(ctx.app_pid)) == 1 and not ui.find_msgbox(0.2),
        (ui.user32.IsWindowVisible(h), ctx.app.poll(), len(aria2_children(ctx.app_pid))),
    )
    ui.user32.PostMessageW(h, WM_APP_TRAY, 0, WM_LBUTTONDBLCLK)
    time.sleep(0.6)
    check(ctx.results, "s10 tray double-click restores after Alt+F4 hide", ui.user32.IsWindowVisible(h))
    # Clicking the completion balloon/toast (NIN_BALLOONUSERCLICK = 0x0405) restores the window
    ui.user32.PostMessageW(h, WM_CLOSE, 0, 0)
    time.sleep(0.6)
    check(ctx.results, "s10 close-to-tray hides before notification click", not ui.user32.IsWindowVisible(h) and ctx.app.poll() is None)
    ui.user32.PostMessageW(h, WM_APP_TRAY, 0, 0x0405)
    time.sleep(0.6)
    check(ctx.results, "s10 notification click restores main window", ui.user32.IsWindowVisible(h), ui.user32.IsWindowVisible(h))
    # tray right-click menu
    ui.user32.PostMessageW(h, WM_APP_TRAY, 0, 0x0205)  # WM_RBUTTONUP
    time.sleep(0.6)
    menu = ui.user32.FindWindowW("#32768", None)
    check(ctx.results, "s10 tray right-click opens menu", bool(menu))
    if menu:
        try:
            out = grab_menu_shot("tray_menu.png")
            copy_doc_shot(out, "tray-menu.png")
        except Exception as e:
            print("  tray menu shot failed:", e)
        ui.user32.keybd_event(0x1B, 0, 0, 0)
        ui.user32.keybd_event(0x1B, 0, 2, 0)
        time.sleep(0.5)
        check(ctx.results, "s10 tray menu dismissed", not ui.user32.FindWindowW("#32768", None))
    # keep one unfinished (paused) task so that Exit asks for confirmation
    if not any(c and c[6] == "已暫停" for _, c in rows()):
        add_via_dialog("http://127.0.0.1:8798/testfile.bin", out="exit_pause.bin", start=False)
        find_row("exit_pause.bin", 6, pred=lambda x: x[6] == "已暫停")
    # Exit with confirmation: click Exit then answer the confirm box with "No" first, then "Yes"
    ui.user32.PostMessageW(h, 0x0111, CMD["EXIT"], 0)
    time.sleep(0.7)
    mb = ui.find_msgbox(1.5)
    check(ctx.results, "s10 exit with unfinished task asks confirmation", bool(mb))
    if mb:
        out = shot("#32770", "exit_confirm.png")
        # click "No" (second button) to verify the app stays
        btns = []
        EnumChildProc = ctypes.WINFUNCTYPE(ctypes.c_bool, wintypes.HWND, wintypes.LPARAM)
        def cb(ch, lp):
            cls = ctypes.create_unicode_buffer(64)
            ui.user32.GetClassNameW(ch, cls, 64)
            if cls.value == "Button":
                btns.append((ch, ui.window_text(ch)))
            return True
        ui.user32.EnumChildWindows(mb, EnumChildProc(cb), 0)
        no_btn = [b for b, t in btns if t.startswith("否") or t.lower().startswith("no")]
        if no_btn:
            ui.user32.PostMessageW(no_btn[0], 0x00F5, 0, 0)  # BM_CLICK
            time.sleep(0.6)
            check(ctx.results, "s10 answering No keeps app running", ctx.app.poll() is None and bool(ui.find_main()))
        ui.user32.PostMessageW(ui.find_main(), 0x0111, CMD["EXIT"], 0)
        time.sleep(0.7)
        if ui.find_msgbox(1.2):
            ui.close_msgbox()  # Yes
    end = time.time() + 10
    while time.time() < end and ctx.app.poll() is None:
        time.sleep(0.1)
    check(ctx.results, "s10 exit terminates app", ctx.app.poll() is not None, ctx.app.poll())
    end = time.time() + 6
    while time.time() < end and aria2_children(ctx.app_pid):
        time.sleep(0.15)
    check(ctx.results, "s10 no orphan aria2c.exe after exit", not aria2_children(ctx.app_pid), aria2_children(ctx.app_pid))
    tasks = json.load(open(os.path.join(DATA, "tasks.json"), encoding="utf-8"))["tasks"]
    check(ctx.results, "s10 tasks persisted on exit", any(t["name"] == "exit_pause.bin" for t in tasks))
    start_app(ctx)




# ---------------------------------------------------------------------------
# Scenario 11: BitTorrent (.torrent + magnet) with local tracker and aria2c seeder
# ---------------------------------------------------------------------------
def _bencode(obj):
    if isinstance(obj, int):
        return b"i" + str(obj).encode() + b"e"
    if isinstance(obj, bytes):
        return str(len(obj)).encode() + b":" + obj
    if isinstance(obj, str):
        return _bencode(obj.encode("utf-8"))
    if isinstance(obj, list):
        return b"l" + b"".join(_bencode(x) for x in obj) + b"e"
    if isinstance(obj, dict):
        out = b"d"
        for k in sorted(obj.keys(), key=lambda x: x if isinstance(x, bytes) else x.encode("utf-8")):
            out += _bencode(k) + _bencode(obj[k])
        return out + b"e"
    raise TypeError(type(obj))


class Tracker:
    """Minimal HTTP BitTorrent tracker returning one peer (the local aria2c seeder)."""
    def __init__(self, peer_port, port=8797):
        from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
        import urllib.parse
        self.port = port
        self.peer_port = peer_port
        self.announces = 0
        tracker = self

        class H(BaseHTTPRequestHandler):
            protocol_version = "HTTP/1.1"
            def log_message(self, *a):
                pass
            def do_GET(self):
                tracker.announces += 1
                peers = bytes([127, 0, 0, 1]) + tracker.peer_port.to_bytes(2, "big")
                body = _bencode({"interval": 3, "min interval": 2, "complete": 1, "incomplete": 0, "peers": peers})
                self.send_response(200)
                self.send_header("Content-Type", "text/plain")
                self.send_header("Content-Length", str(len(body)))
                self.end_headers()
                self.wfile.write(body)

        self.httpd = ThreadingHTTPServer(("127.0.0.1", port), H)
        self.httpd.daemon_threads = True
        self.httpd.handle_error = lambda request, client_address: None
        self.thread = threading.Thread(target=self.httpd.serve_forever, daemon=True)
        self.thread.start()

    def close(self):
        try:
            self.httpd.shutdown()
        except Exception:
            pass


def s11_bt(ctx):
    print("[s11_bt]")
    seed_dir = os.path.join(ROOT, "tests", "seed")
    os.makedirs(seed_dir, exist_ok=True)
    src = os.path.join(seed_dir, "bt_sample.bin")
    if not os.path.exists(src):
        import random
        r = random.Random(4242)
        with open(src, "wb") as f:
            f.write(bytes(r.getrandbits(8) for _ in range(20 * 16384)))
    data = open(src, "rb").read()
    piece_len = 16384
    pieces = b"".join(hashlib.sha1(data[i:i + piece_len]).digest() for i in range(0, len(data), piece_len))
    info = {"length": len(data), "name": "bt_sample.bin", "piece length": piece_len, "pieces": pieces}
    torrent = {"announce": "http://127.0.0.1:8797/announce", "info": info}
    tpath = os.path.join(seed_dir, "bt_sample.torrent")
    with open(tpath, "wb") as f:
        f.write(_bencode(torrent))
    info_hash = hashlib.sha1(_bencode(info)).hexdigest()
    tracker = Tracker(51413, 8797)
    aria2 = os.path.join(ROOT, "dist", "aria2c.exe")
    seed_log = open(os.path.join(LOG_DIR, "seeder.log"), "wb")
    seeder = subprocess.Popen(
        [aria2, "--dir=" + seed_dir, "--listen-port=51413", "--enable-dht=false", "--enable-dht6=false",
         "--bt-enable-lpd=false", "--enable-peer-exchange=true", "--seed-ratio=100.0", "--seed-time=120",
         "--bt-seed-unverified=true", "--follow-torrent=true", "--summary-interval=0", tpath],
        stdout=seed_log, stderr=subprocess.STDOUT)
    try:
        # give the seeder time to verify pieces and announce
        time.sleep(3.5)
        check(ctx.results, "s11 local tracker received announce from seeder", tracker.announces > 0, tracker.announces)
        # ---- (a) .torrent via Add dialog ----
        add_via_dialog(tpath)
        idx, c = find_row("bt_sample.bin", 45, pred=lambda x: x[6] == "已完成")
        check(ctx.results, "s11 .torrent download completes", c is not None, c and c[:8])
        out = os.path.join(DOWNLOADS, "bt_sample.bin")
        # aria2 may keep the .torrent metadata file next to the data? we check the data file
        check(ctx.results, "s11 .torrent file sha256 matches", os.path.exists(out) and sha256_file(out) == sha256_file(src))
        tasks = json.load(open(os.path.join(DATA, "tasks.json"), encoding="utf-8"))["tasks"]
        tt = [t for t in tasks if t["name"] == "bt_sample.bin"]
        check(ctx.results, "s11 torrent task source & metadata kept", bool(tt) and tt[0]["source"] == "Torrent" and len(tt[0].get("source_b64", "")) > 100, tt and tt[0]["source"])
        shot("Dl8MainWindow", "main_bt.png")
        # delete this task together with its file so the magnet test starts clean
        idx, _ = find_row("bt_sample.bin", 3)
        if idx is not None:
            click_cell(idx, 0)
            time.sleep(0.2)
            ui.cmd(CMD["DELETE"])
            dlg = ui.find_dialog("Dl8DelDlg", 2.5)
            if dlg:
                ui.activate(dlg)
                ui.click_control(dlg, 301, x_off=14)
                time.sleep(0.15)
                ui.click_control(dlg, 1, x_off=40)
                time.sleep(0.7)
        # ---- (b) magnet link (metadata GID -> followedBy real GID) ----
        magnet = "magnet:?xt=urn:btih:%s&dn=MagnetName&tr=http://127.0.0.1:8797/announce" % info_hash
        add_via_dialog(magnet)
        idx, c = find_row("bt_sample.bin", 50, pred=lambda x: x[6] == "已完成")
        check(ctx.results, "s11 magnet download completes & name updated from metadata", c is not None, c and c[:8])
        check(ctx.results, "s11 magnet file sha256 matches", os.path.exists(out) and sha256_file(out) == sha256_file(src))
        tasks = json.load(open(os.path.join(DATA, "tasks.json"), encoding="utf-8"))["tasks"]
        tm = [t for t in tasks if t["name"] == "bt_sample.bin"]
        check(ctx.results, "s11 magnet task followed metadata GID to real GID",
              bool(tm) and bool(tm[0].get("meta_gid")) and tm[0]["gid"] != tm[0]["meta_gid"], tm and (tm[0].get("meta_gid"), tm[0]["gid"]))
        shot("Dl8MainWindow", "main_bt_magnet.png")
    finally:
        try:
            seeder.terminate()
            seeder.wait(timeout=4)
        except Exception:
            try:
                seeder.kill()
            except Exception:
                pass
        seed_log.close()
        tracker.close()


# ---------------------------------------------------------------------------
# Scenario 12: Chrome integration option, native messaging host and extension
# ---------------------------------------------------------------------------
def s12_chrome(ctx):
    print("[s12_chrome]")
    h = ui.find_main()
    ui.activate(h)
    ui.cmd(CMD["OPTIONS"])
    dlg = ui.find_dialog("Dl8OptionsDlg", 3.0)
    check(ctx.results, "s12 options dialog opens", bool(dlg))
    if not dlg:
        return
    opt_tab_click(dlg, 5)
    cb = ui.user32.GetDlgItem(dlg, 600)
    status = ui.user32.GetDlgItem(dlg, 603)
    check(ctx.results, "s12 integration tab shows Chrome option (default off)", not ui.is_checked(cb) and ui.get_text(status) == "未啟用", ui.get_text(status))
    guard = ui.user32.GetDlgItem(dlg, 604)
    check(ctx.results, "s12 burst guard option defaults to on", bool(guard) and ui.is_checked(guard), guard)
    ext_dir = os.path.join(DATA, "chrome", "extension")
    ui.click_control(dlg, 600, x_off=14)
    time.sleep(0.3)
    check(ctx.results, "s12 enabling Chrome option previews pending registration", "請按" in ui.get_text(status), ui.get_text(status))
    out = shot("Dl8OptionsDlg", "options_integration.png")
    if out:
        copy_doc_shot(out, "options-integration.png")
    ui.click_control(dlg, 3, x_off=45)  # Apply
    time.sleep(0.9)
    check(ctx.results, "s12 Apply keeps dialog open after enabling Chrome", bool(ui.find_dialog("Dl8OptionsDlg", 0.2)))
    reg_path = chrome_reg_value()
    manifest_path = os.path.join(DATA, "chrome", "com.dl8.nmhost.json")
    check(ctx.results, "s12 ChromeIntegration persisted in registry", reg_get("ChromeIntegration") == 1, reg_get("ChromeIntegration"))
    check(ctx.results, "s12 native messaging host registered in HKCU", reg_path == manifest_path and os.path.isfile(manifest_path), reg_path)
    manifest = {}
    try:
        manifest = json.load(open(manifest_path, encoding="utf-8"))
    except Exception as e:
        print("  manifest read error:", e)
    check(ctx.results, "s12 native host manifest points to dl8-nmhost.exe", manifest.get("name") == "com.dl8.nmhost" and manifest.get("type") == "stdio" and os.path.normcase(manifest.get("path", "")) == os.path.normcase(NMHOST) and os.path.isfile(manifest.get("path", "")), manifest)
    check(ctx.results, "s12 allowed_origins contains the fixed extension id", manifest.get("allowed_origins") == ["chrome-extension://oldiiegaabmngjnkeoekmepddfoklmdg/"], manifest.get("allowed_origins"))
    ext_files = sorted(os.listdir(ext_dir)) if os.path.isdir(ext_dir) else []
    check(ctx.results, "s12 extension files written to LocalAppData", all(x in ext_files for x in ("manifest.json", "background.js", "popup.html", "popup.js", "icons")), ext_files)
    ext_manifest = {}
    try:
        ext_manifest = json.load(open(os.path.join(ext_dir, "manifest.json"), encoding="utf-8"))
    except Exception as e:
        print("  extension manifest read error:", e)
    check(ctx.results, "s12 extension manifest is MV3 with downloads + nativeMessaging", ext_manifest.get("manifest_version") == 3 and "downloads" in ext_manifest.get("permissions", []) and "nativeMessaging" in ext_manifest.get("permissions", []), ext_manifest.get("permissions"))
    st_text = ui.get_text(status)
    check(ctx.results, "s12 status label reports registered host and extension id", "已註冊" in st_text and "oldiiegaabmngjnkeoekmepddfoklmdg" in st_text, st_text)
    # Unchecking without applying and pressing Cancel must keep the applied state.
    ui.click_control(dlg, 600, x_off=14)
    time.sleep(0.2)
    ui.click_control(dlg, 2, x_off=40)  # Cancel
    time.sleep(0.6)
    check(ctx.results, "s12 Cancel discards the un-applied Chrome toggle", chrome_reg_value() == manifest_path and reg_get("ChromeIntegration") == 1)
    # Native messaging round trip (the same framed JSON protocol Chrome uses).
    ping = nmhost_call({"action": "ping"})
    check(ctx.results, "s12 native host answers ping", ping.get("ok") is True and ping.get("app") == "DL8", ping)
    fname = "chrome_%d.bin" % (int(time.time()) % 100000)
    src = os.path.join(SERVE, "file2m.bin")
    dst = os.path.join(SERVE, fname)
    shutil.copyfile(src, dst)
    url = "http://127.0.0.1:8799/" + fname
    add = nmhost_call({"action": "add", "url": url})
    check(ctx.results, "s12 native host forwards URL to running DL8", add.get("ok") is True and add.get("forwarded") is True, add)
    idx = None
    end = time.time() + 25
    while time.time() < end:
        i, c = find_row(fname, 0.4)
        if c and c[6] == "已完成":
            idx = i
            break
        time.sleep(0.2)
    check(ctx.results, "s12 Chrome hand-off downloaded without Add dialog", idx is not None and not ui.find_dialog("Dl8AddDlg", 0.2), idx)
    out_file = os.path.join(DOWNLOADS, fname)
    check(ctx.results, "s12 Chrome hand-off file SHA-256 matches", os.path.isfile(out_file) and sha256_file(out_file) == sha256_file(src))
    # Disable again and verify cleanup.
    ui.activate(h)
    ui.cmd(CMD["OPTIONS"])
    dlg = ui.find_dialog("Dl8OptionsDlg", 3.0)
    opt_tab_click(dlg, 5)
    cb = ui.user32.GetDlgItem(dlg, 600)
    guard = ui.user32.GetDlgItem(dlg, 604)
    check(ctx.results, "s12 option remains checked after reopening", ui.is_checked(cb))
    check(ctx.results, "s12 burst guard option stays on after reopening", ui.is_checked(guard))
    ui.click_control(dlg, 604, x_off=14)  # turn burst guard off
    time.sleep(0.15)
    ui.click_control(dlg, 600, x_off=14)
    time.sleep(0.2)
    ui.click_control(dlg, 3, x_off=45)
    time.sleep(0.8)
    check(ctx.results, "s12 burst guard can be disabled via option and persists", reg_get("ChromeBurstGuard") == 0, reg_get("ChromeBurstGuard"))
    check(ctx.results, "s12 disabling removes native messaging host registration", chrome_reg_value() is None and not os.path.exists(ext_dir) and not os.path.exists(manifest_path), chrome_reg_value())
    check(ctx.results, "s12 disable persisted", reg_get("ChromeIntegration") == 0, reg_get("ChromeIntegration"))
    check(ctx.results, "s12 status returns to disabled", ui.get_text(ui.user32.GetDlgItem(dlg, 603)) == "未啟用", ui.get_text(ui.user32.GetDlgItem(dlg, 603)))
    ui.click_control(dlg, 1, x_off=40)
    time.sleep(0.6)
    try:
        os.remove(dst)
    except OSError:
        pass


# ---------------------------------------------------------------------------
# Scenario 13: About dialog (DL8 branding, repository/site links, no FlashGet text)
# ---------------------------------------------------------------------------
def s13_about(ctx):
    print("[s13_about]")
    h = ui.find_main()
    ui.activate(h)
    check(ctx.results, "s13 main window title starts with DL8", ui.window_text(h).startswith("DL8"), ui.window_text(h))
    ui.cmd(CMD["ABOUT"])
    dlg = ui.find_dialog("Dl8AboutDlg", 3.0)
    check(ctx.results, "s13 About dialog opens with DL8 title", bool(dlg) and ui.window_text(dlg) == "關於 DL8", ui.window_text(dlg) if dlg else None)
    if dlg:
        time.sleep(0.3)
        texts = child_texts(dlg)
        joined = "\n".join(texts)
        check(ctx.results, "s13 About mentions repository URL", "https://github.com/abbychau/DL8" in joined, joined[:200])
        check(ctx.results, "s13 About mentions website URL", "https://abbychau.github.io/DL8/" in joined, joined[:200])
        check(ctx.results, "s13 About has no FlashGet wording", "FlashGet" not in joined and "flashget" not in joined.lower())
        check(ctx.results, "s13 About shows DL8 name and version", "DL8" in texts and any(t.startswith("版本 ") for t in texts), texts[:8])
        out = shot("Dl8AboutDlg", "about_new.png")
        if out:
            copy_doc_shot(out, "about.png")
        ui.click_control(dlg, 1, x_off=40)
        time.sleep(0.5)


# ---------------------------------------------------------------------------
# Scenario 14: dragging a real link from Chrome onto the floating / main window (OLE IDropTarget)
# ---------------------------------------------------------------------------
def enum_windows_with_title(substr):
    res = []
    EnumProc = ctypes.WINFUNCTYPE(ctypes.c_bool, wintypes.HWND, wintypes.LPARAM)

    def cb(hwnd, _lp):
        if ui.user32.IsWindowVisible(hwnd):
            buf = ctypes.create_unicode_buffer(512)
            ui.user32.GetWindowTextW(hwnd, buf, 512)
            if substr in buf.value:
                res.append(hwnd)
        return True

    ui.user32.EnumWindows(EnumProc(cb), 0)
    return res


def focus_window(hwnd):
    ui.user32.keybd_event(0x12, 0, 0, 0)  # Alt
    ui.user32.SetForegroundWindow(hwnd)
    ui.user32.keybd_event(0x12, 0, 2, 0)
    time.sleep(0.45)
    return ui.user32.GetForegroundWindow() == hwnd


def mouse_drag(x1, y1, x2, y2, steps=45):
    ui.user32.SetCursorPos(x1, y1)
    time.sleep(0.3)
    ui.user32.mouse_event(0x0002, 0, 0, 0, 0)  # LEFTDOWN
    time.sleep(0.25)
    for i in range(1, steps + 1):
        x = int(x1 + (x2 - x1) * i / steps)
        y = int(y1 + (y2 - y1) * i / steps)
        ui.user32.SetCursorPos(x, y)
        time.sleep(0.025)
    time.sleep(0.5)
    ui.user32.mouse_event(0x0004, 0, 0, 0, 0)  # LEFTUP


def s14_drag_link(ctx):
    print("[s14_drag_link]")
    chrome = None
    for p in (
        r"C:\Program Files\Google\Chrome\Application\chrome.exe",
        r"C:\Program Files (x86)\Google\Chrome\Application\chrome.exe",
    ):
        if os.path.isfile(p):
            chrome = p
            break
    check(ctx.results, "s14 Chrome available for real OLE link-drag test", chrome is not None, chrome)
    if not chrome:
        return
    profile = os.path.join(os.environ.get("TEMP", "."), "dl8_drag_profile_%d" % int(time.time() * 1000))
    page = "file:///" + os.path.join(SERVE, "dragtest.html").replace("\\", "/")
    ch = subprocess.Popen(
        [
            chrome,
            "--user-data-dir=" + profile,
            "--no-first-run",
            "--no-default-browser-check",
            "--disable-extensions",
            "--window-position=60,60",
            "--window-size=900,640",
            "--app=" + page,
        ],
        stdout=subprocess.DEVNULL,
        stderr=subprocess.DEVNULL,
    )
    chw = None
    try:
        end = time.time() + 15
        while time.time() < end:
            ws = enum_windows_with_title("DL8-DRAG-TEST")
            if ws:
                chw = ws[0]
                break
            time.sleep(0.25)
        check(ctx.results, "s14 Chrome test page window opens", bool(chw))
        if not chw:
            return
        time.sleep(2.2)  # let the page paint
        fg_ok = False
        for _ in range(5):
            if focus_window(chw):
                fg_ok = True
                break
            time.sleep(0.3)
        check(ctx.results, "s14 Chrome test window is foreground before drag", fg_ok)
        if not fg_ok:
            return
        cl, ct, cr, cb = ui.rect_of(chw)
        sx = (cl + cr) // 2
        sy = ct + int((cb - ct) * 0.45)
        expected_url = "http://127.0.0.1:8799/file2m.bin"
        # Wait until the blue test page has actually painted at the drag start point (Chrome's
        # window can appear before the renderer has drawn the page on a cold start).
        ready = False
        end = time.time() + 10
        while time.time() < end:
            try:
                from PIL import ImageGrab
                im = ImageGrab.grab()
                px = im.getpixel((sx, sy))
                if px[2] > 130 and px[0] < 90 and 50 < px[1] < 165:
                    ready = True
                    break
            except Exception:
                pass
            time.sleep(0.25)
        check(ctx.results, "s14 Chrome test page painted before drag", ready)
        if not ready:
            return
        focus_window(chw)
        time.sleep(0.2)

        # --- drop on floating window ---
        fl = ui.user32.FindWindowW("Dl8Float", None)
        check(ctx.results, "s14 floating window visible for drop", bool(fl) and bool(ui.user32.IsWindowVisible(fl)))
        if not fl:
            return
        fl_l, fl_t, fl_r, fl_b = ui.rect_of(fl)
        fx = (fl_l + fl_r) // 2
        fy = (fl_t + fl_b) // 2
        print("  float rect", (fl_l, fl_t, fl_r, fl_b), "drag to", (fx, fy), "from", (sx, sy))
        pt = wintypes.POINT(fx, fy)
        hw_at = ui.user32.WindowFromPoint(pt)
        cls = ctypes.create_unicode_buffer(128)
        ui.user32.GetClassNameW(hw_at, cls, 128)
        root = ui.user32.GetAncestor(hw_at, 2)  # GA_ROOT
        print("  WindowFromPoint", hw_at, cls.value, "root", root, "fl", fl, "fg", ui.user32.GetForegroundWindow())
        mouse_drag(sx, sy, fx, fy)
        dlg = ui.find_dialog("Dl8AddDlg", 4.0)
        check(ctx.results, "s14 link dropped on floating window opens Add dialog", bool(dlg))
        url_txt = ui.get_text(ui.user32.GetDlgItem(dlg, ADD_URL)) if dlg else ""
        check(ctx.results, "s14 floating window drop prefilled the link URL", url_txt.strip() == expected_url, url_txt)
        if dlg:
            ui.activate(dlg)
            ui.click_control(dlg, 2, x_off=40)
            time.sleep(0.7)
        check(ctx.results, "s14 Add dialog cancelled after floating drop", not ui.find_dialog("Dl8AddDlg", 0.3))

        # --- drop on main window (pick a point not covered by Chrome or the floating window) ---
        h = ui.find_main()
        ml, mt, mr, mb = ui.rect_of(h)
        cands = [
            (ml + int((mr - ml) * 0.82), mt + int((mb - mt) * 0.55)),
            (ml + int((mr - ml) * 0.72), mt + int((mb - mt) * 0.45)),
            (ml + int((mr - ml) * 0.78), mt + int((mb - mt) * 0.68)),
        ]

        def inside(x, y, rc, pad=12):
            return rc[0] - pad <= x <= rc[2] + pad and rc[1] - pad <= y <= rc[3] + pad

        chrome_rc = (cl, ct, cr, cb)
        float_rc = (fl_l, fl_t, fl_r, fl_b)
        mx = my = None
        for cx, cy in cands:
            if not inside(cx, cy, chrome_rc) and not inside(cx, cy, float_rc):
                mx, my = cx, cy
                break
        check(ctx.results, "s14 main window has a visible drop point", mx is not None, (mx, my))
        if mx is None:
            return
        for _ in range(5):
            if focus_window(chw):
                break
            time.sleep(0.3)
        check(ctx.results, "s14 Chrome foreground again before main-window drop", ui.user32.GetForegroundWindow() == chw)
        if ui.user32.GetForegroundWindow() == chw:
            mouse_drag(sx, sy, mx, my)
            dlg2 = ui.find_dialog("Dl8AddDlg", 4.0)
            url2 = ui.get_text(ui.user32.GetDlgItem(dlg2, ADD_URL)) if dlg2 else ""
            check(ctx.results, "s14 link dropped on main window opens Add dialog", bool(dlg2))
            check(ctx.results, "s14 main window drop prefilled the link URL", url2.strip() == expected_url, url2)
            if dlg2:
                ui.activate(dlg2)
                ui.click_control(dlg2, 2, x_off=40)
                time.sleep(0.7)
            check(ctx.results, "s14 Add dialog cancelled after main drop", not ui.find_dialog("Dl8AddDlg", 0.3))
    finally:
        if chw:
            try:
                pid = wintypes.DWORD()
                ui.user32.GetWindowThreadProcessId(chw, ctypes.byref(pid))
                ui.user32.PostMessageW(chw, WM_CLOSE, 0, 0)
                time.sleep(0.4)
                subprocess.run(["taskkill", "/PID", str(pid.value), "/T", "/F"], capture_output=True, timeout=10)
            except Exception:
                pass
        try:
            subprocess.run(["taskkill", "/PID", str(ch.pid), "/T", "/F"], capture_output=True, timeout=10)
        except Exception:
            pass
        time.sleep(0.6)
        shutil.rmtree(profile, ignore_errors=True)


SCENARIOS = [
    ("s1_download", s1_download),
    ("s2_pause_resume", s2_pause_resume),
    ("s3_restart", s3_restart),
    ("s4_speed", s4_speed),
    ("s5_error", s5_error),
    ("s6_clipboard", s6_clipboard),
    ("s7_cli", s7_cli),
    ("s8_ui", s8_ui),
    ("s9_options_i18n", s9_options_i18n),
    ("s10_tray", s10_tray),
    ("s11_bt", s11_bt),
    ("s12_chrome", s12_chrome),
    ("s13_about", s13_about),
    ("s14_drag_link", s14_drag_link),
]


ALL_SCENARIOS = [name for name, _ in SCENARIOS]

# E2E is split into small suites: run only the suite related to your change, e.g.
#   python tests\e2e.py --suite drag
#   python tests\e2e.py --suite chrome
#   python tests\e2e_drag.py
# `--all` is for release time only.
SUITES = {
    "download": ["s1_download", "s2_pause_resume", "s3_restart", "s4_speed", "s5_error"],
    "input": ["s6_clipboard", "s7_cli"],
    "ui": ["s8_ui", "s9_options_i18n"],
    "shell": ["s10_tray", "s13_about"],
    "bt": ["s11_bt"],
    "chrome": ["s12_chrome"],
    "drag": ["s14_drag_link"],
    "integrations": ["s12_chrome", "s13_about", "s14_drag_link"],
}


def print_usage():
    print("DL8 E2E 已分拆成 suite，請只跑和本次改動相關的 suite（不要每次跑全部）：\n")
    for name, items in SUITES.items():
        print("  --suite %-13s %s" % (name, " ".join(items)))
    print("  --all                         全部 %d 個情境（只在 release 前執行）" % len(SCENARIOS))
    print("\n也可以直接指定情境名稱，例如：python tests\\e2e.py s14_drag_link")
    print("快速拖放測試：python tests\\e2e_drag.py")


def resolve_targets(args):
    want = set()
    i = 0
    while i < len(args):
        a = args[i]
        i += 1
        if a == "--all" or a == "all":
            want.update(ALL_SCENARIOS)
            continue
        if a == "--suite":
            if i >= len(args):
                raise ValueError("--suite 需要名稱")
            names = args[i].split(",")
            i += 1
        elif a.startswith("--suite="):
            names = a.split("=", 1)[1].split(",")
        elif a in SUITES:
            names = [a]
        elif a in ALL_SCENARIOS:
            want.add(a)
            continue
        else:
            raise ValueError("unknown suite or scenario: %s" % a)
        for n in names:
            n = n.strip()
            if n not in SUITES:
                raise ValueError("unknown suite: %s" % n)
            want.update(SUITES[n])
    return want


def main(argv=None):
    args = list(sys.argv[1:] if argv is None else argv)
    if not args:
        print_usage()
        sys.exit(0)
    try:
        want = resolve_targets(args)
    except ValueError as e:
        print("ERROR:", e)
        print_usage()
        sys.exit(2)
    make_grab_script()
    import testenv
    testenv.prepare()
    if ui.find_main():
        print("ERROR: an existing DL8 window is open. Close it before running E2E so the test drives its own clean instance.")
        sys.exit(2)
    chosen = [name for name, _ in SCENARIOS if name in want]
    print("running scenarios:", " ".join(chosen))
    ctx = Ctx()
    try:
        reset_data()
        start_servers(ctx)
        start_app(ctx)
        for name, fn in SCENARIOS:
            if name not in want:
                continue
            fn(ctx)
    except Exception as e:
        import traceback
        traceback.print_exc()
        check(ctx.results, "EXCEPTION", False, str(e))
    finally:
        try:
            kill_app_tree(ctx)
        except Exception:
            pass
        stop_servers(ctx)
    passed = sum(1 for _, ok, _ in ctx.results if ok)
    failed = [r for r in ctx.results if not r[1]]
    print("\n==== %d passed, %d failed ====" % (passed, len(failed)))
    for n, _, d in failed:
        print("  FAILED:", n, d)
    sys.exit(1 if failed else 0)


if __name__ == "__main__":
    main()
