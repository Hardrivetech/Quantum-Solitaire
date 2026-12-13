#!/usr/bin/env python3
"""Tests for scripts/crate_version.py.   Run: python3 scripts/test_crate_version.py"""
import os
import re
import subprocess
import sys
import tempfile
import unittest

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
import crate_version as cv  # noqa: E402

SCRIPT = os.path.join(HERE, "crate_version.py")


def write(text):
    path = os.path.join(tempfile.mkdtemp(), "Cargo.toml")
    with open(path, "w", encoding="utf-8") as f:
        f.write(text)
    return path


class ReadVersion(unittest.TestCase):
    def test_reads_the_package_version(self):
        p = write('[package]\nname = "g"\nversion = "3.1.4"\n')
        self.assertEqual(cv.read_version(p), "3.1.4")

    def test_ignores_dependency_versions_that_come_first(self):
        p = write('[dependencies]\nfoo = { version = "9.9.9" }\n\n[package]\nname = "g"\nversion = "1.2.3"\n')
        self.assertEqual(cv.read_version(p), "1.2.3")

    def test_prerelease_and_build_metadata(self):
        p = write('[package]\nname = "g"\nversion = "2.0.0-rc.1+build5"\n')
        self.assertEqual(cv.read_version(p), "2.0.0-rc.1+build5")

    def test_matches_what_cargo_itself_reports(self):
        out = subprocess.run(["cargo", "pkgid"], capture_output=True, text=True, cwd=os.path.dirname(HERE)).stdout.strip()
        self.assertEqual(cv.read_version(), re.split(r"[#@]", out)[-1])

    def test_the_real_version_is_semver_shaped(self):
        self.assertRegex(cv.read_version(), r"^\d+\.\d+\.\d+")


class Cli(unittest.TestCase):
    def run_cli(self, *args):
        return subprocess.run([sys.executable, SCRIPT, *args], capture_output=True, text=True)

    def test_prints_just_the_version(self):
        r = self.run_cli()
        self.assertEqual(r.returncode, 0)
        self.assertEqual(r.stdout.strip(), cv.read_version())

    def test_matching_tag_is_silent(self):
        r = self.run_cli("--tag-check", "v" + cv.read_version())
        self.assertEqual((r.returncode, r.stdout.strip()), (0, ""))

    def test_mismatched_tag_warns_but_never_fails(self):
        for tag in ["v9.9.9", "refs/tags/v9.9.9", "9.9.9"]:
            r = self.run_cli("--tag-check", tag)
            self.assertEqual(r.returncode, 0, tag)
            self.assertIn("::warning", r.stdout)
            self.assertIn(cv.read_version(), r.stdout)

    def test_full_ref_form_of_a_matching_tag_is_silent(self):
        r = self.run_cli("--tag-check", "refs/tags/v" + cv.read_version())
        self.assertEqual(r.stdout.strip(), "")


if __name__ == "__main__":
    unittest.main(verbosity=2)
