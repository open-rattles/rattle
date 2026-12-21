#!/usr/bin/env python3
# Copyright 2026 Open Rattle contributors
# SPDX-License-Identifier: Apache-2.0
"""Check a repository's root YAML documents against the project YAML templates.

Copy this file and the templates folder into your repository (or point
--templates at them) and run it in CI and in a pre-commit hook:

    python3 check_project_yaml.py --templates docs/templates/project-yaml --root .

It fails, with one line per problem, when:

1. a template has no file of the same name at the root (every one is mandatory);
2. a root file's `schema:` or `document:` differs from its template's;
3. a top-level key of the template is missing from the root file;
4. a row in a list named under the template's `row_shapes:` lacks one of the
   fields listed there for it;
5. a `*.yaml` or `*.md` file at the root is not listed under DOCUMENTATION.yaml's
   `body: ownership:`.

It needs only Python 3 (no YAML library): it reads the block-style subset of
YAML the templates use, and says so when a line is outside that subset.
"""
import argparse
import re
import sys
from pathlib import Path


class Unreadable(ValueError):
    pass


def _scalar(text):
    text = text.strip()
    if text in ("", "~", "null"):
        return None
    if text == "[]":
        return []
    if text == "{}":
        return {}
    if text.startswith("[") and text.endswith("]"):
        return [_scalar(p) for p in _split_flow(text[1:-1])]
    if text.startswith("{") and text.endswith("}"):
        out = {}
        for part in _split_flow(text[1:-1]):
            key, _, value = part.partition(":")
            out[_unquote(key.strip())] = _scalar(value)
        return out
    return _unquote(text)


def _unquote(text):
    if len(text) >= 2 and text[0] == text[-1] and text[0] in "\"'":
        return text[1:-1]
    return text


def _split_flow(text):
    """Split a flow list or mapping body on top-level commas."""
    parts, depth, quote, start = [], 0, None, 0
    for i, ch in enumerate(text):
        if quote:
            if ch == quote:
                quote = None
        elif ch in "\"'":
            quote = ch
        elif ch in "[{":
            depth += 1
        elif ch in "]}":
            depth -= 1
        elif ch == "," and depth == 0:
            parts.append(text[start:i])
            start = i + 1
    if text[start:].strip():
        parts.append(text[start:])
    return [p.strip() for p in parts if p.strip()]


def _strip_comment(line):
    quote = None
    for i, ch in enumerate(line):
        if quote:
            if ch == quote:
                quote = None
        elif ch in "\"'":
            quote = ch
        elif ch == "#" and (i == 0 or line[i - 1] in " \t"):
            return line[:i].rstrip()
    return line.rstrip()


KEY = re.compile(r"^([^\s:#\-\[{][^:]*?|\"[^\"]*\"|'[^']*'):(?:\s+(.*))?$")


def load(text, name="<yaml>"):
    """Parse the block-style YAML subset the templates use."""
    lines = []
    for number, raw in enumerate(text.splitlines(), 1):
        if "\t" in raw[: len(raw) - len(raw.lstrip())]:
            raise Unreadable(f"{name}:{number}: indent with spaces, not tabs")
        body = _strip_comment(raw)
        if body.strip():
            lines.append((number, len(body) - len(body.lstrip()), body.strip()))
    value, at = _block(lines, 0, 0, name)
    if at != len(lines):
        number = lines[at][0]
        raise Unreadable(f"{name}:{number}: unexpected indentation")
    return value


def _block(lines, at, indent, name):
    if at >= len(lines):
        return None, at
    if lines[at][2].startswith("- ") or lines[at][2] == "-":
        return _list(lines, at, lines[at][1], name)
    return _mapping(lines, at, lines[at][1], name)


def _folded(lines, at, indent):
    parts = []
    while at < len(lines) and lines[at][1] > indent:
        parts.append(lines[at][2])
        at += 1
    return " ".join(parts), at


def _value(lines, at, indent, rest, name):
    """The value after `key:` (rest) on a line at `indent`; returns (value, next)."""
    if rest in (">-", ">", "|", "|-"):
        return _folded(lines, at, indent)
    if rest is None or rest == "":
        if at < len(lines) and (lines[at][1] > indent or (lines[at][1] == indent and lines[at][2].startswith("- "))):
            return _block(lines, at, lines[at][1], name)
        return None, at
    value = _scalar(rest)
    # A plain scalar may continue on more deeply indented lines.
    while at < len(lines) and lines[at][1] > indent and isinstance(value, str):
        if KEY.match(lines[at][2]) or lines[at][2].startswith("- "):
            raise Unreadable(f"{name}:{lines[at][0]}: a value cannot hold a nested block; is the indentation wrong?")
        value += " " + lines[at][2]
        at += 1
    return value, at


