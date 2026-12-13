#!/usr/bin/env python3
"""Regression tests for scripts/gen_notices.py.  Run: python3 scripts/test_gen_notices.py

These pin down the bugs that only showed up on Windows CI:
  * cargo's UTF-8 output must not be decoded with the platform encoding
  * a CRLF checkout of the notices file must not count as "out of date"
"""
import os
import subprocess
import sys
import tempfile
import unittest

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
import gen_notices  # noqa: E402

SCRIPT = os.path.join(HERE, "gen_notices.py")


def read_bytes(path):
    with open(path, "rb") as f:
        return f.read()


def write_bytes(path, data):
    with open(path, "wb") as f:
        f.write(data)


def run_check(env=None):
    return subprocess.run([sys.executable, SCRIPT, "--check"], capture_output=True, text=True, env=env)


class LicenceAllowList(unittest.TestCase):
    def test_permissive_licences_pass(self):
        for expr in ["MIT", "Apache-2.0", "MIT OR Apache-2.0", "MIT/Apache-2.0", "Zlib",
                     "Unlicense OR MIT", "0BSD OR MIT OR Apache-2.0", "BSD-3-Clause"]:
            self.assertTrue(gen_notices.licence_ok(expr), expr)

    def test_copyleft_is_rejected_unless_an_allowed_alternative_exists(self):
        for expr in ["GPL-3.0", "AGPL-3.0-only", "MIT AND GPL-3.0", "LGPL-2.1", "SSPL-1.0"]:
            self.assertFalse(gen_notices.licence_ok(expr), expr)
        self.assertTrue(gen_notices.licence_ok("GPL-3.0 OR MIT"), "dual-licensed: take the MIT option")


class CrossPlatformStability(unittest.TestCase):
    def test_up_to_date_file_passes(self):
        r = run_check()
        self.assertEqual(r.returncode, 0, r.stdout + r.stderr)

    def test_hostile_locale_does_not_change_the_output(self):
        # Windows decodes subprocess text as cp1252; emulate a non-UTF-8 environment.
        env = dict(os.environ, PYTHONUTF8="0", LC_ALL="C", PYTHONCOERCECLOCALE="0", PYTHONIOENCODING="cp1252")
        r = run_check(env)
        self.assertEqual(r.returncode, 0, r.stdout + r.stderr)

    def test_crlf_checkout_is_not_out_of_date(self):
        path = gen_notices.OUT
        original = read_bytes(path)
        try:
            write_bytes(path, original.replace(b"\n", b"\r\n"))
            r = run_check()
            self.assertEqual(r.returncode, 0, r.stdout + r.stderr)
        finally:
            write_bytes(path, original)

    def test_a_real_change_is_still_detected(self):
        path = gen_notices.OUT
        original = read_bytes(path)
        try:
            write_bytes(path, original + b"\nextra line\n")
            r = run_check()
            self.assertEqual(r.returncode, 1)
            self.assertIn("out of date", r.stderr)
        finally:
            write_bytes(path, original)

    def test_generated_file_is_lf_only_and_utf8(self):
        data = read_bytes(gen_notices.OUT)
        self.assertNotIn(b"\r", data, "the committed file must use LF line endings")
        data.decode("utf-8")  # raises if it is not valid UTF-8


if __name__ == "__main__":
    unittest.main(verbosity=2)
