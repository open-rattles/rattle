#!/usr/bin/env python3
# Copyright 2026 Open Rattle contributors
# SPDX-License-Identifier: Apache-2.0
"""Land every open pull request that is ready, in one pass, and say what each of the others waits for.

    python3 -B tools/maintainer/land-queue.py --clone DIR          # what waits, and for whom
    python3 -B tools/maintainer/land-queue.py --clone DIR --land   # the same, and land what is ready

A landing used to live in the session that started it: one loop waited for one
pull request, and the ready ones behind it waited too (MISTAKES:
landing-lived-in-a-session). A pass waits for nothing. What is not ready is
named with its reason and left for the next pass, and so is a pull request that
lacks a proof: the pass starts the proof run, once for each commit.

Ready means: not a draft and not on hold, no conflict, no standing request for
changes, no open conversation, ci-ok and every check beside it green, and the
owner's account has approved exactly this commit or opened the pull request.
The pass approves nothing itself. land-pr.sh makes every landing, and it asks
all of this once more.

DIR is a clone of its own for landings, never a checkout that somebody works in.
"""
import argparse
import fcntl
import json
import os
import re
import shlex
import signal
import subprocess
import sys

REPO = "openrattleorg/rattle"
OWNER = "noler-projects"
ACTIONS = 15368  # the GitHub Actions app
LANDING = 20 * 60  # seconds one landing may take; land-pr.sh itself would wait hours for a check
PARKED = {"hold", "do-not-merge", "blocked"}
QUESTION = """query($owner: String!, $name: String!, $after: String) {
  repository(owner: $owner, name: $name) { pullRequests(states: OPEN, first: 25, after: $after) {
    pageInfo { hasNextPage endCursor }
    nodes { number title isDraft mergeable headRefOid reviewDecision body
      author { login } labels(first: 20) { nodes { name } }
      reviews(last: 60, states: APPROVED) { nodes { author { login } commit { oid } } }
      reviewThreads(first: 100) { pageInfo { hasNextPage }
        nodes { isResolved comments(first: 1) { nodes { author { login } } } } } } } } }"""
START = re.compile(r"gh workflow run prove-crates\.yml -R " + re.escape(REPO)
                   + r' -f commit=[0-9a-f]{40} -f crates="(?P<crates>[\w/ ,.-]+)"( --ref prove-[0-9a-f]{9})?')
BRANCH = re.compile(r"gh api repos/" + re.escape(REPO)
                    + r"/git/refs -f ref=refs/heads/prove-[0-9a-f]{9} -f sha=[0-9a-f]{40}")


def crates_of(text):
    return [crate for crate in re.split(r"[ ,]+", text) if crate]


def gh(*args):
    out = subprocess.run(["gh", *args], capture_output=True, text=True, timeout=120)
    if out.returncode:
        raise OSError(out.stderr.strip())
    return out.stdout


def open_pulls(ask=gh):
    """Every open pull request, each read once, oldest first."""
    found, after = [], None
    owner, name = REPO.split("/")
    while True:
        more = ["-f", f"after={after}"] if after else []
        page = json.loads(ask("api", "graphql", "-f", f"query={QUESTION}", "-f", f"owner={owner}",
                              "-f", f"name={name}", *more))["data"]["repository"]["pullRequests"]
        found += page["nodes"]
        if not page["pageInfo"]["hasNextPage"]:
            return sorted(found, key=lambda pull: pull["number"])
        after = page["pageInfo"]["endCursor"]


def login(node):
    return (node.get("author") or {}).get("login", "ghost")


