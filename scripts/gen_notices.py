#!/usr/bin/env python3
"""Generates THIRD_PARTY_NOTICES.txt from Cargo.lock metadata.

    scripts/gen_notices.py            # (re)write THIRD_PARTY_NOTICES.txt
    scripts/gen_notices.py --check    # exit 1 if the file is out of date (used by CI)

Lists every crate that ends up in a release build (all shipped platforms),
with its version, licence expression, authors and repository, and appends the
full licence texts found in each crate's source where available. Fails loudly if
a dependency has a licence that is not on the allow-list, so a copyleft crate
can never slip into a release unnoticed.
"""
import json
import os
import subprocess
import sys

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
OUT = os.path.join(ROOT, "THIRD_PARTY_NOTICES.txt")
TARGETS = [
    "x86_64-unknown-linux-gnu",
    "x86_64-pc-windows-msvc",
    "aarch64-apple-darwin",
    "x86_64-apple-darwin",
    "wasm32-unknown-unknown",
]
# SPDX identifiers that are fine to redistribute inside a closed or open game.
ALLOWED = {"MIT", "Apache-2.0", "Zlib", "BSD-3-Clause", "BSD-2-Clause", "Unlicense", "0BSD", "ISC"}


def fetch_all():
    """Downloads every crate in Cargo.lock for every platform.

    A fresh CI runner only downloads what its own platform needs, but the
    notices must cover Windows, macOS and the browser build too, so their
    licence files have to be on disk before we can read them.
    """
    subprocess.run(["cargo", "fetch", "--locked"], cwd=ROOT, check=True, capture_output=True)


def metadata(target):
    # cargo always prints UTF-8. Decode it explicitly: `text=True` would use the
    # platform's default encoding (cp1252 on Windows), which mangles non-ASCII
    # author names and makes the generated file differ from one OS to the next.
    out = subprocess.run(
        ["cargo", "metadata", "--format-version", "1", "--locked", "--filter-platform", target],
        cwd=ROOT, check=True, capture_output=True,
    ).stdout
    return json.loads(out.decode("utf-8"))


def licence_ok(expr):
    """True if at least one alternative of an `OR` expression is allowed."""
    alts = [a.strip(" ()") for a in expr.replace("/", " OR ").split(" OR ")]
    return any(all(part.strip() in ALLOWED for part in alt.split(" AND ")) for alt in alts)


def main():
    fetch_all()
    crates = {}
    for target in TARGETS:
        m = metadata(target)
        in_build = {n["id"] for n in m["resolve"]["nodes"]}
        for p in m["packages"]:
            if p["id"] in in_build and p["name"] != "quantumsolitaire":
                crates[(p["name"], p["version"])] = p

    problems = []
    for (name, version), p in crates.items():
        lic = p.get("license")
        if not lic:
            problems.append(f"{name} {version}: no licence field")
        elif not licence_ok(lic):
            problems.append(f"{name} {version}: licence '{lic}' is not on the allow-list")
    if problems:
        print("Licence problems:\n  " + "\n  ".join(problems), file=sys.stderr)
        sys.exit(1)

    lines = [
        "THIRD-PARTY SOFTWARE NOTICES",
        "============================",
        "",
        "Quantum Solitaire includes the open-source Rust crates listed below.",
        "Each is used under the licence shown. Full licence texts follow the list.",
        "",
    ]
    texts = {}
    for (name, version) in sorted(crates):
        p = crates[(name, version)]
        lines.append(f"{name} {version}")
        lines.append(f"    licence:    {p['license']}")
        if p.get("authors"):
            lines.append(f"    authors:    {', '.join(p['authors'])}")
        if p.get("repository"):
            lines.append(f"    repository: {p['repository']}")
        lines.append("")
        crate_dir = os.path.dirname(p["manifest_path"])
        if not os.path.isdir(crate_dir):
            print(f"source for {name} {version} is missing: run `cargo fetch`", file=sys.stderr)
            sys.exit(1)
        for fname in sorted(os.listdir(crate_dir)):
            up = fname.upper()
            if up.startswith(("LICENSE", "LICENCE", "COPYING", "UNLICENSE")) and os.path.isfile(os.path.join(crate_dir, fname)):
                with open(os.path.join(crate_dir, fname), encoding="utf-8", errors="replace", newline="") as f:
                    body = f.read().replace("\r\n", "\n").strip()
                texts.setdefault(body, []).append(f"{name} {version} ({fname})")

    lines += ["", "LICENCE TEXTS", "=============", ""]
    for body, owners in sorted(texts.items(), key=lambda kv: kv[1][0]):
        lines.append("-" * 78)
        shown = owners if len(owners) <= 6 else owners[:6] + [f"... and {len(owners) - 6} more"]
        lines.append("Applies to: " + "; ".join(shown))
        lines.append("-" * 78)
        lines.append(body)
        lines.append("")

    text = "\n".join(lines).rstrip() + "\n"
    if "--check" in sys.argv:
        # Compare with newlines normalised: Git on Windows may check the file out
        # with CRLF line endings, which says nothing about its content.
        current = ""
        if os.path.exists(OUT):
            with open(OUT, encoding="utf-8", newline="") as f:
                current = f.read().replace("\r\n", "\n")
        if current != text:
            print("THIRD_PARTY_NOTICES.txt is out of date; run scripts/gen_notices.py", file=sys.stderr)
            sys.exit(1)
        print("THIRD_PARTY_NOTICES.txt is up to date")
        return
    # newline="\n": identical bytes on every OS (no CRLF on Windows).
    with open(OUT, "w", encoding="utf-8", newline="\n") as f:
        f.write(text)
    print(f"wrote {OUT}: {len(crates)} crates, {len(texts)} distinct licence texts")


if __name__ == "__main__":
    main()
