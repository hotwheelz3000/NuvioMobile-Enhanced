#!/usr/bin/env python3
"""Takes the word "Enhanced" off the launch animation: undoes scripts/add_enhanced_to_splash.py."""

import json
from pathlib import Path

FILES = Path(__file__).resolve().parents[2] / "composeApp/src/commonMain/composeResources/files"
END, LIFT_START, LIFT_END, LIFT = 72, 58, 76, 46


def lowered(key):
    """The word mark had been raised to make room; put it back where it was."""
    part = min(1, max(0, (key["t"] - LIFT_START) / (LIFT_END - LIFT_START)))
    height = key["s"][1] + LIFT * part * part * (3 - 2 * part)
    return {**key, "s": [key["s"][0], round(height, 2), *key["s"][2:]]}


for path in sorted(FILES.glob("splash*.json")):
    animation = json.loads(path.read_text(encoding="utf-8"))
    kept = [layer for layer in animation["layers"] if not layer["nm"].startswith("Enhanced ")]
    if len(kept) == len(animation["layers"]):
        print(f"{path.name}: already plain")
        continue
    for layer in kept:
        layer["op"] = END
        position = layer["ks"]["p"]
        if layer["nm"] in "NUVIO" and position.get("a"):
            position["k"] = [lowered(key) for key in position["k"]]
    animation.update(op=END, layers=kept)
    path.write_text(json.dumps(animation, separators=(",", ":")), encoding="utf-8")
    print(f"{path.name}: plain")
