# -*- coding: utf-8 -*-
"""Quick targeted E2E for browser link drag-and-drop only (s14_drag_link).

Usage:  python tests\\e2e_drag.py
This starts the local test server, DL8 and a temporary Chrome window, performs real mouse drags
onto the floating and main windows, then exits. It does NOT run the other E2E suites.
"""
import os
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import e2e  # noqa: E402

if __name__ == "__main__":
    e2e.main(["--suite", "drag"])
