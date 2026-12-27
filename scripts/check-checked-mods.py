"""A pull request may add a hash to mods/checked.txt only if it is the hash of the mod it would leave on main (CI).

The "sign mod" workflow signs a mod as it was when the run started. If the mod changed since, the store would show it as
checked and refuse to install it. Hashes that were already on main are left alone: a mod that is updated keeps its old
one until a moderator signs it again.

Usage: check-checked-mods.py <commit to compare with, HEAD^1 for the merge commit of a pull request>
"""
import hashlib
import pathlib
import subprocess
import sys

ROOT = pathlib.Path(__file__).resolve().parent.parent
LIST = "mods/checked.txt"


def entries(text):
    """{file: sha256} of a list; its first line is the format."""
    return {f.strip(): h.lower() for h, _, f in (line.partition(" ") for line in text.splitlines()[1:]) if f.strip()}


def stale(new, old, mods):
    """The files whose hash is not in `old` and is not the hash of the file in the folder `mods`."""
    bad = []
    for name, sha in sorted(entries(new).items()):
        path = mods / name
        if entries(old).get(name) != sha and not (path.is_file() and hashlib.sha256(path.read_bytes()).hexdigest() == sha):
            bad.append(name)
    return bad


def git(*args):
    return subprocess.run(["git", "-C", str(ROOT), *args], check=True, capture_output=True, encoding="utf-8").stdout


def main():
    base = git("rev-parse", "--verify", sys.argv[1] + "^{commit}").strip()
    if not (ROOT / LIST).exists():
        return 0
    old = git("show", f"{base}:{LIST}") if git("ls-tree", "--name-only", base, "--", LIST) else ""
    bad = stale((ROOT / LIST).read_text(encoding="utf-8"), old, ROOT / "mods")
    for name in bad:
        print(f"::error file={LIST}::{name} is not the file that was signed. Run the \"sign mod\" workflow again.")
    return 1 if bad else 0


if __name__ == "__main__":
    sys.exit(main())
