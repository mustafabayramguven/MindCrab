#!/usr/bin/env python3
"""Tiny adb helpers: tap a node by its text or description, wait for text, type."""
import re
import shlex
import subprocess
import sys
import time
import xml.etree.ElementTree as ET


def dump():
    subprocess.run(["adb", "shell", "uiautomator", "dump", "/sdcard/ui.xml"], capture_output=True)
    out = subprocess.run(["adb", "exec-out", "cat", "/sdcard/ui.xml"], capture_output=True).stdout
    try:
        return ET.fromstring(out)
    except ET.ParseError:
        return None


LAST_TEXTS = []


def find(text, exact=False, last=False):
    root = dump()
    if root is None:
        return None
    LAST_TEXTS.clear()
    hit = None
    for n in root.iter("node"):
        t = (n.get("text") or n.get("content-desc") or "").strip()
        if t:
            LAST_TEXTS.append(t)
        for attr in ("text", "content-desc"):
            v = n.get(attr) or ""
            if (v == text) if exact else (text in v):
                m = re.findall(r"\d+", n.get("bounds", ""))
                if len(m) == 4:
                    x1, y1, x2, y2 = map(int, m)
                    hit = ((x1 + x2) // 2, (y1 + y2) // 2)
                    if not last:
                        return hit
    return hit


def dismiss_anr():
    """A slow emulator can show "X isn't responding"; press Wait and look again."""
    if any("isn't responding" in t for t in LAST_TEXTS):
        p = find("Wait", exact=True)
        if p:
            subprocess.run(["adb", "shell", "input", "tap", str(p[0]), str(p[1])])
            print("dismissed a not-responding dialog")
            time.sleep(2)
            LAST_TEXTS.clear()
            return True
    return False


def focused_field():
    root = dump()
    if root is None:
        return False
    return any(n.get("focused") == "true" and "EditText" in (n.get("class") or "") for n in root.iter("node"))


def type_text(text, tries):
    """Waits for a focused text field, types into it and checks the text landed."""
    for _ in range(2):
        for _ in range(tries):
            if focused_field():
                break
            time.sleep(1)
        else:
            print(f"NOT FOUND: a focused text field. On screen: {LAST_TEXTS[:80]}")
            return 1
        subprocess.run(["adb", "shell", "input", "text", shlex.quote(text.replace(" ", "%s"))])
        for _ in range(5):
            time.sleep(1)
            if find(text):
                print(f"typed '{text}'")
                return 0
    print(f"NOT TYPED: '{text}'. On screen: {LAST_TEXTS[:80]}")
    return 1


def main():
    cmd, text = sys.argv[1], sys.argv[2]
    if cmd == "type":
        return type_text(text, int(sys.argv[3]) if len(sys.argv) > 3 else 10)
    tries = int(sys.argv[3]) if len(sys.argv) > 3 else 10
    for _ in range(tries):
        if dismiss_anr():
            continue
        p = find(text, exact=cmd.endswith("exact"), last=cmd.startswith("taplast"))
        if p:
            if cmd.startswith("tap"):
                subprocess.run(["adb", "shell", "input", "tap", str(p[0]), str(p[1])])
            print(f"{cmd} '{text}' at {p}")
            return 0
        time.sleep(1)
    print(f"NOT FOUND: '{text}'. On screen: {LAST_TEXTS[:80]}")
    return 1


if __name__ == "__main__":
    sys.exit(main())
