"""Writes THIRD-PARTY-NOTICES.txt: the license texts of every crate built into the Windows exes.

Usage: python tools/third_party_notices.py [out]   (needs cargo on PATH)
"""
import json, os, subprocess, sys

out = sys.argv[1] if len(sys.argv) > 1 else "THIRD-PARTY-NOTICES.txt"
m = json.loads(subprocess.run(["cargo", "metadata", "--format-version", "1", "--locked", "--filter-platform", "x86_64-pc-windows-msvc"],
                              capture_output=True, check=True).stdout)
pkgs = {p["id"]: p for p in m["packages"]}
nodes = {n["id"]: n for n in m["resolve"]["nodes"]}
members = set(m["workspace_members"])

# Normal (non-build, non-dev) dependencies reachable from the workspace: what ends up in the binaries.
shipped, todo = set(), list(members)
while todo:
    i = todo.pop()
    if i in shipped: continue
    shipped.add(i)
    todo += [d["pkg"] for d in nodes[i]["deps"] if any(k["kind"] is None for k in d["dep_kinds"])]

MIT = """Permission is hereby granted, free of charge, to any person obtaining a copy of this software and associated
documentation files (the "Software"), to deal in the Software without restriction, including without limitation the
rights to use, copy, modify, merge, publish, distribute, sublicense, and/or sell copies of the Software, and to permit
persons to whom the Software is furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all copies or substantial portions of the
Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR IMPLIED, INCLUDING BUT NOT LIMITED TO THE
WARRANTIES OF MERCHANTABILITY, FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE AUTHORS OR
COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR
OTHERWISE, ARISING FROM, OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE SOFTWARE."""
full = {}  # SPDX id -> a full license text found in some crate, appended once for crates that ship none

NAMES = ("license", "licence", "copying", "notice", "copyright", "ofl", "unlicense")
missing, parts = [], []
for p in sorted((pkgs[i] for i in shipped - members), key=lambda p: (p["name"], p["version"])):
    root = os.path.dirname(p["manifest_path"])
    files = sorted(os.path.join(dp, f) for dp, _, fs in os.walk(root) if "target" not in dp
                   for f in fs if f.lower().startswith(NAMES) and not f.endswith((".rs", ".py", ".toml")))
    if p.get("license_file"): files.append(os.path.join(root, p["license_file"]))
    head = f"{p['name']} {p['version']}  ({p['license'] or 'see file'})" + (f"\n{p['repository']}" if p.get("repository") else "")
    texts = []
    for f in dict.fromkeys(files):
        try: t = open(f, encoding="utf-8", errors="replace").read().strip()
        except OSError: continue
        texts.append(f"--- {os.path.relpath(f, root)} ---\n" + t)
        if "Apache License" in t and "Version 2.0" in t: full.setdefault("Apache-2.0", t)
        if "Boost Software License" in t: full.setdefault("BSL-1.0", t)
    if not texts:
        missing.append(p["name"])
        lic = p["license"] or ""
        who = ", ".join(a.split(" <")[0] for a in p.get("authors") or []) or f"the {p['name']} authors"
        texts.append((f"MIT License\n\nCopyright (c) {who}\n\n{MIT}\n\n" if "MIT" in lic else "")
                     + "(The published crate has no license file; the full texts of its other licenses are at the end of this file.)")
    parts.append(head + "\n\n" + "\n\n".join(texts))
parts += [f"Full text of {k}\n\n{v}" for k, v in sorted(full.items())]

with open(out, "w", encoding="utf-8", newline="\n") as f:
    f.write("OpenGG includes the following third-party software. Their licenses follow.\n"
            "MPL-2.0 components are used unmodified; their source is available from crates.io and the listed repositories.\n\n")
    f.write(("\n\n" + "=" * 78 + "\n\n").join(parts) + "\n")
print(f"{out}: {len(parts)} crates, {len(missing)} without a license file: {', '.join(missing)}")