def waits_for_a_person(pull):
    """What only a person can settle, or None."""
    if pull["isDraft"]:
        return "parked: a draft"
    held = PARKED & {label["name"].lower() for label in pull["labels"]["nodes"]}
    if held:
        return f"parked: labelled {', '.join(sorted(held))}"
    if pull["mergeable"] == "CONFLICTING":
        return "conflict: main has to be merged in"
    if pull["reviewDecision"] == "CHANGES_REQUESTED":
        return "person: a request for changes stands"
    head = pull["headRefOid"]
    if login(pull) != OWNER and not any(login(review) == OWNER and (review["commit"] or {}).get("oid") == head
                                        for review in pull["reviews"]["nodes"]):
        return "person: nobody has approved this commit for the owner"
    threads = pull["reviewThreads"]
    asking = [login((thread["comments"]["nodes"] or [{}])[0]) for thread in threads["nodes"] if not thread["isResolved"]]
    if asking:
        return f"person: {len(asking)} open conversation(s), by {', '.join(sorted(set(asking)))}"
    if threads["pageInfo"]["hasNextPage"]:
        return "person: more conversations than one reading shows"
    return None


def waits_for_ci(runs):
    """What the checks of a commit still lack, or None. The newest check of a name counts.

    trusted-base is left to land-pr.sh: it can be red until the owner's approval is on the commit.
    """
    newest = {}
    for run in sorted(runs, key=lambda run: run["id"]):
        if run["app"]["id"] == ACTIONS and run["name"] != "trusted-base":
            newest[run["name"]] = run
    red = sorted(name for name, run in newest.items() if run["conclusion"] in ("failure", "timed_out", "cancelled"))
    if red:
        return f"ci: red: {', '.join(red[:3])}" + (f" and {len(red) - 3} more" if len(red) > 3 else "")
    going = [name for name, run in newest.items() if run["status"] != "completed"]
    if going:
        return f"ci: {len(going)} check(s) not ended"
    if "ci-ok" not in newest or newest["ci-ok"]["conclusion"] != "success":
        return "ci: ci-ok has not run"
    return None


def checks(head, ask=gh):
    pages = json.loads(ask("api", "--paginate", "--slurp", f"repos/{REPO}/commits/{head}/check-runs?per_page=100"))
    return [run for page in pages for run in page["check_runs"]]


