"""Rebuild the site's fork comparison table from the GitHub API.

The page says Open Rattle is the most actively maintained fork of Rattle.
This script keeps that sentence honest: it ranks every fork of
anthropics/rattle by commits on its default branch that upstream lacks
(and, for another fork, that we lack too: ours need not be in that fork list),
writes the top rows between the forks markers in the page, and fails
when openrattleorg/rattle is not first, so the deploy stops instead of
publishing a false claim. It also writes our own numbers (commits ahead,
contributors, merged pull requests, stars) and the time of the build
between the stats markers. The same table and numbers go into
README.md between its forks markers, so the comparison shows on GitHub
too; run it locally and commit the README to refresh that copy.

These are the numbers the page starts with. In the browser,
site/live-stats.js replaces them with newer ones from stats.json, which
tools/site-stats writes every five minutes, and leaves them alone when
that file is missing or older than the build.

Usage: fork_table.py [PAGE]   (default site/index.html; also README.md; needs gh, GH_TOKEN)
"""
import html
import json
import subprocess
import sys
import time
from datetime import datetime, timezone
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
UPSTREAM = "anthropics/rattle"
OURS = "openrattleorg/rattle"
START, END = "<!-- forks:start -->", "<!-- forks:end -->"
STATS_START, STATS_END = "<!-- stats:start -->", "<!-- stats:end -->"
TOP = 10


def gh_pages(path, tries=3, every=True):
    """Every page of a GET (or only the first), retried when GitHub says to wait (rate limit or a 5xx)."""
    for attempt in range(tries):
        run = subprocess.run(["gh", "api", *(["--paginate", "--slurp"] if every else []), path],
                             capture_output=True, text=True)
        if run.returncode == 0:
            return json.loads(run.stdout) if every else [json.loads(run.stdout)]
        print(f"gh api {path}: {run.stderr.strip()[:300]}", file=sys.stderr)
        if attempt + 1 < tries and wait_for(run.stderr):
            continue
        raise subprocess.CalledProcessError(run.returncode, run.args, run.stdout, run.stderr)


def wait_for(err):
    """Sleep until GitHub will answer again; False when the error is not one to wait out."""
    err = err.lower()
    if "rate limit" in err:
        reset = json.loads(subprocess.run(["gh", "api", "rate_limit"], capture_output=True, text=True).stdout
                           or "{}").get("resources", {}).get("core", {}).get("reset", 0)
        delay = min(max(reset - time.time(), 0) + 5, 20 * 60) if reset else 60
    elif any(code in err for code in ("http 500", "http 502", "http 503", "http 504")):
        delay = 15
    else:
        return False
    time.sleep(delay)
    return True


def gh(path, every=True):
    pages = gh_pages(path, every=every)
    return [x for page in pages for x in page] if isinstance(pages[0], list) else pages[0]


def authors(commits):
    """Distinct people who wrote the commits: a linked account, else the email; bots left out."""
    people = set()
    for c in commits:
        user = c.get("author") or {}
        login = user.get("login")
        if user.get("type") == "Bot" or (login or "").endswith("[bot]"):
            continue
        people.add(login or c["commit"]["author"]["email"].lower())
    return people


def measure(fork, upstream_pushed, ours):
    """Commits of another fork that neither upstream nor we have, distinct authors of them and stars, or None if
    nothing new. `ours` is the set of our own commits (own_commits): a fork that merged our main would otherwise be
    credited with our commits and our contributors. Only upstream is compared with the fork, which is in its network,
    so no compare crosses from one fork network to another (none can, once ours is detached)."""
    if fork["pushed_at"] <= upstream_pushed:
        return None
    owner, branch = fork["owner"]["login"], fork["default_branch"]
    try:
        # The compare answer pages its commits: read every page, or the
        # count stops at the first hundred commits' authors.
        pages = gh_pages(f"repos/{UPSTREAM}/compare/main...{owner}:{fork['name']}:{branch}?per_page=100")
    except subprocess.CalledProcessError:
        return None
    commits = [c for page in pages for c in page["commits"] if c["sha"] not in ours]
    if not commits:
        return None
    return {"name": fork["full_name"], "ahead": len(commits),
            "contributors": len(authors(commits)), "stars": fork["stargazers_count"]}


def own_commits(repo):
    """Our commits that upstream lacks: those on our main since our repository was made, less upstream's since then.
    Listed per repository, it needs no compare across fork networks, so it works for a fork and a detached one alike."""
    since = repo["created_at"]
    mine = gh_pages(f"repos/{OURS}/commits?sha={repo['default_branch']}&since={since}&per_page=100")
    theirs = gh_pages(f"repos/{UPSTREAM}/commits?since={since}&per_page=100")
    upstream = {c["sha"] for page in theirs for c in page}
    return [c for page in mine for c in page if c["sha"] not in upstream]


def measure_ours(repo, commits):
    return {"name": OURS, "ahead": len(commits), "contributors": len(authors(commits)),
            "stars": repo["stargazers_count"]}


def rank(rows):
    return sorted(rows, key=lambda r: (-r["ahead"], -r["contributors"], -r["stars"], r["name"]))


