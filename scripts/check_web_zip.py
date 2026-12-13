#!/usr/bin/env python3
"""Verifies a browser-build zip is something itch.io can run.   check_web_zip.py FILE.zip

itch.io unpacks the upload and looks for `index.html` at the TOP LEVEL. The classic
ways to get "Failed to find index.html" are all caught here:
  * the files are inside a folder        (web/index.html)
  * the zip is nested inside another zip (what GitHub gives you when you download an Actions artifact)
  * a file is missing, so the page loads but the game never starts
"""
import sys
import zipfile

REQUIRED = ["index.html", "mq_js_bundle.js", "quantumsolitaire.wasm"]


def problems(path):
    try:
        z = zipfile.ZipFile(path)
    except zipfile.BadZipFile:
        return [f"{path} is not a valid zip file"]
    names = z.namelist()
    out = []
    for need in REQUIRED:
        if need not in names:
            hint = ""
            nested = [n for n in names if n.endswith("/" + need)]
            if nested:
                hint = f" (found at '{nested[0]}': the files must be at the TOP LEVEL of the zip, not inside a folder)"
            inner = [n for n in names if n.lower().endswith(".zip")]
            if inner and not hint:
                hint = f" (the zip contains another zip, '{inner[0]}': upload the inner one, GitHub wraps Actions artifacts in an extra zip)"
            out.append(f"'{need}' is missing from the top level of the zip{hint}")
    wasm = [n for n in names if n == "quantumsolitaire.wasm"]
    if wasm and z.getinfo(wasm[0]).file_size < 100_000:
        out.append("quantumsolitaire.wasm is suspiciously small")
    return out


def main():
    if len(sys.argv) != 2:
        sys.exit(__doc__)
    bad = problems(sys.argv[1])
    for b in bad:
        print("ERROR:", b, file=sys.stderr)
    if bad:
        sys.exit(1)
    print(f"{sys.argv[1]}: OK (index.html, mq_js_bundle.js and quantumsolitaire.wasm at the top level)")


if __name__ == "__main__":
    main()