class Clone:
    """The landing clone: the only place that merges."""

    def __init__(self, folder, ask=gh):
        self.folder, self.ask = folder, ask

    def run(self, *command, limit=None, **env):
        """The command's end and all it said. After `limit` seconds it is stopped with everything it started."""
        with subprocess.Popen(command, cwd=self.folder, text=True, stdout=subprocess.PIPE, stderr=subprocess.STDOUT,
                              env={**os.environ, **env}, start_new_session=limit is not None) as going:
            try:
                said, _ = going.communicate(timeout=limit)
            except subprocess.TimeoutExpired:
                os.killpg(going.pid, signal.SIGKILL)
                raise
        return subprocess.CompletedProcess(command, going.returncode, said)

    def fresh(self):
        """main as it is now, with nothing left of a landing that was stopped. The caller holds the lock."""
        self.run("git", "merge", "--abort")
        for command in (("git", "fetch", "-q", "origin", "main"), ("git", "switch", "-q", "main"),
                        ("git", "merge", "-q", "--ff-only", "origin/main")):
            done = self.run(*command)
            if done.returncode:
                raise OSError(done.stdout.strip())
        for branch in self.run("git", "for-each-ref", "--format=%(refname:short)", "refs/heads/land-*").stdout.split():
            self.run("git", "branch", "-qD", branch)

    def proofs(self, pull, start=False):
        """What the change's proofs still lack, or None. With `start`, a run that nobody has started for this commit starts."""
        number, head = pull["number"], pull["headRefOid"]
        # Never under refs/remotes/origin: a fork's commit would then look like one on a branch of
        # this repository, and landing_proofs.py would leave out the branch that its run needs.
        fetched = self.run("git", "fetch", "-q", "origin", f"+refs/pull/{number}/head:refs/pull/{number}/head")
        if fetched.returncode:
            return "proofs: the commit could not be fetched"
        done = self.run("python3", "-B", ".github/scripts/landing_proofs.py", REPO, "main", "origin/main", head,
                        PR_BODY=pull["body"] or "")
        if done.returncode == 0:
            return None
        lines = [line.strip() for line in done.stdout.replace("%0A", "\n").splitlines()]
        starts = [line for line in lines if START.fullmatch(line)]
        if not starts:
            return f"proofs: {(lines or ['no answer'])[0][:200]}"
        known = json.loads(self.ask("run", "list", "-R", REPO, "--workflow", "prove-crates.yml", "-L", "200",
                                    "--json", "displayTitle,conclusion"))
        newest = {}  # crate: how its newest proof run at this commit ended; "" while it goes on
        for run in known:
            title = run["displayTitle"]
            if title.startswith("prove ") and title.endswith(f" at {head}"):
                for crate in crates_of(title[len("prove "):-len(f" at {head}")]):
                    newest.setdefault(crate, run["conclusion"] or "")
        wanted, met = [], set()
        for line in starts:
            ends = [newest.get(crate) for crate in crates_of(START.fullmatch(line)["crates"])]
            if None in ends:
                wanted.append(line)
            else:
                met.update("going" if end == "" else "passed" if end == "success" else "failed" for end in ends)
        if wanted and not start:
            return f"proofs: {len(wanted)} proof run(s) to start"
        for line in (*(line for line in lines if wanted and BRANCH.fullmatch(line)), *wanted):
            try:
                self.ask(*shlex.split(line)[1:])
            except OSError as error:
                # The branch is there when an earlier pass made it and could not start the run after it.
                if not (BRANCH.fullmatch(line) and "already exists" in str(error)):
                    raise
        if wanted:
            return f"proofs: started {len(wanted)} proof run(s)"
        for end, said in (("failed", "a proof run failed; read it"), ("going", "a proof run is going")):
            if end in met:
                return f"proofs: {said}"
        return "proofs: the runs passed and still do not count; read them"

    def land(self, pull):
        """One landing, by land-pr.sh alone. None when it merged. One that still waits is left for the next pass."""
        self.fresh()
        done = self.run("bash", "tools/maintainer/land-pr.sh", str(pull["number"]), "--reviewed", pull["headRefOid"],
                            limit=LANDING)
        if done.returncode == 0:
            return None
        return "not landed: " + (done.stdout.strip().splitlines() or ["no output"])[-1][:300]


def one_pass(pulls, clone, checks=checks, land=False):
    """[(number, title, what came of it)]. No pull request keeps the next one waiting."""
    rows = []
    for pull in pulls:
        try:
            state = waits_for_a_person(pull) or waits_for_ci(checks(pull["headRefOid"]))
            if state is None:
                state = clone.proofs(pull, start=land) or ((clone.land(pull) or "LANDED") if land else "ready")
        except subprocess.TimeoutExpired:
            state = "ci: a check took too long; the next pass goes on"
        except (OSError, ValueError, KeyError, subprocess.SubprocessError) as error:
            state = f"unread: {error}"
        rows.append((pull["number"], pull["title"], state))
        print(f"#{pull['number']}  {state}  ({pull['title'][:60]})", flush=True)
    return rows


def main(argv):
    ask = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    ask.add_argument("--clone", required=True, help="a clone of its own for landings")
    ask.add_argument("--land", action="store_true", help="land what is ready; without it, only say what waits")
    ask.add_argument("numbers", nargs="*", type=int, help="only these pull requests")
    args = ask.parse_args(argv)
    folder = os.path.abspath(args.clone)
    with open(folder + ".lock", "w") as lock:
        try:
            if args.land:
                fcntl.flock(lock, fcntl.LOCK_EX | fcntl.LOCK_NB)
        except BlockingIOError:
            print("land-queue: another landing has the clone; the next pass goes on")
            return 0
        clone = Clone(folder)
        if args.land:
            clone.fresh()
        pulls = [pull for pull in open_pulls() if not args.numbers or pull["number"] in args.numbers]
        one_pass(pulls, clone, land=args.land)
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
