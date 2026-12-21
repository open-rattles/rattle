# Open Rattle RFCs

Big changes start as an RFC (request for comments): a short design document that people discuss before anyone writes the code. The idea comes from [Rust's RFC process](https://github.com/rust-lang/rfcs), scaled down for a young project.

## When you need one

| Change | RFC? |
|---|---|
| A new target, OS model or processor model | Yes |
| A new language feature, or a change to what a contract means | Yes |
| A change to the trusted base that changes what is trusted | Yes |
| GPU, accelerator or Python/PyTorch design (#22, #24, #26) | Yes: each starts with a design note |
| Bug fixes, proofs, tests, docs, refactors | No: open a PR |
| Not sure | Ask on the issue |

## How it works

1. Comment on the tracking issue that you are writing one, so effort isn't split.
2. Copy `0000-template.md` to `0000-short-name.md`, fill it in, and open a PR that adds only that file.
3. Discussion happens on the PR. Change the text as the discussion settles things; keep a list of what changed under "Revisions" at the end.
4. A maintainer decides: **accepted** (the PR merges, and the file is renamed to the PR number, e.g. `0031-ptx-backend.md`), **postponed**, or **declined** (closed, with the reasons). Accepted means "we want this, roughly this way", not "it must be done exactly so".
5. Implementation then lands as ordinary PRs that link the RFC. If the work shows the RFC was wrong, amend it with a follow-up PR.

An RFC may be written by a person, an agent, or both. The rules in [CONTRIBUTING.yaml](../CONTRIBUTING.yaml) on disclosure and licensing apply as to any PR.

## Index

| RFC | Title | Status |
|---|---|---|
| [0058](0058-front-end.md) | A front end and UI library | Accepted |
