"""Local test HTTP server for DL8 end-to-end tests.

Usage: python tools/testserver.py --port 8765 --dir <served folder> [--rate BYTES_PER_SEC] [--log FILE]
Supports GET/HEAD with Range (206), 404 for unknown paths, /status/<code> endpoints, and optional
per-connection throttling (--rate) so speed limits can be observed.
"""
import argparse
import os
import re
import socketserver
import sys
import threading
import time
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

ARGS = None


class Handler(BaseHTTPRequestHandler):
    protocol_version = "HTTP/1.1"

    def log_message(self, fmt, *args):
        line = "%s %s\n" % (time.strftime("%H:%M:%S"), fmt % args)
        if ARGS.log:
            with open(ARGS.log, "a", encoding="utf-8") as f:
                f.write(line)

    def do_HEAD(self):
        self.handle_req(head=True)

    def do_GET(self):
        self.handle_req(head=False)

    def handle_req(self, head):
        path = self.path.split("?")[0]
        if ARGS.log:
            try:
                with open(ARGS.log, "a", encoding="utf-8") as f:
                    f.write("%s %s %s range=%s\n" % (
                        time.strftime("%H:%M:%S"), "HEAD" if head else "GET", self.path,
                        self.headers.get("Range", "-")))
            except Exception:
                pass
        if path.startswith("/status/"):
            try:
                code = int(path.split("/")[2])
            except Exception:
                code = 404
            self.send_response(code)
            self.send_header("Content-Length", "0")
            self.end_headers()
            return
        if path.startswith("/redirect/"):
            n = int(path.split("/")[2] or "1")
            target = "/redirect/%d" % (n - 1) if n > 1 else "/testfile.bin"
            self.send_response(302)
            self.send_header("Location", target)
            self.send_header("Content-Length", "0")
            self.end_headers()
            return
        rel = path.lstrip("/")
        full = os.path.normpath(os.path.join(ARGS.dir, rel))
        if not full.startswith(os.path.normpath(ARGS.dir)) or not os.path.isfile(full):
            self.send_response(404)
            body = b"not found"
            self.send_header("Content-Type", "text/plain")
            self.send_header("Content-Length", str(len(body)))
            self.end_headers()
            if not head:
                self.wfile.write(body)
            return
        size = os.path.getsize(full)
        start, end = 0, size - 1
        status = 200
        rng = self.headers.get("Range")
        if rng:
            m = re.match(r"bytes=(\d*)-(\d*)", rng)
            if m:
                if m.group(1):
                    start = int(m.group(1))
                    end = int(m.group(2)) if m.group(2) else size - 1
                elif m.group(2):
                    start = max(0, size - int(m.group(2)))
                    end = size - 1
                end = min(end, size - 1)
                if start > end or start >= size:
                    self.send_response(416)
                    self.send_header("Content-Range", "bytes */%d" % size)
                    self.send_header("Content-Length", "0")
                    self.end_headers()
                    return
                status = 206
        length = end - start + 1
        self.send_response(status)
        self.send_header("Content-Type", "application/octet-stream")
        self.send_header("Accept-Ranges", "bytes")
        self.send_header("Content-Length", str(length))
        if status == 206:
            self.send_header("Content-Range", "bytes %d-%d/%d" % (start, end, size))
        self.end_headers()
        if head:
            return
        rate = ARGS.rate
        chunk = 64 * 1024
        try:
            with open(full, "rb") as f:
                f.seek(start)
                remaining = length
                t0 = time.time()
                sent = 0
                while remaining > 0:
                    data = f.read(min(chunk, remaining))
                    if not data:
                        break
                    self.wfile.write(data)
                    remaining -= len(data)
                    sent += len(data)
                    if rate and rate > 0:
                        expect = sent / rate
                        dt = expect - (time.time() - t0)
                        if dt > 0:
                            time.sleep(min(dt, 1.0))
        except (BrokenPipeError, ConnectionResetError, ConnectionAbortedError):
            pass


class Server(ThreadingHTTPServer):
    daemon_threads = True
    allow_reuse_address = True


def main():
    global ARGS
    ap = argparse.ArgumentParser()
    ap.add_argument("--port", type=int, default=8765)
    ap.add_argument("--dir", default=".")
    ap.add_argument("--rate", type=int, default=0, help="bytes/sec per connection; 0 = unlimited")
    ap.add_argument("--log", default="")
    ARGS = ap.parse_args()
    srv = Server(("127.0.0.1", ARGS.port), Handler)
    print("serving %s on http://127.0.0.1:%d" % (ARGS.dir, ARGS.port), flush=True)
    srv.serve_forever()


if __name__ == "__main__":
    main()
