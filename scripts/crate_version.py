#!/usr/bin/env python3
"""Prints the game's version from Cargo.toml (the single source of truth).

    scripts/crate_version.py            # prints e.g. 2.0.0
    scripts/crate_version.py --tag-check v2.0.1
        # exits 0 either way, but prints a GitHub ::warning:: if the tag differs

Only the [package] table is read, so a dependency's `version = "..."` can never be
mistaken for the game's.
"""
import os
import re
import sys

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))


def read_version(path=None):
    path = path or os.path.join(ROOT, "Cargo.toml")
    with open(path, encoding="utf-8") as f:
        text = f.read()
    try:
        import tomllib

        return tomllib.loads(text)["package"]["version"]
    except ImportError:  # Python < 3.11: read the [package] table by hand
        in_package = False
        for line in text.splitlines():
            stripped = line.strip()
            if stripped.startswith("["):
                in_package = stripped == "[package]"
            elif in_package:
                m = re.match(r'version\s*=\s*"([^"]+)"', stripped)
                if m:
                    return m.group(1)
    raise SystemExit("could not find [package] version in Cargo.toml")


def main():
    version = read_version()
    if len(sys.argv) == 3 and sys.argv[1] == "--tag-check":
        tag = sys.argv[2].removeprefix("refs/tags/").removeprefix("v")
        if tag != version:
            print(
                f"::warning title=Tag does not match Cargo.toml::Tag is v{tag} but Cargo.toml says {version}. "
                f"The upload uses {version} (Cargo.toml is the source of truth); bump it there for a new version."
            )
        return
    print(version)


if __name__ == "__main__":
    main()
