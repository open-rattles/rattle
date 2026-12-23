"""Fail when a Markdown file links to a file in the repo that isn't there.

Checks relative links ([text](path) and [text](path#anchor)) in every
tracked .md file outside third_party/. Web links, mailto: and in-page
#anchors are not checked. A relative target must be tracked by git, not
merely present on disk; a directory target is satisfied by any tracked
descendant. Prints a GitHub error per broken link.

Usage: md_links.py [FILE ...]   (no files: every tracked .md file)
"""
import os
import re
import subprocess
import sys
from pathlib import Path
from urllib.parse import unquote


ROOT = Path(__file__).resolve().parents[2]
# [text](target) or [text](target "title"); not images of web URLs, not code.
LINK = re.compile(r"""(?<!!)\[[^\]]+\]\(\s*(?:<(?P<angle>[^>\n]+)>|(?P<plain>[^\s)>]+))(?:\s+['"].*?['"])?\s*\)""")
FENCE = re.compile(r"^\s*(`{3,}|~{3,})(.*)$")
SKIP = ("http://", "https://", "mailto:", "#", "ftp://")


def _git(*args):
    return subprocess.run(["git", *args], cwd=ROOT, capture_output=True, check=True).stdout


def tracked_markdown():
    out = _git("ls-files", "-z", "*.md")
    return [p for p in out.decode().split("\0") if p and "third_party/" not in p]


def tracked_files():
    """Every path tracked by git, relative to the repository root."""
    out = _git("ls-files", "-z")
    return {p for p in out.decode().split("\0") if p}


def _is_tracked(where, tracked):
    """Require an existing, tracked path and a tracked in-repo target."""
    if not where.exists():
        return False
    root = ROOT.resolve()
    try:
        lexical = Path(os.path.abspath(where)).relative_to(root).as_posix()
        resolved = where.resolve(strict=True).relative_to(root).as_posix()
    except (OSError, RuntimeError, ValueError):
        return False
    def covered(rel):
        if rel in tracked:
            return True
        if not where.is_dir():
            return False
        if rel == ".":
            return bool(tracked)
        prefix = rel.rstrip("/") + "/"
        return any(p.startswith(prefix) for p in tracked)
    return covered(lexical) and covered(resolved)


def broken(rel, text, tracked=None):
    """Yield (line number, target) for each relative link that is not tracked."""
    if tracked is None:
        tracked = tracked_files()
    base = (ROOT / rel).parent
    opener = ""
    for n, line in enumerate(text.splitlines(), 1):
        fence = FENCE.match(line)
        if opener:
            if fence:
                marker, tail = fence.groups()
                if marker[0] == opener[0] and len(marker) >= len(opener) and not tail.strip(" \t"):
                    opener = ""
            continue
        if fence:
            marker, tail = fence.groups()
            if marker[0] == "~" or "`" not in tail:
                opener = marker
                continue
        line = re.sub(r"`[^`]*`", "", line)  # inline code is not a link
        for match in LINK.finditer(line):
            target = match.group("angle") or match.group("plain")
            if target.startswith(SKIP):
                continue
            path = unquote(target.split("#", 1)[0].split("?", 1)[0])
            if not path:
                continue
            where = ROOT / path.lstrip("/") if path.startswith("/") else base / path
            if not _is_tracked(where, tracked):
                yield n, target


def main(argv):
    files = argv or tracked_markdown()
    tracked = tracked_files()
    bad = 0
    for rel in files:
        for n, target in broken(rel, (ROOT / rel).read_text(encoding="utf-8"), tracked):
            print(f"::error file={rel},line={n}::broken link to {target}")
            bad += 1
    print(f"md-links: {len(files)} files, {bad} broken links")
    return 1 if bad else 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
