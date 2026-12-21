#!/usr/bin/env python3
# Copyright 2026 Open Rattle contributors
# SPDX-License-Identifier: Apache-2.0
"""Keep the project YAML templates, their samples and antt's copy of them in step.

1. Write the FILES table of antt/crates/antt-cli/src/project_yaml.rs from
   docs/templates/project-yaml/*.yaml (with --check, fail if it differs).
2. Check that docs/templates/project-yaml/samples follows every template, with
   the same check_project_yaml.py a project runs on its own root.
"""
import argparse
import importlib.util
import re
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
TEMPLATES = ROOT / "docs/templates/project-yaml"
SAMPLES = TEMPLATES / "samples"
RUST = ROOT / "antt/crates/antt-cli/src/project_yaml.rs"
START = "pub const FILES: &[(&str, &str)] = &[\n"
END = "\n];\n"


def table(templates=TEMPLATES):
    """The Rust FILES table for the templates folder."""
    parts = []
    for path in sorted(templates.glob("*.yaml")):
        text = path.read_text(encoding="utf-8")
        if '"####' in text:
            raise ValueError(f"{path.name} contains \"####, which ends the raw string")
        parts.append(f'    (\n        "{path.name}",\n        r####"{text}"####,\n    ),')
    return START + "\n".join(parts) + END


def render(rust_text, templates=TEMPLATES):
    start = rust_text.index(START)
    end = rust_text.index(END, start) + len(END)
    return rust_text[:start] + table(templates) + rust_text[end:]


def checker():
    spec = importlib.util.spec_from_file_location("check_project_yaml", TEMPLATES / "check_project_yaml.py")
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


def main(argv=None):
    ap = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    ap.add_argument("--check", action="store_true", help="fail instead of writing project_yaml.rs")
    args = ap.parse_args(argv)
    errors = []
    old = RUST.read_text(encoding="utf-8")
    new = render(old)
    if new != old:
        if args.check:
            errors.append(f"{RUST.relative_to(ROOT)} is out of date; run python3 -B .github/scripts/project_yaml.py")
        else:
            RUST.write_text(new, encoding="utf-8")
            print(f"wrote {RUST.relative_to(ROOT)}")
    errors += [f"samples: {e}" for e in checker().problems(TEMPLATES, SAMPLES)]
    for e in errors:
        print(e, file=sys.stderr)
    if errors:
        return 1
    count = len(list(TEMPLATES.glob("*.yaml")))
    print(f"project-yaml: {count} templates, each with a sample that follows it, and antt's copy matches")
    return 0


if __name__ == "__main__":
    sys.exit(main())
