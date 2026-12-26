"""merge_queue.py and what the workflows and the merge bot do with main's merge queue."""
import os
import re
import subprocess
import tempfile
import unittest
from pathlib import Path
from unittest import mock

import automerge_bot as B
import merge_queue as M
from test_ci_queue import event, group_of, jobs, step_script, triggers, workflow_texts

HEAD, GROUP, BASE = "a" * 40, "b" * 40, "c" * 40
REF = f"{M.BRANCH}main/pr-7-{BASE}"


def entry(number=7, sha=GROUP, by_bot=True):
    return {"number": number, "sha": sha, "by_bot": by_bot}


class Answers(unittest.TestCase):
    def test_the_rule_is_read_from_mains_rules(self):
        self.assertTrue(M.is_on([{"type": "deletion"}, {"type": "merge_queue"}]))
        for rules in ([{"type": "pull_request"}], [], None):
            self.assertFalse(M.is_on(rules))

    def test_the_entries_name_their_pull_request_commit_and_who_queued_it(self):
        def answer(queue):
            return {"data": {"repository": {"mergeQueue": queue}}}
        nodes = [{"enqueuer": {"login": "github-actions"}, "headCommit": {"oid": GROUP}, "pullRequest": {"number": 7}},
                 {"enqueuer": {"login": "someone"}, "headCommit": None, "pullRequest": {"number": 8}}]
        self.assertEqual(M.entries(answer({"entries": {"nodes": nodes}})), [entry(), entry(8, None, False)])
        self.assertEqual(M.entries(answer(None)), [])

    def test_only_what_the_bot_queued_is_started_and_each_gate_once(self):
        self.assertEqual(M.unstarted(entry(), []), list(M.GATES))
        self.assertEqual(M.unstarted(entry(), [{"path": M.GATES[0] + "@refs/heads/" + REF}]), [M.GATES[1]])
        for other in (entry(by_bot=False), entry(sha=None)):
            self.assertEqual(M.unstarted(other, []), [])

    def test_a_branch_the_queue_has_rebuilt_is_not_the_entrys(self):
        refs = [{"ref": "refs/heads/" + REF, "object": {"sha": GROUP}}]
        self.assertEqual(M.branch_of(entry(), refs), REF)
        self.assertIsNone(M.branch_of(entry(sha=HEAD), refs))

    def test_the_tries_of_one_commit_are_counted(self):
        bodies = [None, "x", M.note(HEAD, 2)]
        self.assertEqual((M.tries(bodies, HEAD), M.tries(bodies, BASE)), (2, 0))


