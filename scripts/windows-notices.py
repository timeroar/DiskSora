"""Check the Windows dependency inventory and prepare distribution materials."""
import argparse
import hashlib
import json
from pathlib import Path
import re
import subprocess
import tomllib
from zipfile import ZipFile, ZIP_DEFLATED

ROOT = Path(__file__).resolve().parents[1]
LICENSES = ROOT / "licenses"
INVENTORY = LICENSES / "Windows-dependencies.txt"
TARGET = "x86_64-pc-windows-msvc"
REGISTRY = "registry+https://github.com/rust-lang/crates.io-index"
NOTICE_FILE = re.compile(r"^(licen[cs]e|unlicense|copying|notice|copyright|authors)", re.I)


def run(*args):
    return subprocess.check_output(args, cwd=ROOT, encoding="utf-8")


def dependencies(toolchain):
    cargo = ("cargo", "+" + toolchain)
    tree = run(*cargo, "tree", "--locked", "-p", "disksora-desktop", "-e", "normal",
               "--target", TARGET, "--prefix", "none", "--quiet")
    keys = {tuple(line.split()[:2]) for line in tree.splitlines() if line.strip()}
    meta = json.loads(run(*cargo, "metadata", "--locked", "--format-version", "1",
                          "--filter-platform", TARGET))
    packages = {}
    resolved = set()
    for p in meta["packages"]:
        name, version = p["name"], p["version"]
        key = (name, "v" + version)
        if key not in keys:
            continue
        if key in resolved:
            raise ValueError(f"Ambiguous package source for {name} {version}")
        resolved.add(key)
        if not p["source"] and p["id"] in meta["workspace_members"]:
            continue
        if p["source"] != REGISTRY and not (name == "czkawka_core" and not p["source"]):
            raise ValueError(f"Review new source for {name}")
        if not p["license"]:
            raise ValueError(f"Missing license for {name}")
        packages[name, version] = p
    if resolved != keys:
        raise ValueError("Could not resolve every cargo tree entry")
    return dict(sorted(packages.items()))


def notices(package, directory):
    # Collect upstream files, including extra terms such as LICENSE-WHATWG.
    for path in sorted(directory.iterdir()):
        if NOTICE_FILE.match(path.name):
            for file in sorted(path.rglob("*")) if path.is_dir() else [path]:
                if file.is_file():
                    yield file.read_text(encoding="utf-8-sig").strip()

    # Some published subcrates omit their repository-level license file.
    name = package["name"]
    if name == "taffy":
        yield (ROOT / "scripts/notices/taffy-MIT.txt").read_text("utf-8").strip()
    elif name in ("rusty-chromaprint", "seahash"):
        authors = {"rusty-chromaprint": "rusty-chromaprint contributors",
                   "seahash": "ticki, Tom Almeida and SeaHash contributors"}
        mit = (ROOT / "LICENSE").read_text("utf-8").split("Permission is hereby", 1)[1]
        yield f"MIT License\n\n{authors[name]}\n\nPermission is hereby{mit.rstrip()}"
    elif name in ("alloc-stdlib", "clipboard-win", "rust-i18n-macro", "rust-i18n-support"):
        sibling = {"alloc-stdlib": "alloc-no-stdlib-2.0.4", "clipboard-win": "error-code-3.4.0"}
        source = directory.parent / sibling.get(name, "rust-i18n-4.2.4") / "LICENSE"
        yield source.read_text("utf-8").strip()


def normalize(text):
    # option-ext uses HTTPS in the MPL exhibit, Symphonia uses HTTP.
    return text.replace("http://mozilla.org/MPL/", "https://mozilla.org/MPL/").split()


