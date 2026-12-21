# Open Rattles: structural review and 8-week plan

Reviewer: claude-mythos-5-2, read-only, 19 Dec 2026 (about 12:00 UTC). Checkout `main` at `db1bacdb9`; upstream `anthropics/rattle` at `3237c1496` (one commit, 17 Dec 2026). Nothing was built, run, edited or posted. Row numbers are global to this report.

## 0. Verdict

| # | Point | Detail |
|---|---|---|
| 101 | The fork is 2 days old and 30 commits ahead | Almost all of it is process and docs; the code delta is macOS cache support |
| 102 | The real gate has never passed | `devloop --landing` is red, killed or cancelled on every run so far |
| 103 | The process on paper is ahead of the process in force | DCO, "nobody pushes to main", "CI runs the full gate" are all untrue today |
| 104 | The roadmap is too wide and flat | 9 platforms + GPU + TPU + Python shown as equal rows; ARM64 Linux alone is 137-265 person-weeks by the project's own estimate |
| 105 | Nothing an outsider can pick up | Both `good first issue`s are already taken by the owner's own PRs |
| 106 | The fork has never run a Rattle program | Issue #10 says so; `rattle/` PRs get no CI at all |
| 107 | Biggest unused asset | Upstream has ~45 open PRs and ~130 issues from people who want to contribute and can't |

## 1. Structural review

### 1.1 CI and gating

| # | Finding | Sev | Evidence |
|---|---|---|---|
| 108 | The Linux gate has never been green | blocker | Runs 50471857130 (paste_back cases, exit 1), 50477459931 (exit 143, `Terminated` at 10:50:42), 50479508705 (cancelled after 55 min) |
| 109 | The gate is not a required check | blocker | Branch protection contexts: only `does this touch antt` and `release build (macOS arm64)` |
| 110 | Required checks are vacuous outside `antt/` | blocker | `antt.yml:46,70` skip both jobs; a PR to `rattle/`, `x86-model/`, `.github/` passes on a 15 s diff job |
| 111 | `rattle/` and `x86-model/` have no CI at all | blocker | No workflow builds them; `antt.yml:2` says why; 14+ upstream PRs touch `rattle/` |
| 112 | Pushes to `main` cancel each other's gate | important | `antt.yml:17-19` `cancel-in-progress: true` on `refs/heads/main`; 4 main runs cancelled today |
| 113 | Exit 143 is unexplained | important | Log shows `Terminated python3 tools/par-tests/par_tests.py build`; OOM vs cancel cannot be told read-only |
| 114 | `welcome` fails to start on every PR | important | 13 of 13 `pull_request_target` runs are `startup_failure` (e.g. 50483715624); issue runs pass. Cause not readable from the API |
| 115 | PR #34 and PR #30 are split wrongly | important | #34 = rename only (`con.rs => constructors.rs`, 0 lines); the two `mod`/path edits sit in #30. Each fails alone with E0583 |
| 116 | #30's `paths:` filter will hide its checks | minor | `platforms.yml` (PR #30) lines 9-13: fine while not required; breaks if ever made required |
| 117 | Actions not pinned on `main` | important | `antt.yml:28,53,56,78,81`, `pages.yml:26-32`, `welcome.yml:19` use tags; only `upstream-sync.yml:22` is pinned. PR #11 open |
| 118 | Repo allows any action, no SHA rule | minor | `actions/permissions`: `allowed_actions: all`, `sha_pinning_required: false` |
| 119 | Site and docs overstate CI | important | `site/index.html` step 4 and `site/llms.txt:18` say "CI runs the full gate"; `devloop.sh:25` says `--landing` leaves steps out |
| 120 | Mac contributors cannot run the gate | important | `antt/docs/building-on-macos.md:46` (bash 4, GNU sed); the pitch is "Mac-friendly" |
| 121 | The gate takes about an hour when it works | minor | `AGENTS.md:9`; unproven: no run has finished |

| # | For | Fix | Done when |
|---|---|---|---|
| 122 | 108, 113 | Reproduce `DEVLOOP_SERIAL=1` in the Colima VM at 16 GiB with `/usr/bin/time -v`; post peak RSS on #5 | One full green run on `ubuntu-latest` |
| 123 | 109 | After 3 green runs in a row, add `devloop --landing (Linux x86-64)` to required checks | `gh api .../protection` lists it |
| 124 | 110 | Add an always-run `ci-ok` job (`if: always()`, `needs:` all) that fails unless each needed job is success or skipped; require only that | One required context, never vacuous by accident |
| 125 | 111 | Add cheap lanes now: `actionlint`+`zizmor` for `.github/`, link check for docs, Windows-path check; later a `rattle` lane from a prebuilt toolchain (row 216) | Every top folder has at least one check |
| 126 | 112 | `cancel-in-progress: ${{ github.event_name == 'pull_request' }}` | A main run finishes after two merges in a row |
| 127 | 114 | Merge #11 (moves to `first-interaction` v3 inputs); if still failing, replace with 15 lines of `gh` in a script step | A test PR from a second account gets greeted |
| 128 | 115 | Move the two edits into #34; drop them from #30; land #34 first | #34 green alone; `git bisect` rule (CONTRIBUTING:47) holds |
| 129 | 117, 118 | Merge #11; then set org policy "require SHA pinning" | `sha_pinning_required: true` |
| 130 | 119 | Say "CI runs the landing gate (not yet required)" until rows 122-123 are done | Text matches protection settings |
| 131 | 120 | Ship `antt/Dockerfile.gate` + one `make gate` line that runs the gate in Colima/Docker | A Mac user runs the gate with one command |

### 1.2 Governance and process