class Workflows(unittest.TestCase):
    def setUp(self):
        self.texts = {Path(gate).name: workflow_texts()[Path(gate).name] for gate in M.GATES}

    def test_both_required_checks_run_in_the_queue(self):
        for name, text in self.texts.items():
            self.assertIn("merge_group", triggers(text), name)

    def test_each_entry_has_a_group_of_its_own(self):
        """In the pull request's group a review would cancel the queue's run, and the entry would time out."""
        for name, text in self.texts.items():
            groups = {group_of(text, event(kind, f"refs/heads/{M.BRANCH}main/pr-{n}-{BASE}", pr_input=n))[0]
                      for kind in ("merge_group",) for n in ("7", "8")}
            self.assertEqual(len(groups), 2, name)
            by_hand = group_of(text, event("workflow_dispatch", "refs/heads/" + REF, pr_input="7"))[0]
            self.assertNotEqual(by_hand, group_of(text, event("pull_request", "refs/pull/7/merge", 7, "opened"))[0], name)

    def test_a_run_the_bot_started_tells_the_queue_its_verdict(self):
        for name, check in (("antt.yml", "ci-ok"), ("trusted-base.yml", "trusted-base")):
            found = jobs(self.texts[name])
            job = found["queue-status"]
            self.assertRegex(job, rf"(?m)^    needs: .*\b{check}\b")
            self.assertIn(f"STATE: ${{{{ needs.{check}.result == 'success' && 'success' || 'failure' }}}}\n", job)
            self.assertIn(f"-f context={check} ", job)
            # It alone may write a status, and it runs nothing of the repository.
            self.assertNotIn(" uses:", job)
            self.assertEqual([j for j, body in found.items() if "statuses: write" in body], ["queue-status"])
            self.assertNotIn("statuses: write", self.texts[name].split("\njobs:\n")[0])

    def read(self, ref, parents=(BASE, HEAD), event_name="merge_group", number="", sha=GROUP):
        """Run trusted-base.yml's first step with a stand-in for gh: (its exit code, its outputs)."""
        with tempfile.TemporaryDirectory() as tmp:
            stub = Path(tmp, "gh")
            stub.write_text(f"""#!/bin/sh
case "$2" in
  */commits/{GROUP}) echo {parents[1]} ;;
  */pulls/7) echo '{{"head": {{"sha": "{HEAD}"}}, "base": {{"sha": "{'0' * 40}", "ref": "main"}}}}' ;;
  */git/ref/heads/main) echo {BASE} ;;
  *) exit 1 ;;
esac
""")
            stub.chmod(0o755)
            out = Path(tmp, "out")
            out.touch()
            env = dict(os.environ, PATH=f"{tmp}:{os.environ['PATH']}", RUNNER_TEMP=tmp, GITHUB_OUTPUT=str(out),
                       GH_REPO="o/r", PR=number, SHA=sha, EVENT=event_name, REF=ref)
            code = subprocess.run(["bash", "-e", "-c", step_script("trusted-base.yml", "pr")], env=env,
                                  capture_output=True).returncode
            return code, out.read_text()

    def test_the_queue_judges_the_pull_request_its_branch_names(self):
        for kind, number in (("merge_group", ""), ("workflow_dispatch", "7")):
            self.assertEqual(self.read(REF, event_name=kind, number=number), (0, f"number=7\nbase={BASE}\n"))

    def test_an_entry_for_an_older_head_is_refused(self):
        self.assertEqual(self.read(REF, parents=(BASE, "d" * 40)), (1, ""))

    def test_a_run_on_a_branch_is_for_its_newest_commit(self):
        self.assertEqual(self.read("topic", event_name="workflow_dispatch", number="7", sha=HEAD)[0], 0)
        self.assertEqual(self.read("topic", event_name="workflow_dispatch", number="7")[0], 1)
        self.assertEqual(self.read("7/merge", event_name="pull_request", number="7")[0], 0)


