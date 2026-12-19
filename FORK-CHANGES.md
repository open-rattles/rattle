# What this fork changes in upstream's files

Open Rattles adds files freely, but every file it **edits, renames or deletes** from [anthropics/rattle](https://github.com/anthropics/rattle) is listed here with the reason. Each one can conflict when we merge upstream, and Apache 2.0 section 4(b) asks that changed files say so.

Rules:

- Prefer a new file to an edit of an upstream file: wrap, don't edit.
- An edit, rename or delete of an upstream file adds or updates its row here in the same PR. `.github/scripts/fork_changes.py` checks this list against the real diff from upstream.
- When upstream takes one of these changes, the row goes away.

| File | Change | Why |
|---|---|---|
| `AGENTS.md` | edited | Point agents at this fork's process and checks |
| `CLAUDE.md` | edited | This fork's merge rules: topic branch, PR, CI, merge commit |
| `NOTICE` | edited | Upstream's notice kept; a paragraph saying this is a community fork added |
| `README.md` | edited | Fork name, how to contribute, roadmap and governance links |
| `antt/.gitignore` | edited | Ignore the marker files the tool self-tests use |
| `antt/Cargo.lock` | edited | Dependency for reading the macOS build id |
| `antt/README.md` | edited | macOS cache support, the gate CI runs, Linux and ARM64 notes |
| `antt/docs/overview.md` | edited | Say this fork takes contributions (upstream does not) |
| `antt/crates/antt-core/tests/core/shown.rs` | edited | Skip the `/dev/full` case on macOS, which has none |
| `antt/crates/antt-elab/Cargo.toml` | edited | Dependency for reading the macOS build id |
| `antt/crates/antt-elab/build.rs` | edited | Stamp the source state, so the cache can tell builds apart |
| `antt/crates/antt-elab/src/artifact.rs` | edited | Use the Mach-O `LC_UUID` as the build id on macOS (trusted base: the cache identity) |
| `antt/crates/antt-refiner/src/call.rs` | edited | Follows the rename of `con.rs` (#33) |
| `antt/mathlib/GUIDE.md` | edited | Say that the module for `Con` is `Names.Con_` (#33) |
| `antt/mathlib/third_party/mathlib/src/Names/Con.antt` | renamed to `Names/Con_.antt` | `CON` is a reserved name on Windows, so the file could not be checked out there (#33) |
| `antt/tools/agda2antt/src/emit/mod.rs` | edited | Override file names escape the characters Windows refuses (`*` as `%2A`) (#33) |
| `antt/tools/agda2antt/src/main.rs` | edited | Look overrides up by the escaped file name (#33) |
| `antt/third_party/cubical/overrides/Cubical.Hits.Pushout.Properties/pushout_iso*.antt` | renamed to `pushout_iso%2A.antt` | `*` cannot stand in a file name on Windows (#33) |
| `antt/port/cubical/overrides/Cubical.Hits.Pushout.Properties/pushout_iso*.antt` | renamed to `pushout_iso%2A.antt` | The link to the file above, renamed with it (#33) |
| `antt/third_party/cubical/src/Cubical/Hits/Pushout/Properties.antt` | edited | The comment naming the override file gives its new name (#33) |
| `antt/crates/antt-refiner/src/con.rs` | renamed to `constructors.rs` | `CON` is a reserved name on Windows, so the file could not be checked out there (#33) |
| `antt/crates/antt-refiner/src/lib.rs` | edited | Follows the rename of `con.rs` (#33) |
| `antt/crates/antt-process-sys/src/lib.rs` | edited | macOS support for process limits |
| `antt/crates/antt/tests/cli_cache_on_trust.rs` | edited | Skip the `/dev/full` case on macOS |
| `antt/crates/antt/tests/cli_streams_that_cannot_be_written.rs` | edited | Skip the `/dev/full` and `ulimit -v` cases on macOS |
| `antt/devloop.sh` | edited | `DEVLOOP_SERIAL=1`, so the landing gate fits a 16 GB free runner |
| `antt/docs/README.md` | edited | Index rows for the macOS build page and the first-proof tutorial |
| `antt/tools/long-mismatches/long_mismatches.py` | edited | Self-test stand-ins signalled by a marker file, not an environment variable |
| `antt/tools/paste-back/paste_back.py` | edited | Same as above |
| `antt/tools/sketch-sweep/sweep.py` | edited | Its self-test passes on macOS |
| `x86-model/x86-examples/doom/run.sh` | edited | Names the guest chose are not split into words, and `mv` follows no link out of the box (#97) |
| `x86-model/x86-examples/nginx/run.sh` | edited | Stop the script's own child, not the process that the guest names (#97) |
| `x86-model/x86-run/confine.c` | edited | Refuse `TIOCSTI` on a terminal (#96) |
