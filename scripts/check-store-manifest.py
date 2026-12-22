import os, sys, glob, re

CATEGORIES = {"Apps","Themes","Wallpapers","Mods","Tools","Games","Fun","Productivity"}

def parse(text):
    m = {}
    arrays = {}
    for raw in text.splitlines():
        line = raw.strip()
        if not line or line.startswith("#"):
            continue
        if "=" not in line:
            raise ValueError(f"bad line: {line}")
        key, value = line.split("=", 1)
        key = key.strip()
        value = value.strip()
        if value.startswith("[") and value.endswith("]"):
            inner = value[1:-1].strip()
            items = []
            parsed = []
            if inner:
                # simple split on commas inside quotes
                cur = ""
                in_str = False
                for ch in inner:
                    if ch == '"':
                        in_str = not in_str
                        cur += ch
                    elif ch == "," and not in_str:
                        items.append(cur.strip())
                        cur = ""
                    else:
                        cur += ch
                if cur.strip():
                    items.append(cur.strip())
                parsed = []
                for it in items:
                    it = it.strip()
                    if not (it.startswith('"') and it.endswith('"')):
                        raise ValueError(f"bad array item: {it}")
                    parsed.append(it[1:-1])
                arrays[key] = parsed
                m[key] = parsed
            else:
                m[key] = parsed
        else:
            if not (value.startswith('"') and value.endswith('"')):
                raise ValueError(f"expected quoted string: {value}")
            m[key] = value[1:-1]
    return m

def validate(m):
    errs = []
    if not m.get("name"):
        errs.append("name is required")
    elif len(m["name"]) > 64:
        errs.append("name too long")
    if not m.get("description"):
        errs.append("description is required")
    elif len(m["description"]) > 280:
        errs.append("description too long")
    if m.get("category") not in CATEGORIES:
        errs.append(f"unknown category: {m.get('category')}")
    if not m.get("version"):
        errs.append("version is required")
    if not str(m.get("download","")).startswith("https://"):
        errs.append("download must be https")
    sha = m.get("sha256","")
    if len(sha) != 64 or not re.fullmatch(r"[0-9a-fA-F]+", sha):
        errs.append("sha256 must be 64 hex")
    if not m.get("icon"):
        errs.append("icon is required")
    for s in m.get("screenshots", []):
        if not s:
            errs.append("empty screenshot path")
    if m.get("video") and not str(m.get("video")).startswith("https://"):
        errs.append("video must be https")
    for p in m.get("permissions", []):
        if not p:
            errs.append("empty permission")
    return errs

def main():
    files = []
    for root, _, fs in os.walk("."):
        for f in fs:
            if f == "winrust.toml":
                files.append(os.path.join(root, f))
    # also explicit args
    files += sys.argv[1:]
    bad = False
    for fp in files:
        try:
            with open(fp, encoding="utf-8") as fh:
                m = parse(fh.read())
            errs = validate(m)
            if errs:
                bad = True
                print(f"{fp}:")
                for e in errs:
                    print(f"  - {e}")
            else:
                print(f"{fp}: OK")
        except Exception as e:
            bad = True
            print(f"{fp}: ERROR {e}")
    sys.exit(1 if bad else 0)

if __name__ == "__main__":
    main()