class Bot(unittest.TestCase):
    """merge() when main has the queue."""

    def go(self, bodies=(), waiting=(), owed=(), refused=False):
        facts = {"head_sha": HEAD, "author_id": 1, "author_login": "someone"}
        seen = {"ran": [], "said": [], "thanked": [], "gates": [], "log": [], "read": []}

        def run(cmd, **_):
            seen["ran"].append(cmd)
            return mock.Mock(returncode=1 if refused else 0, stderr="no", stdout="")

        def gh(path, *args, data=None):
            if path.endswith("rules/branches/main"):
                return [{"type": "merge_queue"}]
            if path.endswith("pulls/5"):
                return {"head": {"sha": HEAD}}
            if data:
                seen["thanked"].append((path, data["body"]))
            return None

        def merged(found):
            found.extend(owed)
            return {}, 0
        with mock.patch.multiple(
                B, REPO="o/r", git=mock.DEFAULT, log=seen["log"].append, acting=lambda: True, gh=gh,
                base_context=lambda: {"policy": {"merges_per_run": 5}}, main_red=lambda: False, merges_today=merged,
                open_prs=lambda: [{"number": 7, "node_id": "ID"}], checklist_stale=lambda: (False, b""),
                pr_facts=lambda raw: seen["read"].append(raw["number"]) or facts,
                note_conflict=lambda number, facts: False, read_files=lambda *a: [], head_checks=lambda sha: [],
                broken_by_merge=lambda head: None, clear=lambda number: None, start_queued=mock.DEFAULT,
                bot_comments=lambda number: [{"body": b} for b in bodies],
                queue_entries=lambda: [entry(n) for n in waiting], time=mock.DEFAULT,
                gh_pages=lambda path: [{"filename": "antt/x.rs"}], dispatch_main_gates=seen["gates"].append,
                say=lambda number, text, mark=B.MARK: seen["said"].append((mark, text)),
                subprocess=mock.Mock(run=run)), \
                mock.patch.object(B.G, "is_reconcile", lambda facts: False), \
                mock.patch.object(B.G, "judge", lambda *a: ("auto", [])):
            self.assertEqual(B.merge(), 0)
        return seen

    def test_the_bot_queues_the_commit_it_judged_and_says_so(self):
        seen = self.go()
        self.assertEqual(len(seen["ran"]), 1)
        self.assertEqual(seen["ran"][0][:3], ["gh", "api", "graphql"])
        self.assertIn(f"head={HEAD}", seen["ran"][0])
        self.assertEqual(seen["said"], [(B.QUEUED_MARK, M.note(HEAD, 1))])
        self.assertEqual((seen["thanked"], seen["gates"]), ([], []))  # it is not merged yet

    def test_what_waits_in_the_queue_is_left_alone(self):
        seen = self.go(waiting=[7])
        self.assertEqual((seen["ran"], seen["read"]), ([], []))

    def test_a_commit_that_failed_in_the_queue_is_not_queued_for_ever(self):
        self.assertEqual(len(self.go(bodies=[M.note(HEAD, M.TRIES - 1)])["ran"]), 1)
        seen = self.go(bodies=[M.note(HEAD, M.TRIES)])
        self.assertEqual(seen["ran"], [])
        self.assertIn("`queue`", seen["said"][0][1])
        self.assertEqual(len(self.go(bodies=[M.note(BASE, M.TRIES)])["ran"]), 1)  # a new commit starts afresh

    def test_a_refusal_is_no_try(self):
        seen = self.go(refused=True)
        self.assertEqual(seen["said"], [])
        self.assertTrue(any("| #7 | hold | refused |" in line for line in seen["log"]))

    def test_what_the_queue_merged_is_thanked_and_starts_mains_gates(self):
        seen = self.go(waiting=[7], owed=[{"number": 5, "user": {"login": "someone"}}])
        self.assertEqual(seen["gates"], [["antt/x.rs"]])
        self.assertEqual(len(seen["thanked"]), 1)
        self.assertTrue(seen["thanked"][0][1].startswith(B.MERGED_MARK))
        self.assertIn("@someone", seen["thanked"][0][1])

    def test_a_merge_of_the_queue_is_owed_until_it_is_thanked(self):
        for bodies, count, owes in ((["x"], 0, 0), ([B.QUEUED_MARK], 1, 1), ([B.QUEUED_MARK, B.MERGED_MARK], 1, 0)):
            owed = []
            with mock.patch.multiple(B, REPO="o/r", gh=lambda path: {"items": [{"number": 5, "user": {"id": 1}}]},
                                     bot_comments=lambda number: [{"body": b} for b in bodies]):
                self.assertEqual(B.merges_today(owed)[1], count)
            self.assertEqual(len(owed), owes)

    def test_the_bot_starts_both_gates_on_the_queues_branch(self):
        ran = []

        def gh(path, *args):
            return {"workflow_runs": []} if "/runs?" in path else [{"ref": "refs/heads/" + REF, "object": {"sha": GROUP}}]
        with mock.patch.multiple(B, REPO="o/r", gh=gh, log=mock.DEFAULT, acting=lambda: True, subprocess=mock.Mock(
                run=lambda cmd, **_: ran.append(cmd) or mock.Mock(returncode=0))):
            B.start_queued([entry(), entry(8, by_bot=False)])
        self.assertEqual(ran, [["gh", "workflow", "run", "antt.yml", "--ref", REF],
                               ["gh", "workflow", "run", "trusted-base.yml", "--ref", REF, "-f", "pr=7"]])


if __name__ == "__main__":
    unittest.main()