def materials(packages):
    lock = tomllib.loads((ROOT / "Cargo.lock").read_text("utf-8"))
    checksums = {(p["name"], p["version"]): p["checksum"] for p in lock["package"]
                 if p.get("source") == REGISTRY}
    inventory = ["DiskSora | Windows x64 | cargo tree -p disksora-desktop -e normal",
                 "Package | Version | License expression | Source"]
    texts, sources = {}, {}
    docs = (ROOT / "docs/THIRD_PARTY.md").read_text("utf-8")
    relink = (ROOT / "docs/RELINK.md").read_text("utf-8")
    for (name, version), p in packages.items():
        directory = Path(p["manifest_path"]).parent
        license_id = p["license"]
        url = f"https://static.crates.io/crates/{name}/{name}-{version}.crate"
        if not p["source"]:
            url = "third_party/czkawka_core (in Sources.zip)"
        inventory.append(f"{name} | {version} | {license_id} | {url}")
        terms = {text for text in notices(p, directory) if text}
        if not terms or name in ("gpui-kit", "gpui-kit-assets"):
            if "Apache-2.0" not in license_id or " AND " in license_id:
                raise ValueError(f"Missing license material for {name} {version}")
            apache = (LICENSES / "GPUI-Apache-2.0.txt").read_text("utf-8")
            terms.add(apache[apache.index("Apache License"):].strip())
        for text in sorted(terms):
            texts.setdefault(text, []).append(f"{name} {version}")
        if license_id in ("MPL-2.0", "LGPL-2.1"):
            if url not in docs or (license_id == "LGPL-2.1" and url not in relink):
                raise ValueError(f"Update third-party and relink instructions for {name} {version}")
            license_file = "MPL-2.0.txt" if license_id == "MPL-2.0" else "rawler-LGPL-2.1.txt"
            bundled = (LICENSES / license_file).read_text("utf-8")
            if not any(normalize(t) == normalize(bundled) for t in terms):
                raise ValueError(f"Check bundled {license_file} against {name}")
            file = directory.parents[2] / "cache" / directory.parent.name / (directory.name + ".crate")
            data = file.read_bytes()
            if hashlib.sha256(data).hexdigest() != checksums[name, version]:
                raise ValueError(f"Source checksum mismatch for {name}")
            sources[file.name] = data
        elif re.search(r"\b(MPL|LGPL|GPL|AGPL|EPL)-", license_id) and license_id != "Apache-2.0 OR GPL-2.0-only":
            raise ValueError(f"Review source distribution for {name}")
    return "\n".join(inventory) + "\n", texts, sources


def write_bundle(output, texts, sources):
    output.mkdir(parents=True, exist_ok=True)
    with (output / "Third-party.txt").open("w", encoding="utf-8", newline="\n") as out:
        for text, names in texts.items():
            out.write(f"{'=' * 72}\n{', '.join(names)}\n\n{text}\n\n")
    tracked = run("git", "ls-files", "-z", "--", "crates", "third_party/czkawka_core",
                  "Cargo.toml", "Cargo.lock", "LICENSE", "NOTICE").split("\0")
    required = {"Cargo.toml", "Cargo.lock", "LICENSE", "NOTICE", "crates/disksora-desktop/Cargo.toml",
                "third_party/czkawka_core/Cargo.toml"}
    if not required.issubset(tracked):
        raise ValueError("Missing tracked workspace files for Sources.zip")
    with ZipFile(output / "Sources.zip", "w", ZIP_DEFLATED) as archive:
        for file in filter(None, tracked):
            archive.write(ROOT / file, file)
        archive.write(ROOT / "docs/RELINK.md", "RELINK.md")
        for name, data in sources.items():
            archive.writestr("sources/" + name, data)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--toolchain", default="1.100.1-msvc")
    parser.add_argument("--output", type=Path, required=True)
    parser.add_argument("--update", action="store_true", help="Refresh the reviewed inventory")
    args = parser.parse_args()
    packages = dependencies(args.toolchain)
    inventory, texts, sources = materials(packages)
    if args.update:
        INVENTORY.write_text(inventory, encoding="utf-8", newline="\n")
    if INVENTORY.read_text("utf-8") != inventory:
        raise SystemExit("Windows dependencies changed. Review licenses and run with --update.")
    write_bundle(args.output, texts, sources)
    print(f"Verified {len(packages)} dependencies and bundled {len(sources)} source crates.")


if __name__ == "__main__":
    main()
