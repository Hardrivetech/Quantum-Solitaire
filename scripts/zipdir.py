#!/usr/bin/env python3
"""Portable zip creation (no `zip` binary needed; works on Windows runners).

    zipdir.py OUT.zip DIR            # DIR's contents at the archive root (itch.io web builds)
    zipdir.py OUT.zip DIR --keep-top # archive contains DIR/ as its single top-level folder

Preserves Unix permissions, so the game binary stays executable after unzipping.
"""
import os
import sys
import zipfile


def main():
    args = [a for a in sys.argv[1:] if not a.startswith("--")]
    keep_top = "--keep-top" in sys.argv
    if len(args) != 2:
        sys.exit(__doc__)
    out, src = args
    src = os.path.abspath(src)
    base = os.path.dirname(src) if keep_top else src
    if os.path.exists(out):
        os.remove(out)
    with zipfile.ZipFile(out, "w", zipfile.ZIP_DEFLATED, compresslevel=9) as z:
        for root, dirs, files in os.walk(src):
            dirs.sort()
            for name in sorted(files):
                path = os.path.join(root, name)
                arc = os.path.relpath(path, base).replace(os.sep, "/")
                info = zipfile.ZipInfo.from_file(path, arc)
                info.compress_type = zipfile.ZIP_DEFLATED
                with open(path, "rb") as f:
                    z.writestr(info, f.read(), compresslevel=9)
    print(f"wrote {out}")


if __name__ == "__main__":
    main()
