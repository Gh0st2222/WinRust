"""Tests of check-checked-mods.py. Run: python scripts/test_check_checked_mods.py"""
import hashlib
import importlib.util
import pathlib
import tempfile
import unittest

spec = importlib.util.spec_from_file_location("check_checked_mods", pathlib.Path(__file__).with_name("check-checked-mods.py"))
check = importlib.util.module_from_spec(spec)
spec.loader.exec_module(check)


def listed(**mods):
    return "winrust-mods 1\n" + "".join(f"{hashlib.sha256(body).hexdigest()} {name}.txt\n" for name, body in mods.items())


class Stale(unittest.TestCase):
    def run_check(self, new, old=""):
        with tempfile.TemporaryDirectory() as d:
            (pathlib.Path(d) / "a.txt").write_bytes(b"now")
            return check.stale(new, old, pathlib.Path(d))

    def test_added(self):
        self.assertEqual(self.run_check(listed(a=b"now")), [])
        self.assertEqual(self.run_check(listed(a=b"before")), ["a.txt"])
        self.assertEqual(self.run_check(listed(gone=b"now")), ["gone.txt"])

    def test_already_on_main(self):
        old = listed(a=b"before")
        self.assertEqual(self.run_check(old, old), [], "an updated mod waits for a moderator")
        self.assertEqual(self.run_check(listed(a=b"other"), old), ["a.txt"])
        self.assertEqual(self.run_check("winrust-mods 1\n", old), [])


if __name__ == "__main__":
    unittest.main()
