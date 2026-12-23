"""Tests for md_links.py."""
import subprocess
import tempfile
import unittest
from pathlib import Path
from unittest import mock

import md_links as M


def bad(text, rel="ROADMAP.yaml", tracked=None):
    return [t for _, t in M.broken(rel, text, tracked)]


class Links(unittest.TestCase):
    def test_existing_files_and_anchors_pass(self):
        tracked = {"CONTRIBUTING.yaml", "rattle/docs/THREAT_MODEL.md", "README.md"}
        self.assertEqual(
            bad("[a](CONTRIBUTING.yaml) [b](rattle/docs/THREAT_MODEL.md#scope) [c](/README.md)", tracked=tracked),
            [],
        )

    def test_relative_to_the_file(self):
        tracked = {"rattle/docs/THREAT_MODEL.md"}
        self.assertEqual(bad("[t](THREAT_MODEL.md)", "rattle/docs/x.md", tracked), [])
        self.assertEqual(bad("[t](THREAT_MODEL.md)", tracked=tracked), ["THREAT_MODEL.md"])

    def test_web_mail_anchor_and_code_are_skipped(self):
        text = "[w](https://x.invalid/none.md) [m](mailto:a@b.invalid) [h](#top) `[c](nope.md)`\n```\n[f](nope.md)\n```\n"
        self.assertEqual(bad(text, tracked=set()), [])

    def test_only_a_matching_fence_closes_code(self):
        text = (
            "````markdown\n"
            "```\n[short](short.md)\n"
            "~~~\n[mixed](mixed.md)\n"
            "````python\n[info](info.md)\n"
            "`````  \n[outside](outside.md)\n"
        )
        self.assertEqual(list(M.broken("ROADMAP.yaml", text, set())), [(9, "outside.md")])

    def test_tilde_fences_and_unclosed_fences(self):
        text = "~~~~text\n~~~\n[short](short.md)\n~~~~\n[outside](outside.md)"
        self.assertEqual(bad(text, tracked=set()), ["outside.md"])
        self.assertEqual(bad("~~~text\n[inside](inside.md)", tracked=set()), [])

    def test_inline_backticks_do_not_open_a_fence(self):
        self.assertEqual(bad("```literal``` [outside](outside.md)", tracked=set()), ["outside.md"])

    def test_titles_and_angle_brackets(self):
        self.assertEqual(bad('[a](nope.md "title") [b](<gone.md>)', tracked=set()), ["nope.md", "gone.md"])

    def test_the_tree_has_no_broken_links(self):
        self.assertEqual(M.main([]), 0)


