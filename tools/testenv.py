"""Start/stop the local test HTTP servers and test data for DL8 E2E tests.

Usage:
  python tools/testenv.py start   # creates tests/serve data, starts servers on 8799 (unlimited) and 8798 (600 KB/s per connection)
  python tools/testenv.py stop    # stops the servers started by `start`
"""
import json, os, random, subprocess, sys, time

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
SERVE = os.path.join(ROOT, "tests", "serve")
STATE = os.path.join(os.environ.get("TEMP", "."), "dl8_testenv.json")


def make_file(name, size, seed):
    path = os.path.join(SERVE, name)
    if os.path.exists(path) and os.path.getsize(path) == size:
        return
    r = random.Random(seed)
    block = bytes(r.getrandbits(8) for _ in range(65536))
    with open(path, "wb") as f:
        left = size
        while left > 0:
            n = min(left, len(block))
            f.write(block[:n])
            left -= n


def prepare():
    os.makedirs(SERVE, exist_ok=True)
    make_file("testfile.bin", 20 * 1024 * 1024, 12345)
    make_file("file6m.bin", 6 * 1024 * 1024, 999)
    make_file("file2m.bin", 2 * 1024 * 1024, 777)
    make_file("report.pdf", 512 * 1024, 42)
    make_file("song.mp3", 256 * 1024, 43)
    make_file("movie.mp4", 384 * 1024, 44)
    make_file("archive.zip", 128 * 1024, 45)
    make_file("setup.exe", 160 * 1024, 46)
    make_file("magnet_only.dat", 64 * 1024, 47)
    # Full-viewport link used by the E2E OLE link-drag test (s14_drag_link).
    drag_html = os.path.join(SERVE, "dragtest.html")
    with open(drag_html, "w", encoding="utf-8") as f:
        f.write(
            "<!doctype html><html><head><meta charset=\"utf-8\"><title>DL8-DRAG-TEST</title>"
            "<style>html,body{margin:0;height:100%}a{display:flex;align-items:center;justify-content:center;"
            "width:100vw;height:100vh;font:bold 42px sans-serif;color:#fff;background:#1565c0;text-decoration:none}</style>"
            "</head><body><a id=\"lnk\" href=\"http://127.0.0.1:8799/file2m.bin\">DRAG THIS LINK TO DL8</a></body></html>"
        )


def start():
    prepare()
    try:
        stop()
    except Exception:
        pass
    py = sys.executable
    server = os.path.join(ROOT, "tools", "testserver.py")
    procs = []
    specs = [
        ("unlimited", 8799, []),
        ("slow", 8798, ["--rate", "600000"]),
    ]
    state = {}
    for name, port, extra in specs:
        log = os.path.join(SERVE, "server_%s.log" % name)
        args = [py, server, "--port", str(port), "--dir", SERVE, "--log", log] + extra
        flags = 0
        if os.name == "nt":
            flags = subprocess.CREATE_NEW_PROCESS_GROUP | subprocess.DETACHED_PROCESS
        p = subprocess.Popen(args, creationflags=flags, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
        state[name] = {"pid": p.pid, "port": port}
        procs.append(p)
    with open(STATE, "w", encoding="utf-8") as f:
        json.dump(state, f)
    time.sleep(0.8)
    print("started:", state)


def stop():
    if not os.path.exists(STATE):
        print("nothing to stop")
        return
    state = json.load(open(STATE, encoding="utf-8"))
    for name, info in state.items():
        subprocess.run(["taskkill", "/PID", str(info["pid"]), "/F"], capture_output=True)
    os.remove(STATE)
    print("stopped")


if __name__ == "__main__":
    cmd = sys.argv[1] if len(sys.argv) > 1 else "start"
    if cmd == "start":
        start()
    elif cmd == "stop":
        stop()
    elif cmd == "prepare":
        prepare()
