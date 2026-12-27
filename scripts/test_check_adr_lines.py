"""Self-check of check-adr-lines.py in a temporary git repository: python scripts/test_check_adr_lines.py"""
import os, pathlib, runpy, shutil, subprocess, sys, tempfile

SCRIPT = pathlib.Path(__file__).with_name("check-adr-lines.py")
# read from the script, so that these lists can change without touching this file
LISTS = runpy.run_path(str(SCRIPT))
TABLE = min(LISTS["TABLES"])
OLD, OLD_COUNT = min(LISTS["GRANDFATHERED"].items(), default=(None, 0))
ENV = {k: v for k, v in os.environ.items() if k != "GITHUB_ACTIONS" and not k.startswith("GIT_")}
INLINE_TESTS = "#[cfg(test)]\nmod tests {\n" + "    // test\n" * 400 + "}\n"


def git(*args):
    subprocess.run(["git", "-c", "user.name=t", "-c", "user.email=t@localhost", "-c", "commit.gpgsign=false",
                    "-c", "core.autocrlf=false", *args], cwd=repo, env=ENV, check=True, capture_output=True)


def write(rel, count, tail=""):
    path = repo / rel
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_bytes(("".join(f"// {pathlib.Path(rel).stem} {i}\n" for i in range(count)) + tail).encode())


def move(old, new, extra=0):
    (repo / new).parent.mkdir(parents=True, exist_ok=True)
    git("mv", old, new)
    with open(repo / new, "a", newline="\n") as file:
        file.write("// added\n" * extra)


def check(label, expected, change, *args, has="", lacks=None, env=None):
    """Commits `change` on top of the base commit and runs the check on it."""
    git("checkout", "-qf", "-B", "change", "base")
    git("clean", "-fdq")
    change()
    git("add", "-A")
    git("commit", "-qm", label, "--allow-empty")
    run = subprocess.run([sys.executable, "-X", "utf8", "scripts/check-adr-lines.py", *args],
                         cwd=repo, env={**ENV, **(env or {})}, capture_output=True, text=True)
    out = run.stdout + run.stderr
    assert run.returncode == expected and has in out and (lacks is None or lacks not in out), (label, run.returncode, out)


with tempfile.TemporaryDirectory() as directory:
    repo = pathlib.Path(directory)
    (repo / "scripts").mkdir()
    shutil.copy(SCRIPT, repo / "scripts")
    git("init", "-q")
    for rel, count in {"small.rs": 250, "near.rs": 495, "over.rs": 510, "big_tests.rs": 900, "vendor/lib.rs": 900,
                       TABLE: 900, OLD: OLD_COUNT}.items():
        if rel:
            write(rel, count)
    git("add", "-A")
    git("commit", "-qm", "base")
    git("branch", "base")
    pr = ("--base", "base")

    # the target and the limit
    check("300 is silent", 0, lambda: write("small.rs", 300), *pr, lacks="small.rs")
    check("301 warns", 0, lambda: write("small.rs", 301), *pr, has="warning: small.rs: 301 lines")
    check("500 warns", 0, lambda: write("near.rs", 500), *pr, has="warning: near.rs: 500 lines")
    check("501 fails", 1, lambda: write("near.rs", 501), *pr, has="near.rs: 501 lines, up from 495")
    check("a new file with 501 fails", 1, lambda: write("new.rs", 501), *pr, has="new.rs: 501 lines")
    check("inline tests do not count", 0, lambda: write("small.rs", 290, INLINE_TESTS), *pr, lacks="small.rs")
    check("annotation on GitHub", 0, lambda: write("small.rs", 301), *pr, has="::warning file=small.rs::",
          env={"GITHUB_ACTIONS": "true"})

    # a file already over the limit
    check("not part of the change", 0, lambda: write("small.rs", 260), *pr, has="ADR-0001: 0 changed file(s)", lacks="over.rs")
    check("grows", 1, lambda: write("over.rs", 511), *pr, has="over.rs: 511 lines, up from 510")
    check("shrinks", 0, lambda: write("over.rs", 505), *pr, has="warning: over.rs: 505 lines")

    # moves: the old length counts, an old exemption does not
    check("moved", 0, lambda: move("over.rs", "sub/over.rs"), *pr, lacks="over.rs")
    check("moved and grown", 1, lambda: move("over.rs", "sub/over.rs", 1), *pr, has="511 lines, up from 510")
    for old in (TABLE, "big_tests.rs", "vendor/lib.rs"):
        check(f"{old} moved", 1, lambda: move(old, "moved.rs"), *pr, has="moved.rs: 900 lines (")
        check(f"{old} moved and edited", 1, lambda: move(old, "moved.rs", 1), *pr, has="moved.rs: 901 lines (")
    check("moved within the tests", 0, lambda: move("big_tests.rs", "tests/big.rs"), *pr, lacks="big")

    # without a base
    check("--warn-only", 0, lambda: None, "--warn-only", has="warning: over.rs: 510 lines")
    check("--warn-only summary", 0, lambda: None, "--warn-only", has=f"{2 if OLD else 1} of them over 500 (warnings only)", lacks="error")
    check("whole tree", 1, lambda: None, has="over.rs: 510 lines", lacks=f"{OLD}: {OLD_COUNT} lines (ADR-0001 limit")
    if OLD:
        check("grandfathered file grows", 1, lambda: write(OLD, OLD_COUNT + 1), has=f"{OLD}: {OLD_COUNT + 1} lines, up from {OLD_COUNT}")
    check("unknown base", 1, lambda: None, "--base", "nowhere", has="fetch it first")

print("OK")
