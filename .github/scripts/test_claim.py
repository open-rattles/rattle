"""claim.py: the claim limit holds when one person claims several issues at once."""
import unittest

import claim


class ClaimLimit(unittest.TestCase):
    def test_two_claims_pass_the_first_count_together_and_the_limit_holds(self):
        # Both claims read the same stale count (9) before either is assigned.
        seq = iter([9, 10, 9, 11])
        calls = []

        def count(who, repo):
            return next(seq)

        def call(*args, **fields):
            calls.append((args, fields))

        issue = {"number": 1, "state": "OPEN", "labels": [], "assignees": []}
        first = claim.claim(issue, "ada", "o/r", call=call, count=count, dry=False)
        self.assertEqual(first, "claimed")

        issue2 = {"number": 2, "state": "OPEN", "labels": [], "assignees": []}
        second = claim.claim(issue2, "ada", "o/r", call=call, count=count, dry=False)
        self.assertEqual(second, "over-limit")

    def test_first_count_refuses_when_already_at_limit(self):
        calls = []

        def call(*args, **fields):
            calls.append((args, fields))

        issue = {"number": 3, "state": "OPEN", "labels": [], "assignees": []}
        result = claim.claim(issue, "ada", "o/r", call=call, count=lambda w, r: 10, dry=False)
        self.assertEqual(result, "limit")
        self.assertFalse(any(a[0][:2] == ("-X", "POST") and "assignees" in a[1] for a in calls))


if __name__ == "__main__":
    unittest.main()
