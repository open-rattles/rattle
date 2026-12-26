#!/usr/bin/env python3
# Copyright 2026 Open Rattle contributors
# SPDX-License-Identifier: Apache-2.0
"""No script, workflow or program of ours starts rustc or cargo.

Open Rattle is built with the Rattle compiler, and what that cannot do yet is not done: no other compiler stands in.
This reads the tracked scripts, workflows and programs of the commit, builds nothing, and refuses every call it finds.

Not counted: antt/, the proof checker, which is Rust; rattle/bootstrap.sh, rattle/bootstrap/ and the Bazel files in BAZEL_ANTT,
which build it; and a cargo call elsewhere whose line names antt. "cargo rattle" is our own tool and no call of cargo.
A Bazel file that loads the Rust rules is a call too. Those in BAZEL_WAITS do so until Rattle can link C code and until the
tests of calling Rust are replaced; the list only gets shorter, and a file that no longer loads them must leave it.

    python3 -B .github/scripts/rustc_uses.py
"""
import re
import subprocess
import sys

EXEMPT = ("antt/", "rattle/bootstrap/", "rattle/bootstrap.sh")
BAZEL_ANTT = ("rattle/MODULE.bazel", "rattle/bazel/antt.BUILD.bazel", "rattle/bazel/antt_src.bzl",
              "rattle/compiler/antt-facade/BUILD.bazel")
BAZEL_WAITS = ("rattle/bazel/foreign.bzl", "rattle/tests/ffi/rust/BUILD.bazel", "rattle/tests/ffi/rust/handles/BUILD.bazel",
               "rattle/tests/ffi/rust/host/BUILD.bazel")
CARGO_COMMANDS = "add|bench|build|check|clippy|doc|fetch|fmt|install|metadata|miri|run|rustc|test|tree|update|vendor"
# As a word of a shell line, with an argument that a sentence would not have.
SHELL = re.compile(r"(?<![\w./\"'-])(?:rustc(?=\s+(?:-|\"?\$|@))|cargo(?=\s+(?:\+\S+\s+)?(?:-|(?:" + CARGO_COMMANDS
                   + r")\b)))|(?<=:-)rustc(?=\})")
# As the program of a list, of a call that takes its arguments, or of a Command; or as a shell line in quotes,
# where a bracket after the command makes it the name of a CI job: "cargo test (Windows)".
QUOTED = re.compile(r"(?:(?:\[|^\s*|\bprogram: |\bCommand::new\(|\bRUSTC[\"'], )[\"']|\([\"'](?=\w+[\"'], *&?[\[\"']))"
                    r"(?:rustc|cargo)(?=[\"'](?!\]))|(?<=[\"'])(?:rustc(?=\s+-)|cargo(?=\s+(?:-|(?:"
                    + CARGO_COMMANDS + r")\b(?! \())))")
BAZEL = re.compile(r"[\"']@rules_rust//|" + SHELL.pattern)
KINDS = {"sh": SHELL, "bash": SHELL, "ps1": SHELL, "yml": SHELL, "yaml": SHELL, "bzl": BAZEL, "bazel": BAZEL,
         "py": QUOTED, "rs": QUOTED, "rt": QUOTED, "js": QUOTED, "mjs": QUOTED, "ts": QUOTED}
NAMES = {"BUILD": BAZEL, "WORKSPACE": BAZEL, "Makefile": SHELL, "Dockerfile": SHELL, "Containerfile": SHELL}


def kind(path, text):
    """The pattern for a file, or None for one that starts no program (prose, data)."""
    name = path.rsplit("/", 1)[-1]
    if name in NAMES:
        return NAMES[name]
    if "." in name:
        found = KINDS.get(name.rsplit(".", 1)[1])
        return None if name.endswith((".yml", ".yaml")) and not path.startswith((".github/workflows/", ".github/actions/")) else found
    first = text.split("\n", 1)[0]
    return None if not first.startswith("#!") else QUOTED if "python" in first else SHELL


def calls(path, text):
    """The lines of a file that call rustc or cargo, one entry a call."""
    pattern = None if path.startswith(EXEMPT) else kind(path, text)
    out = []
    for n, line in enumerate(text.splitlines(), 1) if pattern else ():
        line = re.sub(r"(^|\s)(#|//)(\s.*)?$|^\s*(- )?name: .*", "", line)
        for m in pattern.finditer(line):
            if "cargo" not in m.group() or not re.search(r"\bantt\b", line):
                out.append(f"{path}:{n}: {line.strip()[:120]}")
    return out


def git(*args, ok=(0,), said=None):
    done = subprocess.run(["git", *args], capture_output=True, input=said)
    if done.returncode not in ok:
        raise SystemExit(f"rustc_uses: git {args[0]} failed: {done.stderr.decode(errors='replace').strip()[:300]}")
    return done.stdout


def texts(ref, paths):
    """The files of a commit, read by one git for all of them: one each costs seconds in a check that every landing waits for."""
    out = git("cat-file", "--batch", said="".join(f"{ref}:{path}\n" for path in paths).encode())
    at = 0
    for path in paths:
        head = out.index(b"\n", at)
        at = head + 1 + int(out[at:head].split()[-1]) + 1  # "HASH blob SIZE", the bytes, a line end
        yield path, out[head + 1:at - 1].decode("utf-8", "replace")


def tree(ref):
    """The calls in a commit; only the files that name one of the two programs are read."""
    named = git("grep", "-lIzE", "rustc|cargo|rules_rust", ref, ok=(0, 1)).decode("utf-8", "replace").split("\0")
    paths = [path for path in (name.partition(":")[2] for name in named) if path and not path.startswith(EXEMPT)]
    found, waits = [], set(BAZEL_WAITS)
    for path, text in texts(ref, paths):
        here = calls(path, text)
        if path in BAZEL_WAITS and here:
            waits.discard(path)
        elif path not in BAZEL_ANTT:
            found += here
    return found + [f"{path}: loads no Rust rules any more, so take it off BAZEL_WAITS" for path in sorted(waits)]


def main(ref="HEAD"):
    found = tree(ref)
    for call in found:
        print(f"rustc_uses: {call}", file=sys.stderr)
    if found:
        print("rustc_uses: build it with the Rattle compiler (stack/programs.py, stack/rattle.sh); rustc and cargo build antt/ "
              "and nothing else", file=sys.stderr)
        return 1
    print("rustc_uses: ok (nothing outside antt/ starts rustc or cargo, "
          f"but {len(BAZEL_WAITS)} Bazel files still load the Rust rules)")
    return 0


if __name__ == "__main__":
    sys.exit(main())
