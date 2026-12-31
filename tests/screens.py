# -*- coding: utf-8 -*-
"""Capture documentation screenshots that are not part of the functional E2E assertions.

Run after tests/e2e.py (reuses e2e.py's helpers and the local test servers).
"""
import os, sys, time, shutil, subprocess

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
sys.path.insert(0, os.path.join(ROOT, "tests"))
sys.path.insert(0, os.path.join(ROOT, "tools"))
import e2e as E
import ui

def copy_shot(cls, tmp_name, doc_name, pad=0):
    out = E.shot(cls, tmp_name, pad=pad)
    if out:
        E.copy_doc_shot(out, doc_name)
        print("saved docs/%s" % doc_name)

def main():
    ctx = E.Ctx()
    E.make_grab_script()
    import testenv
    testenv.prepare()
    try:
        E.reset_data()
        E.start_servers(ctx)
        E.start_app(ctx)
        # --- Add Download dialog (basic, advanced, mirrors) ---
        ui.activate(ui.find_main())
        ui.cmd(E.CMD["ADD"])
        dlg = ui.find_dialog("Dl8AddDlg", 3.0)
        ui.activate(dlg)
        ui.set_text(ui.user32.GetDlgItem(dlg, E.ADD_URL), "http://127.0.0.1:8799/file6m.bin")
        ui.set_text(ui.user32.GetDlgItem(dlg, E.ADD_OUT), "demo-file.bin")
        time.sleep(0.3)
        copy_shot("Dl8AddDlg", "add_basic.png", "add-download.png")
        tab = ui.user32.GetDlgItem(dlg, E.ADD_TAB)
        l, t, r, b = ui.rect_of(tab)
        ui.click_screen(l + 90, t + 22)
        time.sleep(0.3)
        ui.set_text(ui.user32.GetDlgItem(dlg, E.ADD_REFERER), "http://example.com/")
        ui.set_text(ui.user32.GetDlgItem(dlg, E.ADD_UA), "Mozilla/5.0 (Windows NT 10.0; Win64; x64)")
        ui.set_text(ui.user32.GetDlgItem(dlg, E.ADD_COOKIE), "session=abc123")
        ui.set_text(ui.user32.GetDlgItem(dlg, E.ADD_LIMIT), "512")
        time.sleep(0.3)
        copy_shot("Dl8AddDlg", "add_advanced.png", "add-advanced.png")
        ui.click_screen(l + 132, t + 22)
        time.sleep(0.3)
        ui.set_text(ui.user32.GetDlgItem(dlg, E.ADD_MIRRORS), "http://127.0.0.1:8798/file6m.bin")
        time.sleep(0.3)
        copy_shot("Dl8AddDlg", "add_mirrors.png", "add-mirrors.png")
        ui.click_control(dlg, 2, x_off=40)  # Cancel
        time.sleep(0.6)
        # --- About dialog ---
        ui.activate(ui.find_main())
        ui.cmd(E.CMD["ABOUT"])
        about = ui.find_dialog("Dl8AboutDlg", 3.0)
        if about:
            time.sleep(0.3)
            copy_shot("Dl8AboutDlg", "about.png", "about.png")
            ui.activate(about)
            ui.click_control(about, 1, x_off=40)
            time.sleep(0.5)
        # --- Main window with a live download in progress (docs/main.png) ---
        E.add_via_dialog("http://127.0.0.1:8798/testfile.bin")
        end = time.time() + 20
        while time.time() < end:
            _, c = E.find_row("testfile.bin", 0.5)
            if c and c[6] == "下載中" and float(c[3].rstrip("%")) >= 35.0:
                break
            time.sleep(0.2)
        # make sure the row is selected so the details panel is populated
        idx, _ = E.find_row("testfile.bin", 1.0)
        if idx is not None:
            E.click_cell(idx, 0)
            time.sleep(0.3)
        copy_shot("Dl8MainWindow", "main_live.png", "main.png")
        # pause for the paused screenshot, then let it be
        ui.cmd(E.CMD["PAUSE"])
        time.sleep(0.8)
        copy_shot("Dl8MainWindow", "main_paused_doc.png", "main-paused.png")
        # --- floating window close-up ---
        fl = ui.user32.FindWindowW("Dl8Float", None)
        if fl:
            out = E.shot("Dl8Float", "float_doc.png", pad=6)
            if out:
                E.copy_doc_shot(out, "floating.png")
                print("saved docs/floating.png")
        E.exit_app(ctx)
    finally:
        try:
            E.kill_app_tree(ctx)
        except Exception:
            pass
        E.stop_servers(ctx)
    # copy a few scenario screenshots captured by tests/e2e.py into docs/
    extra = {
        "main_paused.png": "main-paused.png",
        "main_error.png": "main-error.png",
        "main_bt.png": "main-bt.png",
    }
    for src, dst in extra.items():
        p = os.path.join(E.TMP_SHOTS, src)
        if os.path.exists(p):
            E.copy_doc_shot(p, dst)
            print("copied docs/%s" % dst)

if __name__ == "__main__":
    main()
