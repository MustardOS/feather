"""Pack Feather, its patched Ruffle and every crate into one archive that builds offline and without Java."""
import json
import os
from pathlib import Path
import re
import shutil
import subprocess
import tarfile
import tomllib

ROOT = Path(__file__).resolve().parent.parent
CARGO = os.environ.get("CARGO", "cargo")
TARGETS = ("aarch64-unknown-linux-gnu", "x86_64-unknown-linux-gnu")
OWN = ("Cargo.lock", "Cargo.toml", "LICENSE", "Makefile", "README.md", "feather_libretro.info", "muos", "patches", "src", "tests", "tools")
UNUSED = {".git", ".github", "desktop", "exporter", "target", "tests", "web"}
LIBRARY = ("native_table.rs", "playerglobal_avm1.swf", "playerglobal_avm2.swf", "playerglobal_import.abc")
BUILD = """fn main() {
    let out = std::path::PathBuf::from(std::env::var_os("OUT_DIR").unwrap());
    for file in std::fs::read_dir("prebuilt").unwrap() {
        let file = file.unwrap();
        std::fs::copy(file.path(), out.join(file.file_name())).unwrap();
    }
    println!("cargo:rustc-env=RUFFLE_PLAYERGLOBAL_ABC_PATH={}/playerglobal_import.abc", out.display());
    println!("cargo:rerun-if-changed=prebuilt");
}
"""


def cargo(*words):
    return subprocess.run([CARGO, *words], cwd=ROOT, check=True, stdout=subprocess.PIPE, text=True).stdout


def class_library():
    found = sorted((ROOT / "target").rglob(LIBRARY[-1]), key=lambda path: path.stat().st_mtime)
    if not found:
        raise SystemExit("Run make first, so that Ruffle's class library exists.")
    return found[-1].parent


def needed():
    crates = set()
    for target in TARGETS:
        tree = cargo("tree", "--locked", "--features", "handheld", "--target", target, "--edges", "normal,build", "--prefix", "none", "--no-dedupe")
        for line in filter(None, tree.splitlines()):
            crate, version = line.split()[:2]
            crates.add(f"{crate}-{version[1:]}")
    return crates


def empty(crate):
    manifest = tomllib.loads((crate / "Cargo.toml").read_text())
    checksum = json.loads((crate / ".cargo-checksum.json").read_text())
    for entry in crate.iterdir():
        if entry.name != "Cargo.toml":
            shutil.rmtree(entry) if entry.is_dir() else entry.unlink()
    sources = [manifest.get("lib", {}).get("path", "src/lib.rs")]
    sources += [part["path"] for kind in ("bin", "example", "test", "bench") for part in manifest.get(kind, []) if "path" in part]
    if isinstance(manifest["package"].get("build"), str):
        sources.append(manifest["package"]["build"])
    for source in sources:
        (crate / source).parent.mkdir(parents=True, exist_ok=True)
        (crate / source).touch()
    (crate / ".cargo-checksum.json").write_text(json.dumps({"files": {}, "package": checksum["package"]}))


def plain(entry):
    entry.uid = entry.gid = entry.mtime = 0
    entry.uname = entry.gname = ""
    entry.mode = 0o755 if entry.isdir() or entry.mode & 0o100 else 0o644
    return entry


def main():
    version = tomllib.loads((ROOT / "Cargo.toml").read_text())["package"]["version"]
    name = f"feather-{version}"
    stage = ROOT / "build" / name
    shutil.rmtree(stage, ignore_errors=True)
    stage.mkdir(parents=True)
    for entry in OWN:
        source = ROOT / entry
        shutil.copytree(source, stage / entry) if source.is_dir() else shutil.copy2(source, stage / entry)
    ruffle = stage / "vendor/ruffle"
    top = ROOT / "vendor/ruffle"
    shutil.copytree(top, ruffle, symlinks=True, ignore=lambda folder, _: UNUSED if Path(folder) == top else ())
    prebuilt = ruffle / "core/prebuilt"
    prebuilt.mkdir()
    built = class_library()
    for file in LIBRARY:
        shutil.copyfile(built / file, prebuilt / file)
    (ruffle / "core/build.rs").write_text(BUILD)
    crates = stage / "vendor/crates"
    config = cargo("vendor", "--locked", "--versioned-dirs", str(crates))
    (stage / ".cargo").mkdir()
    (stage / ".cargo/config.toml").write_text(re.sub(r'^directory = .*$', 'directory = "vendor/crates"', config, flags=re.M))
    keep = needed()
    for crate in crates.iterdir():
        if crate.name not in keep:
            empty(crate)
    archive = ROOT / "build" / f"{name}.tar.xz"
    with tarfile.open(archive, "w:xz", preset=9) as output:
        for path in [stage, *sorted(stage.rglob("*"))]:
            output.add(path, path.relative_to(stage.parent), recursive=False, filter=plain)
    print(f"{archive.relative_to(ROOT)}: {archive.stat().st_size / 1e6:.1f} MB")


main()
