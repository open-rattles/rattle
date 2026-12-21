# AnTT

This folder holds `antt`, the AnTT proof checker, and the standard library `lib` that `antt check` reads. AnTT is a proof assistant for a cubical type theory with Agda-like syntax. It is the tool behind the proofs of Rattle. The source is at https://github.com/openrattleorg/rattle in the folder `antt/`.

`BUILD-INFO.md` names the commit, the toolchain and the SHA-256 of every file here.

## Try it

Unpack the archive anywhere. In a terminal in the unpacked folder, run:

```
antt --version
antt check lib
```

(`antt.exe` on Windows.) The second checks the whole standard library and exits with 0. Exit status of `antt check`: 0 accepted, 1 refused, 2 wrong call, 3 a limit was met.

Nothing is installed, no administrator rights are needed, and the network is not used. A project names the library in its `antt-project.json`, for example `"std": "/path/to/this/folder/lib"`. `antt` keeps a cache of results (on Windows in `%LOCALAPPDATA%\antt\cache`); delete it at any time, or add `--no-cache` to a command.

## What is in the folder

| Path | What it is |
|---|---|
| `antt` or `antt.exe` | the checker, built with `cargo build --release --locked -p antt -p antt-core` |
| `lib/` | the standard library (`std`) and its extensions, with the links of the repository replaced by copies |
| `LICENSE`, `NOTICE`, `NOTICE-antt.md`, `third_party/` | Apache-2.0 and the notices of the works that the library follows |
| `BUILD-INFO.md` | the commit, the toolchain and the checksum of every file |

## Limits

- Windows is checked on a GitHub-hosted Windows Server runner only; the Linux and macOS builds on GitHub's runners too. The files are not signed, so Windows or macOS may warn you.
- On macOS, a browser marks a downloaded file as quarantined, and macOS then refuses to open the unsigned `antt`. Clear the mark once, in the unpacked folder: `xattr -d com.apple.quarantine antt`.
- On Windows `antt.exe` needs the Microsoft Visual C++ runtime (`VCRUNTIME140.dll`), which most PCs have; if Windows says it is missing, install Microsoft's "Visual C++ Redistributable" for x64.
- The Rattle compiler is a separate download. The proof libraries `mathlib` and the cubical port are not in this folder.

Problems: https://github.com/openrattleorg/rattle/issues (say your system, the command and what it printed).
