#!/usr/bin/env python3
"""upstream-sync starts the landing gate when the synced tree needs it."""
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]


class UpstreamSync(unittest.TestCase):
    def test_it_dispatches_landing_for_antt_code(self):
        text = (ROOT / ".github/workflows/upstream-sync.yml").read_text(encoding="utf-8")
        self.assertIn("from red_runs import needs_landing", text)
        self.assertIn("git diff -z --no-renames --name-only main upstream-sync", text)
        self.assertIn("gh workflow run landing.yml --ref upstream-sync", text)


if __name__ == "__main__":
    unittest.main()
