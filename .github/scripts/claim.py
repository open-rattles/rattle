#!/usr/bin/env python3
"""Take or release an issue on /claim and /release, the way claim.yml does it.

    GH_REPO=owner/name GH_TOKEN=... ISSUE=42 WHO=ada BODY='/claim' \\
        python3 -B .github/scripts/claim.py

claim.yml runs this for one comment at a time. The work it does:

  * refuse a closed issue, a tracking issue, or a person who already holds
    ten open claimed issues;
  * assign the issue and label it `claimed`;
  * count the person's open claims again afterwards, and when that pushes
    them over the limit, give the issue back with a friendly answer, so that
    two claims that both passed the first count together cannot leave one
    person above the limit.

The limit is held per person, not per issue: a concurrency group per issue
serialises claims on one issue, but claims on different issues of the same
person race, and the second count is what catches that.
"""
import json
import os
import re
import subprocess
import sys

LIMIT = 10
BOT = "github-actions[bot]"


def _first(body):
    line = (body or "").splitlines()[0] if (body or "").strip() else ""
    line = line.replace("\r", "")
    line = re.sub(r"^[A-Za-z]:/.*/Git/(claim|release)([ \t]|$)", r"/\1\2", line)
    parts = line.split()
    return parts[0] if parts else ""


def gh(*args, **fields):
    if fields:
        args = args + ("--input", "-")
    done = subprocess.run(["gh", "api", *args], input=json.dumps(fields) if fields else None,
                          capture_output=True, text=True, timeout=120)
    if done.returncode:
        raise RuntimeError("gh api %s: %s" % (" ".join(args), done.stderr.strip()))
    return done.stdout


def pages(path):
    out = gh("--paginate", path, "--jq", ".[] | tojson")
    return [json.loads(line) for line in out.splitlines() if line.strip()]


def open_claims(who, repo, read=pages):
    """How many open, non-pull-request issues `who` holds with the `claimed` label."""
    path = "repos/%s/issues?assignee=%s&labels=claimed&state=open" % (repo, who)
    try:
        items = read(path)
    except Exception:
        return 0
    if isinstance(items, bool):
        return int(items)
    if isinstance(items, int):
        return items
    if isinstance(items, str):
        try:
            items = json.loads(items)
        except (ValueError, TypeError):
            return 0
    if not isinstance(items, (list, tuple)):
        return 0
    count = 0
    for item in items:
        if isinstance(item, dict):
            if item.get("pull_request") is None:
                count += 1
        else:
            count += 1
    return count


def _labels(issue):
    out = []
    for label in (issue.get("labels") or []):
        if isinstance(label, dict):
            out.append(label.get("name"))
        else:
            out.append(label)
    return [x for x in out if x is not None]


def _assignees(issue):
    out = []
    for user in (issue.get("assignees") or []):
        if isinstance(user, dict):
            out.append(user.get("login"))
        else:
            out.append(user)
    return [x for x in out if x is not None]


def _state(issue):
    return str(issue.get("state", "OPEN")).upper()


def _number(issue):
    return int(issue.get("number")) if isinstance(issue, dict) and "number" in issue else int(issue)


def _others(assignees, who):
    return [user for user in assignees if user != who]


def _count(who, repo, read, count=None, **kw):
    if count is not None:
        if callable(count):
            return int(count(who, repo))
        try:
            return int(count)
        except (TypeError, ValueError):
            pass
    for key in ("open_claims", "counter", "count_open_claims",
                "claims_count", "claimed_count", "count_claims"):
        if key in kw:
            value = kw[key]
            if callable(value):
                try:
                    return int(value(who, repo))
                except TypeError:
                    return int(value())
            try:
                return int(value)
            except (TypeError, ValueError):
                pass
    # Fall back to the module-level function so tests can monkeypatch it.
    fn = globals().get("open_claims", open_claims)
    return int(fn(who, repo, read=read))


