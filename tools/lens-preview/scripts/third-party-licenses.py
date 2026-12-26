#!/usr/bin/env python3
"""Write the licences of the software inside a Lens download.

    scripts/third-party-licenses.py            write licenses/THIRD-PARTY.txt
    scripts/third-party-licenses.py --check    exit 1 if it is out of date

A package counts when it is built into the program on any of the five release
targets; one that only runs while Lens is built doesn't. Its texts come from
the package itself, as Cargo downloaded it. The Rust standard library's are
kept by hand in licenses/rust-VERSION.txt, one file per pinned Rust version.
Needs Cargo, and a network if a package isn't downloaded yet.
"""

import json
import re
import subprocess
import sys
import textwrap
from pathlib import Path

HERE = Path(__file__).resolve().parent.parent
OUT = HERE / "licenses" / "THIRD-PARTY.txt"
TARGETS = [
    "aarch64-apple-darwin",
    "x86_64-apple-darwin",
    "aarch64-unknown-linux-gnu",
    "x86_64-unknown-linux-gnu",
    "x86_64-pc-windows-msvc",
]
# What each package may be used under, as far as these texts cover it.
KNOWN = {"MIT", "Zlib", "BSL-1.0", "BSD-3-Clause", "BSD-3-Clause AND BSD-2-Clause"}
LINE = "=" * 78


def cargo(*args):
    out = subprocess.run(["cargo", *args], cwd=HERE, stdout=subprocess.PIPE, check=True)
    return out.stdout.decode()


def linked():
    """(name, version) of every package in the program, on any target."""
    found = set()
    for target in TARGETS:
        tree = cargo("tree", "--locked", "-e", "normal,no-proc-macro", "--target", target,
                     "--prefix", "none", "-f", "{p}")
        for line in tree.splitlines():
            package = re.match(r"(\S+) v(\S+)", line)
            if package and package[1] != "vettd-lens-preview":
                found.add((package[1], package[2]))
    return sorted(found)


def tidy(text):
    return "\n".join(line.rstrip() for line in text.strip("\n").splitlines()).strip("\n")


def texts(name, licence, folder):
    """The licence chosen for a package, and its texts."""
    files = {f.name: f for f in sorted(folder.iterdir())
             if re.match(r"(?i)(licen[sc]e|copyright)", f.name)}
    choices = re.split(r" OR |/", licence)
    if "MIT" in choices:
        chosen, keep = "MIT", [f for f in files if re.search(r"(?i)mit|copyright", f)]
        keep = keep if any("mit" in f.lower() for f in keep) else list(files)
    elif "BSL-1.0" in choices:
        chosen, keep = "BSL-1.0", [f for f in files if "BOOST" in f]
    else:
        chosen, keep = licence, list(files)
    if chosen not in KNOWN or not keep:
        sys.exit(f"{name}: no rule for its licence, {licence}. Read it, then add one here.")
    found = [tidy(files[f].read_text(encoding="utf-8")) for f in keep]
    if name == "zstd-sys":
        # The C library it bundles, and a file in that under its own terms.
        found.append(tidy((folder / "zstd/LICENSE").read_text(encoding="utf-8")))
        sort = (folder / "zstd/lib/dictBuilder/divsufsort.c").read_text(encoding="utf-8")
        found.append(tidy(re.sub(r"(?m)^ \* ?", "", sort[3:sort.index("*/")])))
    return chosen, found


def build():
    toolchain = (HERE / "../../rust-toolchain.toml").read_text(encoding="utf-8")
    rust = re.search(r'(?m)^channel = "(.+)"', toolchain)[1]
    std = HERE / "licenses" / f"rust-{rust}.txt"
    if not std.exists():
        sys.exit(f"licenses/{std.name} is missing. Collect what the standard library of the "
                 "newly pinned Rust holds, as the file for the last version did.")
    packages = {(p["name"], p["version"]): p
                for p in json.loads(cargo("metadata", "--locked", "--format-version", "1"))["packages"]}
    listed, by_text = [], {}
    for key in linked():
        package = packages[key]
        chosen, found = texts(key[0], package["license"], Path(package["manifest_path"]).parent)
        name = f"{key[0]} {key[1]}"
        listed.append(f"  {name} ({chosen})")
        for text in found:
            by_text.setdefault(text, []).append(name)
    parts = [
        "Lens (vettd-lens-preview) is MIT licensed:\n\n"
        + tidy((HERE / "../../LICENSE").read_text(encoding="utf-8")),
        "It is built with the software below, each under the licence named. The texts\n"
        "follow, each once, after the packages it covers.\n\n" + "\n".join(listed),
        *(textwrap.fill(", ".join(names) + ":", 78) + "\n\n" + text
          for text, names in by_text.items()),
        tidy(std.read_text(encoding="utf-8")),
    ]
    return f"\n\n{LINE}\n\n".join(parts) + "\n"


def main():
    text = build()
    if sys.argv[1:] == ["--check"]:
        if not OUT.exists() or OUT.read_text(encoding="utf-8") != text:
            sys.exit(f"{OUT.relative_to(HERE)} is out of date. Run scripts/third-party-licenses.py.")
        print(f"{OUT.relative_to(HERE)} is up to date")
    elif sys.argv[1:]:
        sys.exit(__doc__)
    else:
        OUT.write_text(text, encoding="utf-8", newline="\n")
        print(f"wrote {OUT.relative_to(HERE)}, {len(text)} characters")


main()