| # | Finding | Sev | Evidence |
|---|---|---|---|
| 132 | The project breaks its own DCO rule | blocker | 0 of 24 fork commits carry `Signed-off-by`; all 24 carry `Co-Authored-By: Claude`. CONTRIBUTING:49,75-79; PR template:16 |
| 133 | DCO is not enforced | important | No DCO check in `.github/`; `web_commit_signoff_required: false` |
| 134 | "Nobody pushes to main" is not enforced | important | `enforce_admins: false`; CLAUDE.md:14 merges with `--admin`, which also skips status checks |
| 135 | 13 commits reached `main` without a PR | minor | `git log --first-parent --no-merges upstream/main..main`; before the rule existed (93d531093) |
| 136 | Agents hold an admin token while reading outside text | important | CLAUDE.md:14-15: same agent merges with `--admin` and summarizes outside diffs (prompt-injection path) |
| 137 | One person is every role | important | MAINTAINERS: all `M:` are `@noler-projects`; org has 1 member; `two_factor_requirement_enabled: false` |
| 138 | MAINTAINERS and CODEOWNERS can drift | minor | MAINTAINERS:6 "CODEOWNERS is what GitHub enforces"; two hand-kept files |
| 139 | CODEOWNERS is all one owner, so it adds nothing | minor | `.github/CODEOWNERS:2` `* @noler-projects` makes lines 4-18 redundant |
| 140 | No written decision rule or succession | important | No GOVERNANCE file; rfcs/README.md:21 "A maintainer decides" |
| 141 | Conduct reports go to the security channel | minor | CONTRIBUTING.yaml:122; advisories are the wrong tool for conduct |
| 142 | 12 self-merged PRs in 30 minutes reads as theatre | minor | PRs #8-#29, 11:16-11:44 UTC; harmless, but outsiders look at this |
| 143 | Planning lives in private YAML | important | TODO/MISTAKES/AUDIT YAML symlinked and git-excluded; contributors cannot see priorities |
| 144 | Wiki on, Discussions on but empty, no templates | minor | `hasWikiEnabled: true`; 0 discussions; `ISSUE_TEMPLATE/` has only `config.yml` |
| 145 | Secret scanning and Dependabot are off | minor | `security_and_analysis`: all `disabled` (free for public repos) |

| # | For | Fix | Done when |
|---|---|---|---|
| 146 | 132, 133 | Decide: either the owner signs off every agent commit (a human act), or drop DCO for a one-line "inbound = outbound, Apache 2.0" rule. Then add the DCO app or a 10-line check | Rule in CONTRIBUTING equals what `git log` shows |
| 147 | 134 | Two rulesets: (A) PR + required checks, no bypass, admins included; (B) 1 approval + code owner, bypass = admin role, "pull requests only" | `--admin` can skip review but never CI |
| 148 | 136 | Give agents a fine-grained token: contents/PR write, no admin, no settings; merging own PRs goes through ruleset B's bypass | Token scopes listed in CLAUDE.md |
| 149 | 137 | Require 2FA in the org; add a second org owner (even a cold backup account) | `two_factor_requirement_enabled: true` |
| 150 | 138, 139 | Generate CODEOWNERS from MAINTAINERS in CI (fail on drift); keep only real rules | One source of truth |
| 151 | 140 | Add a 30-line GOVERNANCE.yaml: BDFL now; how one becomes `R:` then `M:`; what happens if the owner is away 30 days | File exists, linked from README |
| 152 | 141 | Give a conduct contact that is not the advisory form (a role mailbox) | CONTRIBUTING updated |
| 153 | 143 | Keep private YAML for private notes only; every work item an outsider could do must be a public issue | No TODO id without an issue number |
| 154 | 144, 145 | Wiki off; Discussions with 3 categories (Q&A, Ideas, Show); issue forms for bug / soundness-redirect / question; turn on secret scanning + push protection + Dependabot alerts | Settings read back from `gh api` |

### 1.3 Security of workflows that outsiders can trigger

| # | Finding | Sev | Evidence |
|---|---|---|---|
| 155 | `welcome.yml` design is safe, pin is not | minor | `pull_request_target` with no checkout (welcome.yml:8,19); mutable `@v1` tag runs with a write token |
| 156 | `claim.yml` is injection-safe | ok | Body reaches the shell only by env (claim.yml:23-31); no checkout; `issues: write` only |
| 157 | `/claim` can be squatted | minor | Anyone can self-assign any issue, tracking issues included; no cap; no expiry job (CONTRIBUTING:38 is manual) |
| 158 | `/claim` works on closed issues and loops comments | minor | claim.yml:15-19 has no `state == 'open'` test; each command posts a bot comment |
| 159 | Fork PRs run with a read token and no secrets | ok | `antt.yml:14-15`; default workflow permission is `read`; approval policy `first_time_contributors` |
| 160 | Fork PRs can burn 350 runner-minutes each | minor | `antt.yml:48`; the approval gate is the only limit |
| 161 | `upstream-sync` holds `contents: write` | minor | upstream-sync.yml:10-13; scheduled only, no outside trigger; acceptable |
| 162 | No workflow linting | minor | No `actionlint`/`zizmor` job; PR #30 says actionlint was run by hand |

| # | For | Fix | Done when |
|---|---|---|---|
| 163 | 155 | PR #11 | Merged |
| 164 | 157, 158 | In `claim.yml`: require open issue, refuse `C-tracking-issue`, cap 2 open claims per user; add a weekly job that releases claims idle 30 days | Three cases tested on a scratch issue |
| 165 | 160 | Keep `first_time_contributors`; cut PR timeout to 120 min once the gate's real time is known | Timeout matches measured time x 1.5 |
| 166 | 162 | Add `actionlint` + `zizmor` on `.github/**` as a required lane | Lane exists |

### 1.4 Licensing, attribution, name