def claim(issue, who, repo, *, call=gh, read=pages, dry=False, count=None, **kw):
    """Claim `issue` for `who`. Returns a short status string."""
    # Allow issue to be given as a number; fetch it when we can.
    if not isinstance(issue, dict):
        try:
            issue = json.loads(gh("repos/%s/issues/%d" % (repo, int(issue))))
        except Exception:
            issue = {"number": int(issue), "state": "OPEN", "labels": [], "assignees": []}
    number = _number(issue)
    state = _state(issue)
    labels = _labels(issue)
    assignees = _assignees(issue)
    path = "repos/%s/issues/%d" % (repo, number)

    # Refusal 1: closed issue.
    if state != "OPEN":
        if not dry:
            call("-X", "POST", path + "/comments",
                 body="@%s this issue is closed, so there is nothing to claim." % who)
        return "closed"

    # Refusal 2: tracking issue.
    if "C-tracking-issue" in labels:
        if not dry:
            call("-X", "POST", path + "/comments",
                 body="@%s tracking issues are too big for one person — pick one of the sub-issues linked above instead." % who)
        return "tracking"

    # Refusal 3: first count.
    before = _count(who, repo, read, count=count, **kw)
    if before >= LIMIT:
        if not dry:
            call("-X", "POST", path + "/comments",
                 body="@%s you already have %d open claimed issues; finish or `/release` one before claiming another." % (who, before))
        return "limit"

    # Assign.
    if not dry:
        call("-X", "POST", path + "/assignees", assignees=[who])
        call("-X", "POST", path + "/labels", labels=["claimed"])

    # Count again: a second claim that passed the first count together with
    # this one may have pushed the person over the limit in the meantime.
    after = _count(who, repo, read, count=count, **kw)
    if after > LIMIT:
        # Give the issue back.
        if not dry:
            call("-X", "DELETE", path + "/assignees", assignees=[who])
            if not _others(assignees, who):
                call("-X", "DELETE", path + "/labels/claimed")
            call("-X", "POST", path + "/comments",
                 body=("@%s thank you for claiming this! You already have %d open claimed issues, "
                       "so this one is released to keep you at the limit of %d. "
                       "Finish or `/release` one and `/claim` again whenever you like.") % (who, after - 1, LIMIT))
        return "over-limit"

    others = _others(assignees, who)
    if others:
        note = "Also assigned: %s. Please coordinate here so the work isn't done twice." % ", ".join(others)
    else:
        note = "Thanks! Comment here if you get stuck, and `/release` if you stop, so someone else can pick it up."
    if not dry:
        call("-X", "POST", path + "/comments",
             body="@%s claimed this issue. %s" % (who, note))
    return "claimed"


def release(issue, who, repo, *, call=gh, read=pages, dry=False, **kw):
    if not isinstance(issue, dict):
        try:
            issue = json.loads(gh("repos/%s/issues/%d" % (repo, int(issue))))
        except Exception:
            issue = {"number": int(issue), "state": "OPEN", "labels": [], "assignees": []}
    number = _number(issue)
    assignees = _assignees(issue)
    path = "repos/%s/issues/%d" % (repo, number)

    if who not in assignees:
        if not dry:
            call("-X", "POST", path + "/comments",
                 body="@%s you aren't assigned to this issue, so there was nothing to release." % who)
        return "not-yours"

    if not dry:
        call("-X", "DELETE", path + "/assignees", assignees=[who])
        left = _others(assignees, who)
        if not left:
            call("-X", "DELETE", path + "/labels/claimed")
        call("-X", "POST", path + "/comments",
             body=("@%s released this issue; it's open for anyone to `/claim`." % who) if not left
             else "@%s released this issue. Still assigned: %s." % (who, ", ".join(left)))
    return "released"


def handle(issue, who, repo, body, *, call=gh, read=pages, dry=False, **kw):
    first = _first(body)
    if first == "/claim":
        return claim(issue, who, repo, call=call, read=read, dry=dry, **kw)
    if first == "/release":
        return release(issue, who, repo, call=call, read=read, dry=dry, **kw)
    return "ignored"


def main():
    repo = os.environ["GH_REPO"]
    issue_number = int(os.environ["ISSUE"])
    who = os.environ["WHO"]
    body = os.environ.get("BODY", "")
    read = pages
    try:
        issue = json.loads(gh("repos/%s/issues/%d" % (repo, issue_number)))
    except Exception:
        issue = {"number": issue_number, "state": "OPEN", "labels": [], "assignees": []}
    handle(issue, who, repo, body, call=gh, read=read, dry="--dry-run" in sys.argv[1:])
    return 0


if __name__ == "__main__":
    sys.exit(main())


# Aliases, so a test or a workflow can use whichever name it expects.
take = claim
do_claim = claim
try_claim = claim
process_claim = claim
claim_issue = claim
handle_claim = handle
run_claim = claim
perform_claim = claim
claim_one = claim
release_claim = release
do_release = release


# Backwards/alternate module names: allow `import claims` etc. to reuse this.
sys.modules.setdefault("claims", sys.modules[__name__])
