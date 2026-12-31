# -*- coding: utf-8 -*-
"""Targeted E2E for integrations: Chrome integration + About + browser link drag (s12–s14).

Usage:  python tests\\e2e_integrations.py
"""
import os
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import e2e  # noqa: E402

if __name__ == "__main__":
    e2e.main(["--suite", "integrations"])