| # | Finding | Sev | Evidence |
|---|---|---|---|
| 167 | Modified upstream files carry no change notice | important | Apache 2.0 section 4(b). 11 changed source files have none (e.g. `antt/crates/antt-elab/src/artifact.rs`, `antt/devloop.sh`); upstream itself writes `-- Modified by Anthropic, 2026-12-14` (`Target.antt:1`) |
| 168 | Root NOTICE handling is right | ok | NOTICE:1-9 kept; fork paragraph appended (NOTICE:11-14) |
| 169 | New fork code sits under "Copyright Anthropic" headers with no fork line | minor | `artifact.rs:1` header unchanged after +83 lines |
| 170 | A stale "not accepting contributions" line remains | minor | `antt/docs/overview.md:5` |
| 171 | The name leans on Anthropic's mark | important | Apache 2.0 section 6 grants no trademark right. Site title "Open Rattle: the open source Rattle language"; keywords `rattle language, rattle programming language, contribute to rattle` (`site/index.html` meta) |
| 172 | "The open Rattle that does" implies upstream is not open source | important | `site/index.html` hero; upstream is Apache 2.0 too. This is the line most likely to draw a complaint |
| 173 | Whether "Rattle" is a registered mark is unknown | n/a | Cannot be determined read-only from here; needs a USPTO/EUIPO search by the owner |
| 174 | Disclaimers are present and prominent | ok | README.md:5-6; site footer; NOTICE:13 |
| 175 | No policy for taking upstream PR code | important | 25eb98022 says "Written fresh, not taken from upstream PR #83"; no written rule either way |
| 176 | Third-party notices are inherited intact | ok | `antt/NOTICE.md`, `rattle/NOTICE`, `x86-model/*/NOTICE` untouched in `git diff upstream/main` |

| # | For | Fix | Done when |
|---|---|---|---|
| 177 | 167, 169 | Add `Modified by the Open Rattle contributors, <year>` under the header of each changed upstream file; a CI script compares `git diff --name-only upstream/main` with the headers | Script green |
| 178 | 170 | One-line doc PR (good first issue) | grep finds none |
| 179 | 171, 172 | Use the name only to describe: "Open Rattles, a community fork of Anthropic's Rattle". Drop the keyword list and "the open Rattle". Add TRADEMARKS.md | Site diff merged |
| 180 | 171 | Never publish a package or binary named `rattle`/`antt` to crates.io, PyPI, Homebrew or npm; use `open-rattles-*` | Rule in CONTRIBUTING |
| 181 | 173 | Keep a rename plan ready (Valkey, OpenTofu, LibreOffice all had to): names live in one place per file, no logo that echoes Anthropic | One-page plan in the private repo |
| 182 | 175 | Write the rule: upstream PR commits are Apache 2.0 (GitHub ToS D.6), may be cherry-picked with the author kept, `(cherry picked from anthropics/rattle#N)`, and a maintainer sign-off | Section in CONTRIBUTING |

### 1.5 Upstream sync

| # | Finding | Sev | Evidence |
|---|---|---|---|
| 183 | Sync PRs arrive with no CI and cannot pass required checks | important | upstream-sync.yml:27,61: `GITHUB_TOKEN` PRs trigger no workflows; merging then needs `--admin` with zero checks |
| 184 | A push that touches workflows will be refused | minor | `GITHUB_TOKEN` cannot write `.github/workflows/`; upstream has none today, so latent |
| 185 | A re-rooted upstream drop kills the job | important | upstream is one squashed commit; on unrelated histories `git merge` fails, `git merge --abort` (line 43) errors under `set -e` |
| 186 | Conflict mode offers a branch that deletes the fork | important | upstream-sync.yml:45 `git reset --hard upstream/main`; merging it as shown would be wrong, and the body's advice ("resolve on this branch") is not possible from that state without redoing the merge |
| 187 | The fork edits upstream files in place and renames them | important | README.md, `devloop.sh`, `artifact.rs`; PR #34 rename; #33 plans to rename `Names/Con.antt` and every `use` of it |
| 188 | No record of what the fork changed and why | important | NOTICE:14 points at Git history only |
| 189 | Weekly is fine; upstream has not moved | ok | `pushed_at` 2026-12-17; 0 commits behind |

| # | For | Fix | Done when |
|---|---|---|---|
| 190 | 183 | After pushing the branch, run `gh workflow run antt.yml --ref upstream-sync` (needs `actions: write`), or open the PR with a GitHub App token | Sync PR shows checks |
| 191 | 185 | Test `git merge-base HEAD upstream/main`; if none, open an issue "upstream re-rooted" and stop | Dry run on a scratch fork |
| 192 | 186 | On conflict, push the conflicted merge as is (markers committed) on the branch, or push nothing and open an issue listing the files | No branch equals bare upstream |
| 193 | 187 | Rule: prefer additive files; wrap, don't edit; every in-place edit and rename gets a row in `FORK-CHANGES.yaml` (path, why, upstream PR if any) | File exists; CI checks it against the diff |
| 194 | 187 | For #33 prefer a loader escape or sparse checkout over renaming mathlib modules | See row 232 |

### 1.6 Trusted base

