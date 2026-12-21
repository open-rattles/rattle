# /optimize layout ruling: open-rattles fork-owned files

Specialist: Mythos (claude-mythos-5-2), 19 Dec 2026. Read-only. Evidence: repo at `7ad5dc5cc`, `gh` reads of open-rattles/rattle (PRs, issue bodies, labels, runs, branch protection), and local read-only runs of both scripts.

## 0. Verdict on the request

| Point | Ruling |
|---|---|
| "backend / front end / cloud infra / guide" | Mostly exists already. Backend = `antt/ rattle/ x86-model/` (upstream, cannot move). Front end = `site/`. Infra = `.github/` (GitHub fixes that path). Only "guide" is loose at root |
| Real lever | 4 fork root entries (3 docs + `rfcs/`) fold into one `docs/`. Root goes from 17 visible entries to 14. Nothing else can move without cost exceeding the gain |
| Bigger problem than crowding | The fork's controls are weak: one is not run, neither has a test, one can be switched off by the PR it judges (section 3) |

## 1. Layout

| ID | Ruling | What and why | Acceptance test |
|---|---|---|---|
| OPT-OR-001 | change | New root `docs/`. Move `GOVERNANCE.yaml`, `ROADMAP.yaml`, `FORK-CHANGES.yaml`, `rfcs/` into it (`git mv`, one PR). `docs/` is a GitHub-detected folder, so a later CODE_OF_CONDUCT or SUPPORT adds no root entry. Linux keeps process docs under `Documentation/`; Rust keeps governance and RFCs out of the root | `ls` at root shows 14 entries; `git log --follow docs/ROADMAP.yaml` reaches old history; link check (OPT-OR-010) green |
| OPT-OR-002 | keep | `CONTRIBUTING.yaml` at root. 14 issue bodies (#14, #37-#49), `site/llms.txt:10`, `welcome.yml:24,28`, `AGENTS.md:7`, `antt/README.md:3`, PR template link it; GitHub blob links do not redirect on a move. Rust and Linux keep it at root | `curl -I` of `blob/main/CONTRIBUTING.yaml` is 200 after the move PR |
| OPT-OR-003 | keep | `SECURITY.yaml` at root. One entry saved does not pay for a soundness reporter missing the private channel. Reject `.github/SECURITY.yaml`: `/.github/` is trusted base, so each policy edit would need a `## Soundness` section | Repo "Security policy" tab still resolves |
| OPT-OR-004 | keep | `MAINTAINERS` at root (Linux convention; `F:` patterns are root-relative). `the_builder_against_a_text.rs:4278` says "RATTLE'S MAINTAINERS" in prose, an upstream comment, not a file reference: no edit | n/a |
| OPT-OR-005 | reject | Renaming `site/` to `frontend/` or `web/`. It is one static page; a rename touches `pages.yml:1,7,30` and `MAINTAINERS:40` for no gain, and "frontend" would collide in meaning with RFC #58 | n/a |
| OPT-OR-006 | reject | An `infra/` folder for `.github/scripts`. Only workflows call them; they share the `.github/` trust fence in CODEOWNERS | n/a |
| OPT-OR-007 | keep | The 4 fork files in `antt/docs/`. They are AnTT docs, indexed by `antt/docs/README.md`, linked from issue #15, `site/` (2 places), README, CONTRIBUTING | n/a |
| OPT-OR-008 | reject | RFC #58's option `rattle/library/ui` (its line 124). That folder is upstream-owned and trusted (`CODEOWNERS:19`): every UI commit would need a soundness argument and Bazel edits to upstream files. Rule a fork-owned top-level `ui/`, created when the RFC is accepted. No empty placeholder folders now | RFC text names `ui/`; `trusted_base.py --paths ui/x.rt` prints nothing |
| OPT-OR-009 | change | Order: merge #35, #57, #58 first (they edit `FORK-CHANGES.yaml`, `ROADMAP.yaml`, add `rfcs/0000-front-end.md`; a move under them gives rename and directory-rename conflicts). Then OPT-OR-010, then the move PR, then edit issue bodies | No open PR touches a moved path when the move PR opens |
| OPT-OR-010 | change | Add a link check to the PR gate before moving: every relative link in fork-owned `.md` files and every `blob/main/<path>` in `site/` and `.github/` resolves to a tracked file. Today nothing checks, and `ROADMAP.yaml` links `THREAT_MODEL.md` at root, which does not exist (real path `rattle/docs/THREAT_MODEL.md`) | Check fails on today's `ROADMAP.yaml`; passes after the fix; fails if `CONTRIBUTING.yaml` is renamed without updating `site/llms.txt` |

### References to change for OPT-OR-001

| Moved | Edits needed | Issue bodies |
|---|---|---|
| `ROADMAP.yaml` | `README.md:14`; `CONTRIBUTING.yaml:10`; `MAINTAINERS:20,36`; `platforms.yml:4` (comment); inside it, every relative link gains `../` (`CONTRIBUTING.yaml` at line 8, and the broken `THREAT_MODEL.md` becomes `../rattle/docs/THREAT_MODEL.md`). `GOVERNANCE.yaml:12` stays valid (sibling) | #14 and #26: edit `blob/main/ROADMAP.yaml` to `blob/main/docs/ROADMAP.yaml` |
| `GOVERNANCE.yaml` | `README.md:15`; inside it `CONTRIBUTING.yaml` becomes `../CONTRIBUTING.yaml` (line 11). Its `rfcs/README.md` and `ROADMAP.yaml` links stay valid | none |
| `FORK-CHANGES.yaml` | `NOTICE:15` (already a FORK-CHANGES row, no new row); `fork_changes.py:2,5,29,33,36` (the `::error file=` path must be the real path or annotations detach); `upstream-sync.yml:56,80`; the step name #35 adds | none |
| `rfcs/` | `CONTRIBUTING.yaml:11,17`; `MAINTAINERS:39`; `rfcs/README.md:24` becomes `../../CONTRIBUTING.yaml`. `GOVERNANCE.yaml:10` stays valid | none |
| all | `MAINTAINERS` gains `F: docs/`. Untouched: `site/index.html`, `site/llms.txt`, `welcome.yml`, `AGENTS.md`, `antt/README.md`, PR template, CODEOWNERS | 13 others (#37-#49) need no edit |

Upstream-owned files edited by the move: `README.md` (2 lines) and `NOTICE` (1 line), both already listed, both in fork-added text. No new merge-conflict surface.

## 2. Cohesion

| ID | Ruling | Module | Reason |
|---|---|---|---|
| OPT-OR-020 | change (merge) | `antt.yml` job `macos` + `platforms.yml` matrix | Not independent: the same 3-step recipe and the same grep string are written twice (`antt.yml:84-92`, `platforms.yml:54-62`; #55 adds a third), and "does this touch antt" is decided two ways (diff job vs `paths:`). Make one `build` matrix job in `antt.yml` behind `changes`; delete `platforms.yml`. Only after #35, so the required check is `ci-ok`, not a job name |
| OPT-OR-021 | keep | `antt.yml` with #35's `repo` and `ci-ok` jobs | `ci-ok` can only `needs:` jobs in its own file. That is the shared fence. Do not split repo checks into their own workflow |
| OPT-OR-022 | keep | `trusted-base.yml` separate | It must rerun on `edited`; in `antt.yml` a description edit would cancel a running one-hour gate |
| OPT-OR-023 | keep | `claim.yml`, `welcome.yml`, `pages.yml`, `upstream-sync.yml`, `dependabot.yml` | Each has its own trigger, permissions and failure domain. `upstream-sync`'s one long step is one lifecycle (fetch, judge, merge, push, PR); splitting it would split the `tell` helper |
| OPT-OR-024 | keep | `fork_changes.py`, `trusted_base.py` as two files | Different inputs, triggers and outputs. Do not merge into one "checks.py". Inside `fork_changes.py`, lift the set comparison out of `main` so it can be tested (a function, not a new module) |
| OPT-OR-025 | keep | `site/index.html` as one file | One page, one deploy. Extracting CSS adds a request and a file for nothing. Its real fault is duplicated content (OPT-OR-045) |

## 3. Defects and controls

| ID | Ruling | Defect and evidence | Acceptance test |
|---|---|---|---|
| OPT-OR-030 | change | `fork_changes.py` is run by no workflow on `main`; `FORK-CHANGES.yaml:8` says it "checks this list". Only unmerged #35 wires it in. (Run by hand today: 22 files, 22 rows, exit 0) | A PR that edits an upstream file with no row gets a red `ci-ok` |
| OPT-OR-031 | change | Neither script has a test. `trusted_base.py:9` offers `--paths` "for tests"; no test exists. A wrong `trusted()` or a wrong diff filter passes CI | `python3 -m unittest` in the `repo` job. fork_changes on a throwaway repo: missing row exits 1, stale row exits 1, rename listed under old name exits 0, typechange without row exits 1. trusted_base: table of paths incl. `antt/devloop.sh.bak` false, `x/lean-toolchain` true, `antt/kernelsX/a` false. Break either function: test goes red |
| OPT-OR-032 | change | `trusted-base.yml` checks out the PR and runs the PR's own `trusted_base.py` against the PR's own `CODEOWNERS`. A PR that deletes the `/antt/kernels/` and `/.github/` lines and edits a kernel gets `hit = []` and passes; a PR that makes the script `return 0` also passes | Check out `base.sha`, fetch `refs/pull/N/head`, diff base...head with base's script and list. Test PR that removes a CODEOWNERS line and edits that path: red without `## Soundness` |
| OPT-OR-033 | change | `trusted-base` is not a required check. Protection requires only `does this touch antt` and `release build (macOS arm64)`. A red trusted-base PR is mergeable | Protection lists `trusted-base` (it runs on every PR, so it always reports) and, after #35, `ci-ok` |
| OPT-OR-034 | change | `trusted()` fails open on any pattern form it does not know. Measured: `*.rs`, `docs`, `/antt/crates/antt-*/` each match nothing, silently | `patterns()` exits 2 on a pattern outside the three supported forms; unit test asserts it |
| OPT-OR-035 | change (owner decision) | `soundness_text` accepts `n/a`, `- [ ] none`, or text inside a code fence. That is tolerable only if a human reads it, but CLAUDE.md lets agents merge their own PRs with `--admin`, which skips the code-owner review. For an agent's trusted-base PR nothing human stands in the path | CLAUDE.md: self-merge does not apply when `trusted_base.py` reports a hit; the owner says yes in chat |
| OPT-OR-036 | change | `fork_changes.py:20` relies on git's rename guess and on `diff.renames` config, omits typechanges (`T`), and opens `FORK-CHANGES.yaml` relative to the cwd while `trusted_base.py` uses `ROOT` | Use `--no-renames --diff-filter=MDT` (a rename is then a delete of the old name, parser loop goes away) and a `ROOT` path. Tests in OPT-OR-031 cover it; run from `antt/` still works |
| OPT-OR-037 | change | A row passes with an empty Why, or with "edited" for a file that is deleted | Row with empty Why exits 1; Change cell must match the diff status |
| OPT-OR-038 | change | `MAINTAINERS` `T:` is a second trusted list and already disagrees with CODEOWNERS: `antt/lib/` sits in an Orphan section with no `T:`; `antt/tools/`, `devloop.sh`, `Cargo.lock`, `rust-toolchain.toml`, `rattle/reference/`, `lakefile.lean`, `lean-toolchain`, `third_party` have no `T:` at all. CODEOWNERS:4 claims to be "the one list" | Drop `T:` from MAINTAINERS and point to CODEOWNERS, or test that each CODEOWNERS path lies under a `T: yes` section. Also test every `F:` path and CODEOWNERS pattern matches a tracked file (all do today) |
| OPT-OR-039 | change | `welcome.yml` on `pull_request_target`: 9 of 9 runs are `startup_failure` (latest: run 50489847180, PR #58); the `issues` trigger succeeds 14 of 14. No first PR has ever been greeted. Cause not established from the API; the run page states it | Next PR's `welcome` run concludes success or skipped, never startup_failure |
| OPT-OR-040 | change | `upstream-sync.yml:105-106` overwrites the PR body on each refresh, deleting a `## Soundness` section a maintainer wrote; and a PR opened by `GITHUB_TOKEN` never triggers `trusted-base` at all. Once OPT-OR-033 lands, sync PRs stall | The workflow writes a true `## Soundness` section itself ("upstream commits A..B taken unmodified") and dispatches the check; rerun keeps it. A sync PR shows `trusted-base` green without hand edits |
| OPT-OR-041 | change | "Check it again from the cache" (`antt.yml:88-92`, `platforms.yml:58-62`) fails only if stderr has one sentence. A cache that silently rechecks everything, or a reworded message, passes | Assert the positive cache-hit signal antt reports on the second run (look it up in `antt/crates/antt-cli/src/lib.rs`); deleting the cache dir between runs must turn the step red |
| OPT-OR-042 | change | `antt/docs/first-proof/` (project + `Lib.antt`) is checked by nothing, though CONTRIBUTING:107 says shown output comes from a real run | Build lane runs the tutorial's commands (`first-proof.md:55,87`) and compares with the page; breaking `Lib.antt` turns it red |
| OPT-OR-043 | keep | Any `antt/**` change, docs included, runs the full gate. Correct: `antt/docs` is a test input (`antt/crates/antt/tests/primer.rs`, `front_page.rs`, the codes-page step in `devloop.sh:185`). A docs skip would weaken the gate | n/a |
| OPT-OR-044 | change (land #35) | On `main`, `cancel-in-progress: true` lets a later merge cancel an earlier merge's gate; required checks are per-job names, and a renamed job stops being required. #35 fixes all three | After #35: two quick merges each finish their run; protection requires only `ci-ok` and `trusted-base` |
| OPT-OR-045 | change | `site/` content is unchecked and drifts: FAQ is written twice (JSON-LD 5 questions, visible table 4); line 133 still asks for "a first-proof tutorial" that exists; line 124 hard-codes "2178 declarations"; `sitemap.xml` dates are typed by hand; `llms.txt` roadmap lists only #1 | Link check (OPT-OR-010) covers `site/`; JSON-LD parses and its questions equal the visible ones; the stale row and count are fixed or sourced |
| OPT-OR-046 | change | `claim.yml`: `/release` from someone never assigned posts "it's open for anyone to /claim" even while others hold it; `$WHO` is spliced into a jq program (`:34`) | `/release` by a non-assignee posts nothing false; jq uses `--arg` |
| OPT-OR-047 | keep | Dependabot's weekly Actions PR touches `/.github/` and goes red on `trusted-base` until a human writes the section. Intended: a pin bump changes what CI trusts. Do not exempt it | A dependabot PR is red until `## Soundness` is added |
| OPT-OR-048 | keep (tracked #5) | Unmet goal: no required check runs a test suite. The Linux landing gate is advisory; the required macOS job only builds and checks `lib`. `ROADMAP.yaml` says so honestly ("Tier 1: none yet") | `landing` joins `ci-ok`'s `needs` after three green runs |

## 4. Order of work

| Step | Do | Findings |
|---|---|---|
| 1 | Merge #35, #57, #58 (and #53, #55 as they pass) | 009, 030, 044 |
| 2 | Harden controls: tests, base-revision check, fail-closed patterns, required check | 031-034, 036-038, 040 |
| 3 | Add the link check; fix `ROADMAP.yaml`'s broken link | 010 |
| 4 | Move PR: `docs/` with the reference edits in section 1; then edit issues #14, #26 | 001 |
| 5 | Merge the build lanes; fix welcome, cache check, tutorial check, site drift, claim | 020, 039, 041, 042, 045, 046 |
| 6 | Owner decisions: self-merge on trusted-base hits; `ui/` for RFC #58 | 035, 008 |
