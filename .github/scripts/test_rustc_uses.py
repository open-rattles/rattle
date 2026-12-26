# Copyright 2026 Open Rattle contributors
# SPDX-License-Identifier: Apache-2.0
"""Tests of rustc_uses.py. The names of the two programs are put together, so that no line here is a call."""
import contextlib
import io
import unittest
import unittest.mock

import rustc_uses as U

R, C = "rustc", "cargo"


def count(path, *lines):
    return len(U.calls(path, "\n".join(lines) + "\n"))


class Calls(unittest.TestCase):
    def test_a_call_is_found_in_each_kind_of_file(self):
        for path, line in (("stack/test.sh", f'  {R} "$' + '{flags[@]}" --test src/lib.rs'),
                           ("stack/test.sh", f"{C} build --release"),
                           ("stack/test.sh", f"{C} +nightly test"),
                           ("rattle/tests/x.sh", "$" + "{RUSTC:-" + R + "}"),
                           ("stack/test.ps1", "{ " + R + " @flags --test }"),
                           (".github/workflows/x.yml", f"        run: {R} --version"),
                           ("stack/x/test.py", f'subprocess.run(["{R}", "--edition", "2024"])'),
                           ("stack/x/test.py", f'    "{R}", "--edition", "2024",'),
                           ("stack/x/test.py", f'say("{R}", "--edition")'),
                           ("stack/x/test.py", f'subprocess.run("{C} build", shell=True)'),
                           ("stack/x/src/tests.rs", f'let c = Command::new("{R}")'),
                           ("stack/x/src/main.rt", f'let c = Command::new("{C}")'),
                           ("stack/x/Containerfile", f"RUN {C} build --release"),
                           (".github/actions/x/action.yml", f"      run: {R} -O a.rs"),
                           ("stack/x/BUILD.bazel", 'load("@rules_' + 'rust//rust:defs.bzl", "rust_binary")'),
                           ("stack/x/BUILD", '    "@rules_' + 'rust//rust:defs.bzl",'),
                           ("stack/x/defs.bzl", 'load("@rules_' + 'rust//rust:defs.bzl", "rust_library")')):
            self.assertEqual(count(path, line), 1, (path, line))

    def test_a_script_without_an_ending_is_read_by_its_first_line(self):
        self.assertEqual(count("stack/tool", "#!/usr/bin/env python3", f'run(["{R}", "-O"])'), 1)
        self.assertEqual(count("stack/tool", "#!/bin/sh", f"{R} -O a.rs"), 1)
        self.assertEqual(count("stack/LICENSE", "text", f"{R} -O a.rs"), 0)

    def test_what_starts_no_program_is_no_call(self):
        for path, line in (("stack/test.sh", f"# {R} --test builds it"),
                           ("stack/test.sh", f"true  # {R} --test builds it"),
                           ("stack/test.sh", f"{C} rattle build"),
                           ("stack/test.sh", f"stack/{C}-rattle/{C}-rattle build"),
                           ("stack/test.sh", f'say "the {R} that builds the checker"'),
                           (".github/workflows/x.yml", f"      - name: {C} test (Windows)"),
                           ("stack/x/test.py", f'job("{C} test (Windows x86-64)", 10)'),
                           ("stack/x/test.py", f'found = shutil.which("{R}")'),
                           ("stack/x/test.py", f'RESERVED = ["antt", "{C}", "rattle"]'),
                           ("stack/x/src/tests.rs", f'finding(&findings, "{R}")'),
                           ("stack/README.md", f"{R} --version")):
            self.assertEqual(count(path, line), 0, (path, line))

    def test_antt_is_exempt_and_nothing_else(self):
        for path in ("antt/build.sh", "rattle/bootstrap.sh", "rattle/bootstrap/stage1.sh"):
            self.assertEqual(count(path, f"{R} -O a.rs", f"{C} build"), 0, path)
        for path in ("antt.sh", "stack/antt/build.sh", "rattle/tests/run.sh", "tools/build.sh"):
            self.assertEqual(count(path, f"{R} -O a.rs", f"{C} build"), 2, path)
        self.assertEqual(count("tools/build.sh", f"{C} build -p antt", f"cd antt && {C} build"), 0)
        self.assertEqual(count("tools/build.sh", f"{R} -O antt.rs", f"{C} build -p antthill"), 2)


class Commit(unittest.TestCase):
    def main(self, files, waits=()):
        def git(*args, **_):
            return b"".join(b"HEAD:%s\0" % path.encode() for path in files)
        said = io.StringIO()
        with (unittest.mock.patch.object(U, "git", git), unittest.mock.patch.object(U, "BAZEL_WAITS", waits),
              unittest.mock.patch.object(U, "texts", lambda ref, paths: [(p, files[p]) for p in paths]),
              contextlib.redirect_stderr(said), contextlib.redirect_stdout(io.StringIO())):
            return U.main(), said.getvalue()

    def test_one_call_anywhere_fails_and_is_named(self):
        ended, said = self.main({"made-up/a.sh": "true\n", "made-up/b.sh": f"true\n{R} -O a.rs\n"})
        self.assertEqual(ended, 1)
        self.assertIn(f"made-up/b.sh:2: {R} -O a.rs", said)

    def test_a_commit_with_no_call_outside_antt_passes(self):
        self.assertEqual(self.main({"made-up/a.sh": f"# {R} -O a.rs\n", "antt/build.sh": f"{C} build\n"}), (0, ""))
        self.assertEqual(self.main({}), (0, ""))

    def test_a_bazel_file_loads_the_rust_rules_only_if_it_is_listed(self):
        rust, none = 'load("@rules_' + 'rust//rust:defs.bzl", "rust_library")\n', "# rules_" + "rust\n"
        self.assertEqual(self.main({"x/BUILD.bazel": rust}, ("x/BUILD.bazel",)), (0, ""))
        self.assertEqual(self.main({U.BAZEL_ANTT[0]: rust}), (0, ""))
        self.assertIn("y/BUILD.bazel:1: load(", self.main({"x/BUILD.bazel": rust, "y/BUILD.bazel": rust}, ("x/BUILD.bazel",))[1])
        self.assertIn("take it off BAZEL_WAITS", self.main({"x/BUILD.bazel": none}, ("x/BUILD.bazel",))[1])

    def test_one_git_reads_every_file_of_a_commit(self):
        files = {"made-up/a.sh": "two words  # \u00fcber\n", "made-up/empty.sh": "", "made-up/b.sh": "two\nlines"}
        said = b"".join(b"%040d blob %d\n%s\n" % (n, len(t.encode()), t.encode()) for n, t in enumerate(files.values()))
        with unittest.mock.patch.object(U, "git", return_value=said) as git:
            self.assertEqual(dict(U.texts("HEAD", list(files))), files)
        git.assert_called_once_with("cat-file", "--batch", said="".join(f"HEAD:{path}\n" for path in files).encode())


if __name__ == "__main__":
    unittest.main()
