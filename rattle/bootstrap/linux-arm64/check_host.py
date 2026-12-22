#!/usr/bin/env python3
# Copyright 2026 Open Rattle contributors
# SPDX-License-Identifier: Apache-2.0
"""Checks that the compiler gives the same bytes on ARM64 Linux as on the machine that runs this.

    check_host.py --compiler build/rattle --archive FILE [--jobs N]
    check_host.py --compiler build/rattle --runner COMMAND [--jobs N]

The compiler here compiles all crates of `rattle` and links two programs for ARM64 Linux: `bootstrap`, which is the
compiler without its optimizer and prover, and `rattle`. The archive has that `bootstrap`, the sources, the steps and
the hash of every file that they made here. On ARM64 Linux, `sh check.sh [JOBS]` in the unpacked archive has `bootstrap`
do the same steps and compares the hashes, so it also builds itself again. That needs a shell with tar, xargs and
sha256sum, and no Python or Cargo. COMMAND runs a shell on such a machine, as for check_programs.py:

    --runner "docker run --rm -i --init --pull=never --platform linux/arm64 alpine:latest"

It says nothing of the prover: `rattle` is linked and compared, but it needs AnTT's library for Linux to run.
"""
import argparse
import hashlib
import io
import shlex
import subprocess
import sys
import tarfile
import tempfile
from pathlib import Path

RATTLE = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(RATTLE / "bootstrap/macos"))
import build_rattle  # noqa: E402
import generate_sources  # noqa: E402

PROGRAMS = {"compiler/cli/bootstrap": [], "compiler/cli/rattle": ["--image", "$ORIGIN/libantt_facade.so"]}

# Runs in the folder that has `rattle`, `steps` and `out`. Each folder of steps waits for the one before it.
RUN = """set -eu
COMPILER=$(cd "$(dirname "$1")" && pwd)/$(basename "$1") OUT=$PWD/out
export COMPILER OUT
mkdir "$OUT"
for group in "$PWD"/steps/*; do
    ls "$group"/* | (cd rattle && xargs -n 1 -P "$2" sh -c 'sh -e "$0" || { echo "failed: $0" >&2; exit 255; }')
done
"""
CHECK = """set -eu
[ "$(uname -sm)" = "Linux aarch64" ] || { echo "this check is for ARM64 Linux" >&2; exit 2; }
sh run.sh ./bootstrap "${1:-2}"
sha256sum -c expected > compared || { grep -v ': OK$' compared; exit 1; }
cmp bootstrap out/bootstrap
echo "the same bytes: $(wc -l < compared) files"
"""


def steps():
    """The commands in groups, as {group: {name: words}}. The paths of sources are relative, since a program names
    them, and OUT/ stands for the folder of what is made."""
    crates = []
    for program in PROGRAMS:
        crates += [it for it in generate_sources.all_crates(program) if it not in crates]
    name = build_rattle.crate_name
    source = {it: str(generate_sources.crate_root(it).relative_to(RATTLE)) for it in crates}
    needs = {it: generate_sources.deps_of(it) for it in crates}

    def words(step, crate, output, last):
        found = [step, "--library-crates", build_rattle.LIBRARY_CRATES, "--crate-name", name(crate), "--output", f"OUT/{output}"]
        for need in needs[crate] if step in ("interface", "mir", "shims") else []:
            found += ["--interface", f"OUT/{name(need)}.interface", "--codegen-interface", f"OUT/{name(need)}.rtc"]
        return found + last

    groups, done, left = {}, set(), crates
    while left:
        ready = [it for it in left if done.issuperset(needs[it])]
        if not ready:
            sys.exit(f"these crates need each other: {left[:5]}")
        groups[f"interface-{len(groups):02}"] = {
            name(it): words("interface", it, f"{name(it)}.interface", ["--codegen-output", f"OUT/{name(it)}.rtc", source[it]])
            for it in ready}
        done.update(ready)
        left = [it for it in left if it not in done]
    groups["mir"] = {name(it): words("mir", it, f"{name(it)}.mir", [source[it]]) for it in crates}
    groups["mir"]["shims"] = words("shims", "compiler/antt", "antt.shims", [source["compiler/antt"]])
    groups["program"] = {
        name(it): words("arm64-link", it, name(it), ["--unproved", "--target", "aarch64-linux", *image,
                                                    *(f"OUT/{name(crate)}.mir" for crate in generate_sources.all_crates(it))])
        for it, image in PROGRAMS.items()}
    return groups


def sources():
    """Every file in the folders of the crates' roots. A crate can't include a file from outside its own."""
    crates = {it for program in PROGRAMS for it in generate_sources.all_crates(program)}
    folders = {generate_sources.crate_root(it).parent for it in crates}
    return sorted({path for folder in folders for path in folder.rglob("*") if path.is_file()})


def prepare(work, compiler, jobs):
    """Does the steps here, and leaves in the folder what the archive needs beside the sources."""
    for group, commands in steps().items():
        folder = work / "steps" / group
        folder.mkdir(parents=True)
        for name, words in commands.items():
            (folder / name).write_text('"$COMPILER" ' + shlex.join(words).replace(" OUT/", ' "$OUT"/') + "\n")
    (work / "run.sh").write_text(RUN)
    (work / "check.sh").write_text(CHECK)
    (work / "rattle").symlink_to(RATTLE)
    subprocess.run(["sh", "run.sh", str(compiler), str(jobs)], cwd=work, check=True)
    made = sorted((work / "out").iterdir())
    (work / "expected").write_text("".join(f"{hashlib.sha256(it.read_bytes()).hexdigest()}  out/{it.name}\n" for it in made))
    return len(made)


def pack(work, archive):
    for name in ("run.sh", "check.sh", "expected", "steps"):
        archive.add(work / name, name)
    archive.add(work / "out/bootstrap", "bootstrap")
    for path in sources():
        archive.add(path.resolve(), f"rattle/{path.relative_to(RATTLE)}")


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--compiler", type=Path, default=RATTLE.parent / "build/rattle")
    parser.add_argument("--archive", type=Path, help="write the archive here, to be checked on another machine")
    parser.add_argument("--runner", type=shlex.split, help="the command that runs a shell on an ARM64 Linux machine")
    parser.add_argument("--jobs", type=int, default=2)
    args = parser.parse_args()
    if not args.archive and not args.runner:
        parser.error("give --archive, --runner or both")

    with tempfile.TemporaryDirectory(prefix="rattle-host-") as scratch:
        work = Path(scratch)
        print(f"made {prepare(work, args.compiler.resolve(), args.jobs)} files here", flush=True)
        packed = args.archive or work / "check.tar"
        with tarfile.open(packed, "w") as archive:
            pack(work, archive)
        if args.runner:
            script = f'work=$(mktemp -d) && cd "$work" && tar -xf - && sh check.sh {args.jobs}; status=$?; cd / && rm -rf "$work"; exit $status'
            with packed.open("rb") as archive:
                sys.exit(subprocess.run([*args.runner, "/bin/sh", "-c", script], stdin=archive).returncode)


if __name__ == "__main__":
    main()
