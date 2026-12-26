#!/usr/bin/env python3
"""Lets the app build with Xcode 26, by taking out its folding-iPhone code, which needs Xcode 27.

GitHub often has no Xcode 27 Macs free. Other iPhones don't use this code. Does nothing under Xcode 27 or newer."""

import re
import subprocess
import sys
from pathlib import Path

version = subprocess.run(["xcodebuild", "-version"], capture_output=True, text=True, check=True).stdout
if int(re.search(r"Xcode (\d+)", version)[1]) >= 27:
    sys.exit(print("Xcode 27 or newer: nothing to change"))

path = Path(__file__).resolve().parents[2] / "iosApp/iosApp/ContentView.swift"
source = path.read_text(encoding="utf-8")


def cut(start, end, replacement):
    """Replaces from `start` through `end`; stops the build when upstream has changed this code."""
    global source
    if source.count(start) != 1:
        sys.exit(f"ContentView.swift has changed: {start.strip()!r} found {source.count(start)} times")
    first = source.index(start)
    last = source.index(end, first) + len(end)
    source = source[:first] + replacement + source[last:]


cut("        if #available(iOS 27.1, *) {\n            registerForTraitChanges(", "\n        }\n        contentController", "        contentController")
cut("        guard let hinge else { return }\n        guard #available(iOS 27.1, *), isHalfOpen,", "maxY))\n", "        hinge?.clear()\n")
cut("        guard #available(iOS 27.1, *) else { return .zero }\n", "\n        }\n", "        return .zero\n")
cut("        if #available(iOS 27.1, *), disabled {\n", "\n        }\n", "        self\n")
if "iOS 27" in source:
    sys.exit("ContentView.swift has more Xcode 27 code than this script knows about")
path.write_text(source, encoding="utf-8")
print("folding-iPhone code taken out for Xcode 26")