class TrackedTargets(unittest.TestCase):
    """Relative targets must be tracked, not merely present on disk."""

    def setUp(self):
        self._tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self._tmp.cleanup)
        self.root = Path(self._tmp.name).resolve()
        self._patch = mock.patch.object(M, "ROOT", self.root)
        self._patch.start()
        self.addCleanup(self._patch.stop)
        subprocess.run(["git", "init", "-q"], cwd=self.root, check=True)
        subprocess.run(["git", "config", "user.email", "t@example.invalid"], cwd=self.root, check=True)
        subprocess.run(["git", "config", "user.name", "t"], cwd=self.root, check=True)
        self.write("docs/guide.md", "# guide\n")
        self.write("docs/sub/deep.md", "# deep\n")
        self.write("docs/with space.md", "# spaced\n")
        self.write("README.md", "# readme\n")
        self.commit()

    def write(self, rel, text):
        path = self.root / rel
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text(text, encoding="utf-8")
        return path

    def commit(self):
        subprocess.run(["git", "add", "-A"], cwd=self.root, check=True)
        subprocess.run(["git", "commit", "-q", "-m", "fixture"], cwd=self.root, check=True)

    def test_tracked_file_passes(self):
        self.assertEqual(bad("[g](docs/guide.md)", tracked=M.tracked_files()), [])

    def test_untracked_file_on_disk_fails(self):
        self.write("docs/untracked.md", "# not committed\n")
        self.assertEqual(bad("[u](docs/untracked.md)", tracked=M.tracked_files()), ["docs/untracked.md"])

    def test_missing_file_fails(self):
        self.assertEqual(bad("[m](docs/missing.md)", tracked=M.tracked_files()), ["docs/missing.md"])

    def test_tracked_directory_descendant_is_evidence(self):
        self.assertEqual(bad("[d](docs/sub)", tracked=M.tracked_files()), [])
        self.assertEqual(bad("[d](docs/sub/)", tracked=M.tracked_files()), [])

    def test_untracked_directory_with_only_untracked_content_fails(self):
        self.write("scratch/notes.md", "# scratch\n")
        self.assertEqual(bad("[s](scratch)", tracked=M.tracked_files()), ["scratch"])

    def test_spaces_in_target(self):
        self.assertEqual(bad("[s](<docs/with space.md>)", tracked=M.tracked_files()), [])
        self.assertEqual(bad("[s](<docs/no space.md>)", tracked=M.tracked_files()), ["docs/no space.md"])

    def test_path_outside_repository_fails(self):
        self.assertEqual(bad("[o](../../outside.md)", tracked=M.tracked_files()), ["../../outside.md"])

    def test_anchor_and_query_are_stripped_before_lookup(self):
        self.assertEqual(bad("[g](docs/guide.md#top) [q](docs/guide.md?raw=1)", tracked=M.tracked_files()), [])
        self.assertEqual(bad("[u](docs/untracked.md#top)", tracked=M.tracked_files()), ["docs/untracked.md#top"])

    def test_main_reports_untracked_target(self):
        self.write("docs/page.md", "[u](untracked.md)\n")
        self.commit()
        self.write("docs/untracked.md", "# not committed\n")
        self.assertEqual(M.main(["docs/page.md"]), 1)

    def test_deleted_tracked_file_fails(self):
        (self.root / "docs/guide.md").unlink()
        self.assertEqual(bad("[g](docs/guide.md)", tracked=M.tracked_files()), ["docs/guide.md"])

    def test_untracked_symlink_to_tracked_file_fails(self):
        (self.root / "docs/alias.md").symlink_to("guide.md")
        self.assertEqual(bad("[a](docs/alias.md)", tracked=M.tracked_files()), ["docs/alias.md"])

    def test_tracked_symlink_to_tracked_file_passes(self):
        (self.root / "docs/alias.md").symlink_to("guide.md")
        self.commit()
        self.assertEqual(bad("[a](docs/alias.md)", tracked=M.tracked_files()), [])

    def test_tracked_symlink_to_untracked_target_fails(self):
        self.write("docs/untracked.md", "# not committed\n")
        (self.root / "docs/alias.md").symlink_to("untracked.md")
        subprocess.run(["git", "add", "docs/alias.md"], cwd=self.root, check=True)
        self.assertEqual(bad("[a](docs/alias.md)", tracked=M.tracked_files()), ["docs/alias.md"])

    def test_root_directory_is_tracked(self):
        self.assertEqual(bad("[r](/)", tracked=M.tracked_files()), [])

    def test_tracked_symlink_outside_repo_fails(self):
        with tempfile.TemporaryDirectory() as outside:
            target = Path(outside) / "outside.md"
            target.write_text("# outside\n", encoding="utf-8")
            (self.root / "docs/alias.md").symlink_to(target)
            subprocess.run(["git", "add", "docs/alias.md"], cwd=self.root, check=True)
            self.assertEqual(bad("[a](docs/alias.md)", tracked=M.tracked_files()), ["docs/alias.md"])


    def test_percent_encoded_targets(self):
        self.assertEqual(bad("[s](docs/with%20space.md#section)", tracked=M.tracked_files()), [])
        self.assertEqual(bad("[s](docs/no%20space.md)", tracked=M.tracked_files()), ["docs/no%20space.md"])
        self.write("docs/hash#q?.md", "# special\n")
        self.commit()
        self.assertEqual(bad("[s](docs/hash%23q%3F.md?raw=1#part)", tracked=M.tracked_files()), [])

    def test_encoded_traversal_and_nul_fail(self):
        self.assertEqual(bad("[x](%2e%2e/%2e%2e/outside.md)", tracked=M.tracked_files()), ["%2e%2e/%2e%2e/outside.md"])
        self.assertEqual(bad("[x](docs/a%00.md)", tracked=M.tracked_files()), ["docs/a%00.md"])

if __name__ == "__main__":
    unittest.main()