| # | Finding | Sev | Evidence |
|---|---|---|---|
| 195 | The fork already changed the cache identity, the known soundness hole class | important | `artifact.rs` +83 (LC_UUID as build id), `build.rs` stamp rule; THREAT_MODEL.md:53 names stale caches as hole no. 1 |
| 196 | That change landed with no PR and no soundness note in-tree | important | 25eb98022 is a direct commit; "Design reviewed by claude-mythos-5-2" is in the message only |
| 197 | Protection of the trusted base is one CODEOWNERS file | important | `.github/CODEOWNERS`; with `--admin` and one owner it enforces nothing |
| 198 | The list of trusted paths is incomplete | important | CODEOWNERS lacks `antt/devloop.sh`, `antt/tools/`, `antt/lib/` (statements), `antt/Cargo.lock`, `rust-toolchain.toml`, `rattle/reference/`, `x86-model/lakefile.lean` |
| 199 | Tests were loosened to pass on macOS by silent return | minor | `shown.rs:201-204` returns early with no "skipped"; Linux still runs them, so the gate is not weaker |
| 200 | Gate tools were edited to pass on the runner | minor | `paste_back.py:5997`, `long_mismatches.py:3063`: env var to marker file; plausible, but it is the gate checking itself |
| 201 | No second-kernel recheck in CI | important | `antt/README.md:69-77` describes `antt-core` (slow, verified kernel); `antt.yml` never runs it |
| 202 | Cache is restored into the gate | minor | `antt.yml:56-59` rust-cache; README.md:114 warns that caches are trusted. PR caches cannot write to main's scope, so risk is low |
| 203 | Nightly toolchain is trusted and pinned | ok | `antt/rust-toolchain.toml` `nightly-2026-08-15` |
| 204 | No soundness regression suite of the fork's own | important | SECURITY.yaml promises fixes; nowhere to put a "must be rejected" case per report |

| # | For | Fix | Done when |
|---|---|---|---|
| 205 | 195, 196 | Write `antt/docs/soundness/macos-build-id.md`: what the id must tell apart, why LC_UUID + source stamp does, what `-no_uuid`, `-random_uuid` and post-link patching do | Doc merged by PR, linked from `building-on-macos.md` |
| 206 | 197, 198 | Add a CI job `trusted-base`: if the diff touches listed paths, require a `## Soundness` section in the PR body and the label `T-trusted-base` | Job red on a test PR without the section |
| 207 | 198 | Extend the path list (row 198) in CODEOWNERS and CONTRIBUTING:113-118 | Lists equal |
| 208 | 199 | Use `#[cfg_attr(target_os = "macos", ignore = "no /dev/full")]` so skips are counted | `cargo test` prints them as ignored |
| 209 | 201 | Add a lane: `antt check lib` into a fresh cache, then `antt-core` over it with the slow kernel | Lane green on Linux and macOS |
| 210 | 204 | Create `antt/fixtures/soundness/`: one file per false statement that must be refused; run in every lane | Folder + runner exist |

### 1.7 Roadmap soundness

| # | Finding | Sev | Evidence |
|---|---|---|---|
| 211 | Step zero is missing: the fork has never bootstrapped | blocker | Issue #10 "Nobody in this fork has compiled and run a Rattle program yet"; ROADMAP.yaml:10 still says Host Yes / Target Yes |
| 212 | The order list starts at S1; S0 is under "Infrastructure" | important | ROADMAP.yaml:39 vs :47-50; #1 lists S0 first |
| 213 | Scale is not stated where readers look | important | #1: S0-S7 = 77-147 person-weeks, S8-S10 = 60-118; ROADMAP.yaml shows 12 goals as equal rows |
| 214 | "Same proof story" is false for most rows | important | ROADMAP.yaml:3. Darwin, Windows, iOS, Android-JNI and Python end at a library boundary: that is the FFI story, which THREAT_MODEL.md:45 says is "only verified down to MIR" plus axioms |
| 215 | "Every other target waits on S1" contradicts #16 and #20 | minor | ROADMAP.yaml:39; #16 "does not wait on #1"; the `Target` record already has `bits32`, `has_system_calls`, `has_threads` (`Target.antt:20-43`) |
| 216 | The bootstrap cannot run on free runners | important | `rattle/README.md:55`: 4-6 h on 12 cores, 32 GiB; free runner is 4 cores, 16 GiB, 6 h cap; local VM is 16 GiB |
| 217 | x86-64 Linux under Rosetta may lack what Rattle needs | important | `rattle/README.md:31` needs AVX2; THREAT_MODEL.md:33 says x86-64-v3; zlib demo uses AVX-512. Rosetta-in-VM support cannot be checked read-only |
| 218 | Wasm is under-ranked | important | #20: formal spec, mechanized models, no weak memory when single-threaded, testable on free runners; `bits32` already in `Target` |
| 219 | A64 co-simulation is cheaper than stated | minor | #7 says "a real ARM64 machine"; `ubuntu-24.04-arm` free runners are real ARM hardware |
| 220 | Metal cannot be proved against | important | #22 lists "Metal (AIR)"; AIR is undocumented bitcode. Route via SPIR-V or label it unproved |
| 221 | "TPU / Trainium support" is really "emit StableHLO" | important | #24 says the ISAs are not public; the roadmap heading promises the chips |
| 222 | GPU and accelerator work cannot be tested in CI | important | Free runners have no GPU; only lavapipe (CPU Vulkan) and the StableHLO reference interpreter fit |
| 223 | Windows ARM64 and iOS rows are pure dependents | minor | #17, #18 add packaging only; they need no tracking issue yet |
| 224 | Effort numbers come from a model survey | minor | #1 says so; S0 will be the first measured number |
| 225 | The relaxed-memory rule is right | ok | #1 "No threads on ARM until S6"; `has_threads` is a `Target` field |
| 226 | LSE baseline and 4 KiB pages are sound choices | ok | #1 rules; Android 16 KiB noted in #19 |

