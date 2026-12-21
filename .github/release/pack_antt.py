#!/usr/bin/env python3
# Copyright 2026 Open Rattle contributors
# SPDX-License-Identifier: Apache-2.0
"""Pack a built antt into a release archive (used by .github/workflows/release.yml).

usage: pack_antt.py TARGET EXE ARCHIVE_KIND OUT_DIR

  TARGET        the name in the archive's name, e.g. x86_64-windows
  EXE           the built binary, e.g. antt/target/release/antt.exe
  ARCHIVE_KIND  zip or tar.gz
  OUT_DIR       where antt-TARGET.(zip|tar.gz) and its .sha256 are written

Run it at the root of a checkout. The environment says which build it is:
COMMIT (the commit's full hash), TOOLCHAIN (the output of `rustc -Vv`),
RUNNER (the runner's image), SOURCE_DATE_EPOCH (the commit's time).

The archive holds antt, the standard library `lib` (its symlinks followed, so that
it stands alone), the licenses, a README and BUILD-INFO.md. Same input, same bytes:
file order, times and owners are fixed.
"""
import gzip, hashlib, io, os, shutil, stat, sys, tarfile, tempfile, time, zipfile
from pathlib import Path

def sha256(path):
    h = hashlib.sha256()
    with open(path, "rb") as f:
        for block in iter(lambda: f.read(1 << 20), b""):
            h.update(block)
    return h.hexdigest()

def main():
    if len(sys.argv) != 5 or sys.argv[3] not in ("zip", "tar.gz"):
        sys.exit(__doc__)
    target, exe, kind, out = sys.argv[1], Path(sys.argv[2]), sys.argv[3], Path(sys.argv[4])
    commit = os.environ["COMMIT"]
    epoch = int(os.environ["SOURCE_DATE_EPOCH"])
    root = Path(".")
    name = f"antt-{target}"
    stage_parent = Path(tempfile.mkdtemp())
    stage = stage_parent / name
    stage.mkdir()
    exe_name = "antt.exe" if exe.suffix == ".exe" else "antt"
    shutil.copy2(exe, stage / exe_name)

    # shutil.copytree follows symlinks by default; a link whose target is missing is an error here.
    shutil.copytree(root / "antt/lib", stage / "lib", symlinks=False)
    for f in (stage / "lib").rglob("*"):
        if f.is_file() and f.stat().st_size < 300 and f.read_text(errors="replace").startswith(("../", "./")) and "\n" not in f.read_text(errors="replace").strip():
            sys.exit(f"{f} is a symlink that was checked out as a text file")

    shutil.copy2(root / "antt/LICENSE", stage / "LICENSE")
    shutil.copy2(root / "NOTICE", stage / "NOTICE")
    shutil.copy2(root / "antt/NOTICE.md", stage / "NOTICE-antt.md")
    # the license and copyright files that sit at the top of each folder of antt/third_party
    for d in sorted((root / "antt/third_party").iterdir()):
        if not d.is_dir():
            continue
        for f in sorted(d.iterdir()):
            if f.is_file() and f.name.upper().startswith(("LICENSE", "LICENCE", "COPYRIGHT", "NOTICE")):
                dest = stage / "third_party" / d.name
                dest.mkdir(parents=True, exist_ok=True)
                shutil.copy2(f, dest / f.name)
    shutil.copy2(root / ".github/release/antt-README.md", stage / "README.md")

    # the first line of `antt --version`; running it is the workflow's job, and it passes it here
    lines = os.environ.get("ANTT_VERSION", "").strip().splitlines()
    version = lines[0].strip() if lines else "(not recorded)"
    files = sorted(p for p in stage.rglob("*") if p.is_file())
    rows = "\n".join(f"{sha256(p)} *{p.relative_to(stage).as_posix()}" for p in files)
    info = f"""# Build information

| | |
|---|---|
| Source | commit `{commit}` of openrattleorg/rattle, folder `antt/`, with no patch |
| Workflow | `.github/workflows/release.yml` at that commit, run by a maintainer |
| Runner | {os.environ.get("RUNNER", "(not recorded)")} |
| Build command | `cargo build --release --locked -p antt -p antt-core` in `antt/` |
| Version line | `{version}` |

Toolchain (`rustc -Vv`):

```
{os.environ.get("TOOLCHAIN", "(not recorded)").strip()}
```

The files of `lib` that are symlinks in the repository are copies of their targets here.

## SHA-256 of every file of the archive

(`BUILD-INFO.md` cannot hold its own checksum; `SHA256SUMS` beside the archive has the checksum of the archive.)

```
{rows}
```
"""
    (stage / "BUILD-INFO.md").write_bytes(info.encode())  # bytes: no CRLF on Windows
    files = sorted(p for p in stage.rglob("*") if p.is_file())

    out.mkdir(parents=True, exist_ok=True)
    archive = out / f"{name}.{kind}"
    def mode(p):
        return 0o755 if p.name == exe_name and p.parent == stage else 0o644
    if kind == "zip":
        with zipfile.ZipFile(archive, "w", zipfile.ZIP_DEFLATED, compresslevel=9) as z:
            t = max(epoch, 315532800)  # zip cannot hold a time before 1980
            tm = time.gmtime(t)[:6]
            for p in files:
                zi = zipfile.ZipInfo(f"{name}/{p.relative_to(stage).as_posix()}", date_time=tm)
                zi.compress_type = zipfile.ZIP_DEFLATED
                zi.external_attr = (stat.S_IFREG | mode(p)) << 16
                z.writestr(zi, p.read_bytes(), compresslevel=9)
    else:
        buf = io.BytesIO()
        with tarfile.open(fileobj=buf, mode="w", format=tarfile.PAX_FORMAT) as t:
            for p in files:
                ti = tarfile.TarInfo(f"{name}/{p.relative_to(stage).as_posix()}")
                data = p.read_bytes()
                ti.size, ti.mtime, ti.mode, ti.uid, ti.gid, ti.uname, ti.gname = len(data), epoch, mode(p), 0, 0, "", ""
                t.addfile(ti, io.BytesIO(data))
        with open(archive, "wb") as raw, gzip.GzipFile(filename="", mode="wb", fileobj=raw, mtime=0, compresslevel=9) as g:
            g.write(buf.getvalue())
    digest = sha256(archive)
    (out / f"{archive.name}.sha256").write_bytes(f"{digest} *{archive.name}\n".encode())
    print(f"{archive.name}: {len(files)} files, sha256 {digest}")
    shutil.rmtree(stage_parent)

main()