def render(rows):
    lines = [START, "<table class=\"forks\">",
             "<thead><tr><th>#</th><th>Fork</th><th>Own commits</th>"
             "<th>Contributors</th><th>Stars</th></tr></thead>", "<tbody>"]
    for i, r in enumerate(rows, 1):
        name = html.escape(r["name"])
        mine = ' class="ours"' if r["name"] == OURS else ""
        lines.append(f"<tr{mine}><td>{i}</td><td><a href=\"https://github.com/{name}\">{name}</a></td>"
                     f"<td>{r['ahead']}</td><td>{r['contributors']}</td><td>{r['stars']}</td></tr>")
    lines += ["</tbody>", "</table>", END]
    return "\n".join(lines)


def render_stats(ours, merged, now):
    """Our own numbers and when they were read. live-stats.js finds the cells by their data- names."""
    cells = [("Commits ahead of upstream", "ahead", ours["ahead"]), ("Contributors", "contributors", ours["contributors"]),
             ("Pull requests merged", "merged_prs", merged), ("Stars", "stars", ours["stars"])]
    lines = [STATS_START, "<dl class=\"stats\">"]
    lines += [f"<div><dt>{label}</dt><dd data-stat=\"{key}\">{int(n)}</dd></div>" for label, key, n in cells]
    day = f"{now.day} {now:%B %Y}"
    lines += ["</dl>", f"<p class=\"stats-when\">Numbers from GitHub, <span data-stats-when "
              f"data-built=\"{now:%Y-%m-%dT%H:%M:%SZ}\">as of {day}</span>.</p>", STATS_END]
    return "\n".join(lines)


def short(name):
    """A fork's owner alone when it kept the name rattle: the column stays narrow."""
    owner, _, repo = name.partition("/")
    return owner if repo == "rattle" else name


def render_md(rows, ours, merged, now):
    """The README copy: our numbers against upstream, then every fork ranked, as Markdown.

    GitHub gives a README no style sheet, so the ranked table is kept narrow
    enough for a phone without scrolling sideways: short headings, the rank
    in the fork's cell, a fork named by its owner when it kept the name
    rattle, and every cell in small text.
    """
    day = f"{now.day} {now:%B %Y}"
    lines = [START, "", "| Open Rattle against upstream Rattle | Count |", "|---|---|",
             f"| Commits upstream doesn't have | {int(ours['ahead'])} |",
             f"| Contributors to those commits | {int(ours['contributors'])} |",
             f"| Pull requests merged | {int(merged)} |",
             f"| Stars | {int(ours['stars'])} |", "",
             "| <sub>Fork</sub> | <sub>Commits</sub> | <sub>People</sub> | <sub>Stars</sub> |",
             "|---|--:|--:|--:|"]
    for i, r in enumerate(rows, 1):
        name = f"[{short(r['name'])}](https://github.com/{r['name']})"
        if r["name"] == OURS:
            name = f"**{name}**"
        cells = [f"{i}. {name}", r["ahead"], r["contributors"], r["stars"]]
        lines.append("| " + " | ".join(f"<sub>{c}</sub>" for c in cells) + " |")
    lines += ["", f"<sub>A fork still named rattle is shown by its owner. Commits: the fork's own commits. "
              "People: who wrote them, bots left out. "
              f"Numbers from GitHub as of {day}; [openrattle.org](https://openrattle.org/#forks) "
              "refreshes them every five minutes.</sub>", "", END]
    return "\n".join(lines)


def splice(page, block, start=START, end=END):
    a, b = page.index(start), page.index(end) + len(end)
    return page[:a] + block + page[b:]


def problems(rows):
    if not rows or rows[0]["name"] != OURS:
        lead = rows[0]["name"] if rows else "nobody"
        return [f"{OURS} is not the most active fork ({lead} leads): fix the claim on the page"]
    return []


def main(argv):
    rel = argv[0] if argv else "site/index.html"
    up = gh(f"repos/{UPSTREAM}")
    forks = gh(f"repos/{UPSTREAM}/forks?per_page=100")
    repo = gh(f"repos/{OURS}")
    commits = own_commits(repo)
    shas = {c["sha"] for c in commits}
    others = [r for f in forks if f["full_name"] != OURS and (r := measure(f, up["pushed_at"], shas))]
    rows = rank([measure_ours(repo, commits)] + others)[:TOP]
    bad = problems(rows)
    for msg in bad:
        print(f"::error file={rel}::{msg}")
    if bad:
        return 1
    # First page only: the count is in it, and a search may be asked only 30 times a minute.
    merged = gh(f"search/issues?q=repo:{OURS}+is:pr+is:merged&per_page=1", every=False)
    if merged.get("incomplete_results") or not isinstance(merged.get("total_count"), int):
        print(f"::error file={rel}::GitHub gave no count of merged pull requests")
        return 1
    page = ROOT / rel
    text = splice(page.read_text(encoding="utf-8"), render(rows))
    now = datetime.now(timezone.utc)
    text = splice(text, render_stats(rows[0], merged["total_count"], now), STATS_START, STATS_END)
    page.write_text(text, encoding="utf-8")
    readme = ROOT / "README.md"
    md = readme.read_text(encoding="utf-8")
    if START in md:
        readme.write_text(splice(md, render_md(rows, rows[0], merged["total_count"], now)), encoding="utf-8")
    print(f"fork-table: {len(forks)} forks, top {len(rows)} written")
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