def _mapping(lines, at, indent, name):
    out = {}
    while at < len(lines) and lines[at][1] == indent and not lines[at][2].startswith("- "):
        number, _, body = lines[at]
        match = KEY.match(body)
        if not match:
            raise Unreadable(f"{name}:{number}: expected `key: value`, got {body!r}")
        key = _unquote(match.group(1).strip())
        if key in out:
            raise Unreadable(f"{name}:{number}: duplicate key {key!r}")
        out[key], at = _value(lines, at + 1, indent, match.group(2), name)
    return out, at


def _list(lines, at, indent, name):
    out = []
    while at < len(lines) and lines[at][1] == indent and (lines[at][2].startswith("- ") or lines[at][2] == "-"):
        number, _, body = lines[at]
        rest = body[1:].strip()
        match = KEY.match(rest) if rest and rest[0] not in "[{\"'" else None
        if match:
            # A mapping item: its first key sits on the dash line.
            inner = indent + 2
            item = {}
            key = _unquote(match.group(1).strip())
            item[key], at = _value(lines, at + 1, inner, match.group(2), name)
            if at < len(lines) and lines[at][1] == inner and not lines[at][2].startswith("- "):
                more, at = _mapping(lines, at, inner, name)
                for k in more:
                    if k in item:
                        raise Unreadable(f"{name}:{number}: duplicate key {k!r}")
                item.update(more)
            out.append(item)
        elif rest:
            out.append(_scalar(rest))
            at += 1
        else:
            item, at = _block(lines, at + 1, indent + 2, name)
            out.append(item)
    return out, at


def problems(templates, root):
    """Every way the documents at `root` break the templates in `templates`."""
    out = []
    templates, root = Path(templates), Path(root)
    names = sorted(p.name for p in templates.glob("*.yaml"))
    if not names:
        return [f"{templates}: no templates found"]
    for name in names:
        try:
            template = load((templates / name).read_text(encoding="utf-8"), f"template {name}")
        except Unreadable as e:
            out.append(str(e))
            continue
        path = root / name
        if not path.is_file():
            out.append(f"{name}: missing at the root; copy it from {templates} and fill it in")
            continue
        try:
            doc = load(path.read_text(encoding="utf-8"), name)
        except Unreadable as e:
            out.append(str(e))
            continue
        if not isinstance(doc, dict):
            out.append(f"{name}: must be a mapping at the top level")
            continue
        for key in ("schema", "document"):
            if doc.get(key) != template.get(key):
                out.append(f"{name}: {key} is {doc.get(key)!r}, the template's is {template.get(key)!r}")
        for key in template:
            if key not in doc:
                out.append(f"{name}: the top-level key {key!r} is missing")
        for list_key, fields in (template.get("row_shapes") or {}).items():
            rows = doc.get(list_key)
            if rows in (None, []):
                continue
            if not isinstance(rows, list):
                out.append(f"{name}: {list_key} must be a list")
                continue
            for i, row in enumerate(rows):
                if not isinstance(row, dict):
                    out.append(f"{name}: {list_key}[{i}] must be a mapping with {', '.join(fields)}")
                    continue
                label = row.get("id") or row.get("name") or row.get("path") or i
                for field in fields:
                    if field not in row:
                        out.append(f"{name}: {list_key} row {label} has no {field!r}")
    documentation = root / "DOCUMENTATION.yaml"
    if documentation.is_file():
        try:
            listed = ((load(documentation.read_text(encoding="utf-8"), "DOCUMENTATION.yaml") or {})
                      .get("body") or {}).get("ownership") or {}
        except Unreadable:
            listed = None
        if listed is not None:
            for path in sorted(root.iterdir()):
                if path.is_file() and path.suffix in (".yaml", ".md") and path.name not in listed:
                    out.append(f"DOCUMENTATION.yaml: the root document {path.name} is not under body.ownership")
            for name in sorted(listed):
                if not (root / name).exists():
                    out.append(f"DOCUMENTATION.yaml: lists {name}, which is not at the root")
    return out


def main(argv=None):
    here = Path(__file__).resolve().parent
    ap = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    ap.add_argument("--templates", default=str(here), help="the templates folder (default: this file's folder)")
    ap.add_argument("--root", default=".", help="the repository root to check (default: .)")
    args = ap.parse_args(argv)
    found = problems(args.templates, args.root)
    for message in found:
        print(message, file=sys.stderr)
    if found:
        return 1
    print(f"project-yaml: {args.root} follows every template in {args.templates}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
