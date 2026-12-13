#!/usr/bin/env python3
"""Tests for scripts/check_web_zip.py.   Run: python3 scripts/test_check_web_zip.py"""
import os
import sys
import tempfile
import unittest
import zipfile

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
import check_web_zip as cw  # noqa: E402

BIG = b"\0" * 200_000


class Checker(unittest.TestCase):
    def setUp(self):
        self.dir = tempfile.mkdtemp()

    def zip(self, entries, name="t.zip"):
        path = os.path.join(self.dir, name)
        with zipfile.ZipFile(path, "w") as z:
            for n, data in entries:
                z.writestr(n, data)
        return path

    def good(self):
        return [("index.html", "<html>"), ("mq_js_bundle.js", "x"), ("quantumsolitaire.wasm", BIG)]

    def test_valid_build_passes(self):
        self.assertEqual(cw.problems(self.zip(self.good())), [])

    def test_extra_files_are_fine(self):
        self.assertEqual(cw.problems(self.zip(self.good() + [("LICENSE", "MIT"), ("THIRD_PARTY_NOTICES.txt", "x")])), [])

    def test_files_inside_a_folder_are_explained(self):
        p = self.zip([("web/" + n, d) for n, d in self.good()])
        msg = " ".join(cw.problems(p))
        self.assertIn("TOP LEVEL", msg)
        self.assertIn("web/index.html", msg)

    def test_nested_zip_is_explained(self):
        msg = " ".join(cw.problems(self.zip([("quantum-solitaire-web.zip", BIG)])))
        self.assertIn("another zip", msg)
        self.assertIn("quantum-solitaire-web.zip", msg)

    def test_each_missing_file_is_reported(self):
        for missing in cw.REQUIRED:
            entries = [(n, d) for n, d in self.good() if n != missing]
            probs = cw.problems(self.zip(entries))
            self.assertEqual(len(probs), 1, missing)
            self.assertIn(missing, probs[0])

    def test_truncated_wasm_is_rejected(self):
        entries = [("index.html", "x"), ("mq_js_bundle.js", "x"), ("quantumsolitaire.wasm", b"tiny")]
        self.assertTrue(any("small" in p for p in cw.problems(self.zip(entries))))

    def test_not_a_zip(self):
        path = os.path.join(self.dir, "fake.zip")
        with open(path, "w") as f:
            f.write("hello")
        self.assertTrue(any("not a valid zip" in p for p in cw.problems(path)))

    def test_the_real_release_zip_passes_when_present(self):
        real = os.path.join(HERE, "..", "dist", "quantum-solitaire-web.zip")
        if os.path.exists(real):
            self.assertEqual(cw.problems(real), [])


if __name__ == "__main__":
    unittest.main(verbosity=2)