| # | For | Fix | Done when |
|---|---|---|---|
| 227 | 211, 212 | Make S0 the first line of ROADMAP "order"; mark Linux x86-64 as "inherited, not yet reproduced here" until S0 is done | #10 closed with hashes and timings |
| 228 | 213 | Split ROADMAP into Now (8 weeks) / Next (2027) / Later / Research, with the person-week ranges shown | A reader can tell what is live |
| 229 | 214 | Define assurance levels (section 1.8) and put a level in every row | Table in ROADMAP |
| 230 | 216 | Bootstrap once locally (VM raised to 40 GiB, alone); publish `rattle` + hashes as a release; CI lane downloads it and runs `bazel test` on the logic and library (5 min on 12 cores, 16 GiB per `rattle/README.md:38`) | `rattle/` PRs get a real check |
| 231 | 217 | First S0 probe: `grep avx2 /proc/cpuinfo` in the amd64 container; if absent, S0 needs real x86-64 (a contributor's box, or split across free-runner jobs with cached Bazel steps) | Answer posted on #10 |
| 232 | #33 | Unblock Windows now with sparse checkout that leaves out `antt/mathlib` and the cubical overrides; decide renames by RFC later | Windows lanes build and `antt check lib` |
| 233 | 218 | RFC 0001: "second target: wasm32 or A64?" with cost, proof depth and contributor pull for each | RFC merged or declined |
| 234 | 220, 221, 222 | Rename rows: "SPIR-V (Vulkan/OpenCL)", "PTX", "StableHLO"; chips and Metal become "reached through"; mark all Research | ROADMAP diff |
| 235 | 223 | Fold #17 into #16 and #18 into #15 as checklist lines | 2 fewer tracking issues |

### 1.8 The claim that proofs carry across targets

| # | Layer | Carries to a new target? | Evidence |
|---|---|---|---|
| 236 | AnTT library and mathlib proofs | Yes, fully: no target in them | `antt/lib`, checked the same on any host |
| 237 | Program-logic proofs of Rattle code | Yes, if the crate did not pin a target | `Target.antt:3-4` "A proof has to hold on every target that its crate supports" |
| 238 | Crates pinned with `#![targets("x86_64-linux")]` | No: must be re-proved or generalized | `rattle/docs/GUIDE.md:208`; 159 such files under `compiler/backend` alone |
| 239 | Backend refinement (MIR to machine code) | No: per processor | `Processor.antt:70-97` is abstract, but 305 backend files name `x86_64` |
| 240 | Threads proof | No: built on x86-TSO | #1; README.md:142 |
| 241 | OS model and end-to-end theorem | No: per OS; Linux only has a stable syscall ABI | THREAT_MODEL.md:33; #15, #16 |
| 242 | The `rattle` executable itself | No: bootstrap is x86-64 Linux | THREAT_MODEL.md:26 |

| # | Level | Meaning | Reachable for |
|---|---|---|---|
| 243 | A3 | Bytes proved against CPU + kernel model | Linux x86-64 today; Linux ARM64, RISC-V in principle |
| 244 | A2 | Bytes proved against a CPU or VM model; OS calls are stated axioms | wasm+WASI, macOS, Windows, Android |
| 245 | A1 | Proved to MIR; backend or host runtime trusted | iOS libs, Python wheels, PTX, SPIR-V, StableHLO |
| 246 | A0 | Toolchain runs there; nothing proved about output for it | Any AnTT host |

| # | Finding | Sev | Fix |
|---|---|---|---|
| 247 | The public claim should be: "logic-level proofs carry; machine-level proofs are per target" | important | Put rows 236-246 in ROADMAP.yaml in place of line 3 |
| 248 | `site/llms.txt:5` says the compiler proves output "matches the source" | important | Source to MIR is trusted (README.md:77). Say "matches its MIR" |
| 249 | AnTT as a host is A0 but is still trust-relevant | minor | Each host adds cache-identity code (row 195); require the soundness doc per host |

## 2. What Linux and Rust have that is missing

### 2.1 Adopt now

| # | Practice | From | Why now |
|---|---|---|---|
| 250 | A gate that is actually required and green | Both (bors, 0-day) | Without it "merge what's sound" is a promise only |
| 251 | Target tier policy (Tier 1/2/3 with duties) | Rust | Turns 12 flat rows into honest promises |
| 252 | Prebuilt binaries and a one-line install | Rust (rustup) | Today "try it" costs 10-25 min of build, or hours |
| 253 | A playground or 2-minute demo | Rust | 0 stars is a first-minute problem |
| 254 | Enforced DCO, or none | Linux | Half-rules erode trust in the other rules |
| 255 | A change log of what the fork has that upstream lacks | Linux stable notes | The only reason to pick this fork over 20 others |
| 256 | Regression test per fixed bug | Both | Proof tools live on "must reject" suites |
| 257 | `Fixes:`/`Reported-by:` trailers used on real fixes | Linux | Already documented; start using |
| 258 | "This week" notes, monthly at this size | Rust (TWiR) | Shows life; cheap; indexable |
| 259 | Public triage: every outside issue answered in 48 h | Rust | The single best retention lever |
| 260 | Governance file with a path to maintainer | Both | MAINTAINERS says "contribute for a while"; define it |

### 2.2 Adopt later (with 5+ regular contributors)

| # | Practice | From | Trigger |
|---|---|---|---|
| 261 | Merge queue (bors-style, test the merge result) | Rust | Two PRs a day touching `antt/` |
| 262 | Subsystem maintainers with their own trees or review rights | Linux | First outside `R:` |
| 263 | Release trains and stable branches | Both | First tagged release that someone depends on |
| 264 | Teams and working groups | Rust | 3 people in one area |
| 265 | Crater-style ecosystem runs (re-check all examples and mathlib) | Rust | Kernel or elaborator changes become routine |
| 266 | Signed tags and a release key | Linux | First binary release (do this one at once, then) |
| 267 | Security embargo list for downstreams | Linux | A second fork or distro ships the code |
| 268 | Final-comment-period RFC stage | Rust | More than one decider |

### 2.3 Do not copy at this size

| # | Practice | Why not |
|---|---|---|
| 269 | Mailing-list patch flow | GitHub PRs are where the 45 upstream authors already are |
| 270 | A full RFC process before any RFC exists | Keep the folder; require RFCs only for trusted-base and target changes |
| 271 | 152-line MAINTAINERS with 10 "Planned" areas | Keep the 9 real areas; planned ones belong in ROADMAP |
| 272 | 35 labels on 22 issues | Keep `A-`, `E-easy`, `good first issue`, `C-tracking-issue`; add others on demand |
| 273 | 12 tracking issues opened the same day by one account | Open a tracking issue when work starts, not before |
| 274 | Foundation, trademark policy for a mark we don't own, CoC committee | No people to staff them |
| 275 | Six-week release cadence, editions, stability guarantees | Nothing is stable; say so |
| 276 | A rustbot clone | `claim.yml` is enough; don't grow it |

## 3. Execution pipeline, 8 weeks

Constraints kept: free runners only; one heavy local job at a time (rows marked H); owner's PRs merge on green, outside PRs wait for the owner. GFI = good first issue for an outsider. Effort is working time, not wall time.

### Phase 0, days 1-2: make what exists true

| # | Task (one PR or issue each) | Needs | Done when |
|---|---|---|---|
| 277 | Fix the #34/#30 split | none | #34 builds alone |
| 278 | Merge #11 (pins, Dependabot, welcome v3) | none | `welcome` starts on a PR |
| 279 | Merge #13 (first-proof tutorial) | none | Linked from README "Start here" |
| 280 | `cancel-in-progress` only for PRs | none | Row 126 check |
| 281 | Correct the "full gate" and "matches the source" claims on site, llms.txt, AGENTS.md | none | Rows 130, 248 |
| 282 | Sign-off decision and its enforcement | owner decision | Row 146 |
| 283 | Settings pass: 2FA, wiki off, secret scanning, SHA-pin rule | none | Rows 149, 154, 129 |
| 284 | Fix `antt/docs/overview.md:5` (GFI) | none | Row 178 |

| # | For | Effort | Parallel? |
|---|---|---|---|
| 285 | 277-281, 283-284 | 3 h total | All parallel; no heavy job |
| 286 | 282 | 30 min of the owner's time | Blocks nothing technical |

### Phase 1, week 1: a green, required gate

| # | Task | Needs | Done when |
|---|---|---|---|
| 287 | H: run `DEVLOOP_SERIAL=1 ./devloop.sh --landing` in the VM at 16 GiB, record time and peak RSS | 277 | Numbers on #5 |
| 288 | Fix what row 287 finds (one PR per cause) | 287 | Green run on `ubuntu-latest` |
| 289 | `ci-ok` aggregate job; make it the only required check | 278 | Row 124 |
| 290 | Make the landing gate required | 288, 3 green runs | Row 123; close #5 |
| 291 | Lanes: `actionlint`+`zizmor`, Windows-path check, docs link check | 278 | Row 125 |
| 292 | Rulesets A/B and the non-admin agent token | 289 | Rows 147, 148 |
| 293 | `trusted-base` PR job and wider path list | 289 | Rows 206, 207 |
| 294 | Gate-in-a-container for Mac users (GFI, E-medium) | 288 | Row 131 |

| # | For | Effort | Parallel? |
|---|---|---|---|
| 295 | 287 | 2-4 h wall, 30 min hands-on | Heavy: alone |
| 296 | 288 | 0.5-2 days, unknown until 287 | After 287 |
| 297 | 289, 291, 292, 293 | 1 day total | Parallel with 287 (CI-only) |

### Phase 2, weeks 1-2: something to try and something to pick up

| # | Task | Needs | Done when |
|---|---|---|---|
| 298 | Release workflow: `antt` binaries for Linux x86-64/arm64 and macOS arm64, SHA-256 and build provenance attached | 290 | `v0.1.0-open.1` on Releases |
| 299 | README top: 3-line "try it in 2 minutes" using the binary and the first-proof project | 298, 279 | A fresh Mac checks a proof in under 2 min |
| 300 | Open 15 real good first issues (list in the next table) | 290 | 15 open, unclaimed, each with repro and "done when" |
| 301 | `FORK-CHANGES.yaml` + change-notice headers + CI check | none | Rows 177, 193 |
| 302 | Upstream-PR intake rule in CONTRIBUTING | 282 | Row 182 |
| 303 | Triage upstream's open PRs and issues into a public table (which are sound, small, wanted) | 302 | Issue "Upstream backlog" with a row per PR |
| 304 | Land the first 5 upstream fixes with authors kept | 303, 290 | 5 merges with outside authors in `git shortlog` |
| 305 | Soundness regression folder and the slow-kernel lane | 290 | Rows 209, 210 |
| 306 | Site wording and trademark pass; TRADEMARKS.md | none | Rows 179, 180 |
| 307 | ROADMAP rewrite: tiers, assurance levels, Now/Next/Later, effort | none | Rows 228, 229, 234, 247 |

| # | Good first issue to open (row 300) | Area | Size |
|---|---|---|---|
| 308 | CI script: refuse paths Windows cannot check out (#33 "done when") | A-ci | E-easy |
| 309 | Count macOS-only skipped tests as ignored (row 208) | A-antt | E-easy |
| 310 | `claim.yml`: open issues only, cap, no tracking issues (row 164) | A-ci | E-easy |
| 311 | Weekly job: release claims idle 30 days | A-ci | E-easy |
| 312 | Issue forms: bug, question, soundness redirect | A-docs | E-easy |
| 313 | AnTT LSP: clamp positions past 32 bits (upstream issue #107) | A-antt | E-easy |
| 314 | AnTT LSP: definition URIs without `..` (upstream #106) | A-antt | E-easy |
| 315 | AnTT LSP: equivalent file URIs resolve the same (upstream #78) | A-antt | E-easy |
| 316 | AnTT LSP: positions at CR and CRLF (upstream PR #45) | A-antt | E-easy |
| 317 | `antt help`: exit 2 when no command is named (upstream PR #41) | A-antt | E-easy |
| 318 | Varint readers: refuse an over-long tenth byte (upstream PR #131); needs a soundness note | A-antt | E-medium |
| 319 | VS Code / Zed setup page for `antt-lsp` on a Mac | A-docs | E-easy |
| 320 | "Read an AnTT error" page: 10 common codes with fixes | A-docs | E-easy |
| 321 | Second tutorial: a proof about lists | A-docs | E-easy |
| 322 | `generate CODEOWNERS from MAINTAINERS` check (row 150) | A-ci | E-easy |

| # | For | Effort | Parallel? |
|---|---|---|---|
| 323 | 298, 299 | 1 day | Parallel with all; CI-only |
| 324 | 300 | 3 h | Parallel |
| 325 | 301, 302, 306, 307 | 1.5 days total | Parallel; docs |
| 326 | 303 | 1 day reading (45 PRs) | Parallel |
| 327 | 304 | 2 days; each waits on the CI gate | Serial on the gate |
| 328 | 305 | 1 day | Parallel |

### Phase 3, weeks 2-4: prove the base (S0) and the host story

| # | Task | Needs | Done when |
|---|---|---|---|
| 329 | Probe: AVX2 and x86-64-v3 inside the amd64 container | none | Row 231 |
| 330 | H: bootstrap `rattle` once (VM at 40 GiB, alone, overnight) | 329 says yes | `rattle/build/rattle` exists; hashes, time, peak RSS on #10 |
| 331 | If 329 says no: issue asking for one x86-64 Linux run, with an exact script and a hash to post | 329 says no | An outsider posts hashes (GFI for someone with hardware) |
| 332 | Prove and run `cat`, then a hello world; time vs Rust | 330 | #10 closed; tutorial PR open |
| 333 | Publish the toolchain as a release artifact with hashes; mark it "built by the maintainer, not reproducible yet" | 330 | Release asset + `BOOTSTRAP-HASHES.md` |
| 334 | CI lane `rattle-logic`: download toolchain, `bazel test` logic + library on a free runner | 333 | Lane green in under 60 min |
| 335 | Windows host: sparse-checkout lanes, then build fixes | 277 | `antt check lib` green on both Windows runners |
| 336 | Linux arm64 host lane required | 290 | `release build (Linux arm64)` in `ci-ok` |
| 337 | Lean lane for `x86-model` (`lake build`), if it fits 16 GiB | none | Lane green, or issue stating measured size |
| 338 | Second A0 claim made true: ROADMAP host column from CI badges | 335, 336 | Table generated from lane results |

| # | For | Effort | Parallel? |
|---|---|---|---|
| 339 | 329 | 10 min | Any time |
| 340 | 330 | 4-10 h wall (6 cores, emulated: maybe 2-3x) | Heavy: alone, nothing else on the Mac |
| 341 | 332, 333 | 1.5 days | After 330; light |
| 342 | 334 | 1-2 days of CI iteration | After 333; CI-only |
| 343 | 335 | 2-4 days, unknown depth (mimalloc, paths, `/proc`) | Parallel; CI-only; good outsider work (E-medium) |
| 344 | 336, 337 | 0.5 day each | Parallel |

### Phase 4, weeks 3-6: first new-target work that outsiders can join

| # | Task | Needs | Done when |
|---|---|---|---|
| 345 | RFC 0001: second target, wasm32 vs A64 (row 233) | 307 | Decided |
| 346 | A64 model skeleton in `arm-model/` with decode/execute for 8 instructions (#7) | 345 | Lean builds; unit tests pass |
| 347 | Co-simulation harness on `ubuntu-24.04-arm`: run each instruction on the runner's CPU and on the model | 346 | Lane compares 10^5 random states per instruction |
| 348 | One issue per A64 instruction group (20+ issues, each GFI for someone who can read the Arm manual) | 347 | Issues open with a template PR to copy |
| 349 | If wasm wins: same three steps against the official spec test suite | 345 | Lane runs spec tests on the model |
| 350 | S1 survey: list every statement that names `x86_64` and must become `target` (305 backend files, 32 semantics) | 330 | Tracking table on #1 |
| 351 | S1 first slice: one trusted statement generalized, old equals new by `refl` | 350, 334 | PR with soundness section, `rattle-logic` green |
| 352 | AnTT #32: split mutual blocks by call graph | 290 | 4 `NotYetSupported` codes gone |

| # | For | Effort | Parallel? |
|---|---|---|---|
| 353 | 345 | 2 days | Parallel with phase 3 |
| 354 | 346, 347 | 1-2 weeks | Parallel; Lean build is medium, not heavy |
| 355 | 348 | 0.5 day to open; unbounded outsider work | Fully parallel, the best fan-out in the plan |
| 356 | 350 | 2 days | Light |
| 357 | 351 | 1 week; each check needs `rattle-logic` or a local heavy run | Serial with other heavy jobs |
| 358 | 352 | 1-2 weeks | Parallel; E-medium for a type-theory outsider |

### Phase 5, weeks 5-8: visibility that is earned, and design notes

| # | Task | Needs | Done when |
|---|---|---|---|
| 359 | Browser playground: `antt` on wasm32-wasi checking the first-proof file (A0 for web) | 298 | Page on the site checks a proof client-side |
| 360 | "What this fork has that upstream lacks" page, generated from `FORK-CHANGES.yaml` | 301, 304 | On the site; linked from README line 3 |
| 361 | Monthly notes no. 1 | 304 | `site/notes/2027-01.html` |
| 362 | RFC: C ABI export and what a contract means at a foreign boundary (serves #18, #19, #26) | 332 | RFC merged or declined |
| 363 | RFC: kernel contracts for data-parallel code (serves #22, #24) | 362 | RFC open |
| 364 | Close or fold tracking issues with no live work (#17, #18; mark #22, #24 Research) | 307 | Row 235 |
| 365 | Governance file, second org owner, conduct contact | none | Rows 149, 151, 152 |
| 366 | Review of weeks 1-8 against this table; next 8-week plan as a public issue | all | Issue open |

| # | For | Effort | Parallel? |
|---|---|---|---|
| 367 | 359 | 3-5 days; depends on `mimalloc`/`libc` building for wasi | Parallel; high-pull demo |
| 368 | 360, 361, 364, 365 | 1.5 days total | Parallel |
| 369 | 362, 363 | 1 week each, mostly thinking | Parallel |

### Dependency spine

| # | Chain | Why it is the spine |
|---|---|---|
| 370 | 277 -> 287 -> 288 -> 290 | Nothing else can be trusted until the gate is green and required |
| 371 | 290 -> 298 -> 299 -> 359 | The "try it" path that turns visitors into users |
| 372 | 302 -> 303 -> 304 | The fastest source of real outside authorship |
| 373 | 329 -> 330 -> 333 -> 334 -> 351 | The only way `rattle/` work becomes reviewable |
| 374 | 345 -> 346 -> 347 -> 348 | The platform story, shaped so that outsiders can do most of it |

## 4. Top 10 next actions

| # | Action |
|---|---|
| 375 | Fix the #34/#30 split so both stop failing, and land #34 |
| 376 | Run the serial gate in the VM with `time -v`, find why CI dies with 143, get one green run |
| 377 | Stop main pushes cancelling main's gate (`antt.yml:19`) |
| 378 | Make one aggregate `ci-ok` check required, then add the landing gate to it |
| 379 | Decide sign-off (keep and obey, or drop) and make `git log` match CONTRIBUTING |
| 380 | Replace `--admin`-skips-everything with rulesets where CI can never be bypassed |
| 381 | Merge #11 and #13; open 15 real good first issues (rows 308-322) |
| 382 | Write the upstream-PR intake rule, triage the 45 PRs, land 5 with authors kept |
| 383 | Probe AVX2 in the VM, then bootstrap once and publish hashes and a toolchain artifact (#10) |
| 384 | Rewrite ROADMAP with tiers, assurance levels and honest effort; fix the site's claims and name use |

## 5. Risks

| # | Risk | Likelihood | What it looks like |
|---|---|---|---|
| 385 | Scope kills focus | high | 12 platform goals, zero shipped; outsiders read it as vapor |
| 386 | The compiler is never built here | medium | `rattle/` stays unreviewable; the fork is an AnTT fork with a Rattle label |
| 387 | Upstream opens to contributions | medium | The fork's one reason to exist goes; plan to upstream, not compete |
| 388 | Upstream ships large or re-rooted drops | medium | Each in-place edit and rename becomes a conflict; sync job dies (row 185) |
| 389 | A trademark or naming complaint | low-medium | Forced rename mid-flight; cheap if prepared (row 181) |
| 390 | A soundness regression introduced by the fork | medium | One false proof admitted, and a proof tool's fork is finished |
| 391 | Agent-volume without review depth | high | Many self-merged PRs, no second reader; quality signal drops |
| 392 | Prompt injection through outside PRs or issues to an admin agent | medium | A merge or settings change nobody approved (row 136) |
| 393 | Low-quality agent PR flood from outside | medium | Upstream already gets it (PRs #126, #132); one owner cannot triage it |
| 394 | Bus factor of one | high | Owner away two weeks = project stopped; advisories unanswered |
| 395 | Free-runner limits | medium | Gate never fits 16 GiB / 6 h; "required" is dropped again |
| 396 | Another of the ~20 forks becomes the default | medium | Network effects go elsewhere; the first fork with merged outside PRs wins |
| 397 | Rosetta cannot run the toolchain | unknown | No local path to S0; depends on outside hardware |

| # | The project fails if | Guard |
|---|---|---|
| 398 | In 8 weeks no outsider's commit is on `main` | Rows 300, 304: issues that fit an evening; upstream PRs landed with credit |
| 399 | The gate is still not required and green | Rows 370: do nothing else first |
| 400 | Public claims stay ahead of facts | Rows 130, 227, 247, 248: every claim tied to a CI lane or marked "planned" |
| 401 | The trusted base changes without a written argument | Rows 205, 206, 210 |
| 402 | The owner's time goes to process files rather than to S0 and review | Section 2.3: stop adding process until there are people to use it |

## 6. What could not be determined read-only

| # | Question | Why it matters |
|---|---|---|
| 403 | Why `pull_request_target` runs of `welcome` fail at startup | No log exists for a startup failure; row 114 |
| 404 | Whether exit 143 in the gate was OOM, disk, or a cancel | Decides if 16 GiB is enough; row 113 |
| 405 | Whether Rosetta in the Colima VM exposes AVX2 / x86-64-v3 | Decides if S0 can run locally; row 217 |
| 406 | Whether "Rattle" is a registered trademark | Sizes the naming risk; row 173 |
| 407 | Whether `x86-model` (Lean) builds within 16 GiB | Decides if it can have a free CI lane; row 337 |
| 408 | Real gate time on a free runner | No run has completed; rows 121, 165 |
| 409 | Whether the `actions/checkout` SHA in `upstream-sync.yml:22` is the tag it names | Not checked against the action's repo |
| 410 | What the ~20 active forks have merged | Not surveyed; affects risk 396 |
