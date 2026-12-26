"""The shortcuts of stack/controls.py: what stack/test.sh rebuilds for one control.

A control plants one bug, and the test run that must catch it rebuilds only the
crates the bug can reach. These tests pin that choice down with a stand-in for
rustc that only writes down what it was asked to build.
"""
import importlib.util
import os
import re
import shutil
import stat
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

STACK = Path(__file__).resolve().parents[2] / "stack"
FAKE_RUSTC = """#!/bin/sh
# Writes down "KIND crate_name" and an output file that does nothing.
kind=bin; name=; out=
while [ $# -gt 0 ]; do
  case $1 in
    --test) kind=test ;;
    --crate-type) shift; [ "$1" = rlib ] && kind=rlib ;;
    --crate-name) shift; name=$1 ;;
    -o) shift; out=$1 ;;
  esac
  shift
done
echo "$kind $name" >> "$BUILT"
printf '#!/bin/sh\\nexit 0\\n' > "$out"
chmod +x "$out"
"""

FAKE_RATTLE = """#!/bin/sh
# Writes down "STEP crate_name" (with " tests" for a build of the tests), and each output file, empty.
step=$1; shift; name=; tests=; program=
while [ $# -gt 0 ]; do
  case $1 in
    --tests) tests=" tests" ;;
    --crate-name) shift; name=$1 ;;
    --output) shift; : > "$1"; program=$1 ;;
    --codegen-output|--export-output) shift; : > "$1" ;;
  esac
  shift
done
echo "$step $name$tests" >> "$BUILT"
# (a program of tests that is never started, unless LIST names tests)
[ "$step" != link ] || chmod +x "$program"
# With tests to run: their list, and the program that is asked for one of them by its number.
[ "$step" != test-list ] || printf "%s" "$LIST" > "$program"
[ "$step" != link ] || printf "%s" "$PROGRAM" > "$program"
"""


def rattle_sh_runs_here():
    """rattle.sh needs bash 4 and the realpath of GNU."""
    bash = shutil.which("bash")
    said = subprocess.run([bash, "--version"], capture_output=True, text=True).stdout if bash else ""
    version = re.search(r"version (\d+)\.", said)
    return (bool(version) and int(version[1]) >= 4
            and subprocess.run(["realpath", "-m", "/x/y"], capture_output=True).returncode == 0)


def load_controls():
    spec = importlib.util.spec_from_file_location("stack_controls", STACK / "controls.py")
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


def crate_graph():
    """{folder: (crate name, [dependency crate names])}, as test.sh lists them."""
    text = (STACK / "test.sh").read_text()
    return {folder: (name, [d for d in deps.split(",") if d])
            for folder, name, deps in re.findall(r'^  "([^:"]+):([^:"]+):([^"]*)"$', text, re.M)}


def reach(graph, folder):
    """The folders whose code a crate is built from: itself and its dependencies."""
    by_name = {name: f for f, (name, _) in graph.items()}
    seen, todo = set(), [folder]
    while todo:
        f = todo.pop()
        if f not in seen:
            seen.add(f)
            todo += [by_name[d] for d in graph[f][1]]
    return seen


CONTROLS_PER_PART = 300


class EveryControlIsReachable(unittest.TestCase):
    def test_each_control_changes_a_crate_that_its_test_is_built_from(self):
        graph = crate_graph()
        for crate, path, *_ in load_controls().CONTROLS:
            self.assertIn(crate, graph, f"{path}: {crate} is not a crate of test.sh")
            self.assertIn(path.split("/")[0], reach(graph, crate),
                          f"{path} changes code that the tests of {crate} are not built from")


@unittest.skipIf(sys.platform == "win32", "test.sh runs in bash with symbolic links")
class WhatTestShBuilds(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self.tmp.cleanup)
        root = Path(self.tmp.name)
        (root / "bin").mkdir()
        rustc = root / "bin" / "rustc"
        rustc.write_text(FAKE_RUSTC)
        rustc.chmod(rustc.stat().st_mode | stat.S_IEXEC)
        # Only the scripts: they do not look at the sources, the stand-in does not either.
        (root / "stack").mkdir()
        for name in ("test.sh", "reach.sh"):
            (root / "stack" / name).write_bytes((STACK / name).read_bytes())
        self.root = root
        self.log = root / "built"

    def run_test_sh(self, *args, out="out", **env):
        self.log.write_text("")
        result = subprocess.run(
            ["bash", str(self.root / "stack" / "test.sh"), *args], capture_output=True, text=True,
            env=dict(os.environ, PATH=f"{self.root / 'bin'}{os.pathsep}{os.environ['PATH']}",
                     BUILT=str(self.log), STACK_OUT=str(self.root / out), **env))
        built = [tuple(line.split()) for line in self.log.read_text().splitlines()]
        return result, built

    def clean_build(self):
        result, built = self.run_test_sh(out="clean", STACK_BUILD_ONLY="1")
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual({kind for kind, _ in built}, {"rlib"}, "a clean build runs no tests")
        return {name for _, name in built}

    def test_only_the_named_crates_and_what_they_use_are_built(self):
        result, built = self.run_test_sh("ui-state", "http")
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(built, [("rlib", "ui"), ("rlib", "ui_state"), ("test", "ui_state"),
                                 ("rlib", "http"), ("test", "http")])

    def test_only_the_rest_is_built_and_no_crate_when_there_is_none(self):
        # A stand-in for rattle.sh that prints its answer: of the crates it is asked about, the UI's.
        script = self.root / "stack" / "rattle.sh"
        script.write_text('[ "$*" != "--rest json" ] || exit 0\n[ "$*" != "--rest jsn" ] || exit 2\necho ui-state\n')
        for asked, wanted in (((), [("rlib", "ui"), ("rlib", "ui_state"), ("test", "ui_state")]), (("json",), [])):
            result, built = self.run_test_sh("--rest", *asked)
            self.assertEqual((result.returncode, built), (0, wanted), result.stderr)
        script.write_text("exit 2\n")
        result, built = self.run_test_sh("--rest")
        self.assertNotEqual(result.returncode, 0, "no answer is not the answer that nothing is left")

    def test_all_crates_are_built_and_tested_without_names(self):
        result, built = self.run_test_sh()
        self.assertEqual(result.returncode, 0, result.stderr)
        graph = crate_graph()
        self.assertEqual({n for k, n in built if k == "rlib"}, {name for name, _ in graph.values()})
        self.assertEqual({n for k, n in built if k == "test"}, {name for name, _ in graph.values()})

    def test_only_the_changed_crate_and_what_uses_it_are_rebuilt(self):
        self.clean_build()
        # session uses crypto and server, and server uses http: a change in http
        # reaches session through server, and crypto is taken from the clean build.
        result, built = self.run_test_sh("session", STACK_REUSE=str(self.root / "clean"), STACK_DIRTY="http")
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(built, [("rlib", "http"), ("rlib", "server"), ("rlib", "session"), ("test", "session")])
        self.assertTrue((self.root / "out" / "libcrypto.rlib").is_symlink())
        self.assertFalse((self.root / "out" / "libhttp.rlib").is_symlink())

    def test_a_second_change_in_the_same_folder_leaves_the_clean_build_as_it_was(self):
        # The first run links crypto to the clean build, and the second rebuilds it: not through that link.
        self.clean_build()
        clean = self.root / "clean"
        for library in clean.glob("*.rlib"):
            library.write_text("clean")
        self.run_test_sh("session", STACK_REUSE=str(clean), STACK_DIRTY="http")
        self.assertTrue((self.root / "out" / "libcrypto.rlib").is_symlink())
        result, built = self.run_test_sh("crypto", STACK_REUSE=str(clean), STACK_DIRTY="crypto")
        self.assertEqual(built, [("rlib", "crypto"), ("test", "crypto")], result.stderr)
        self.assertFalse((self.root / "out" / "libcrypto.rlib").is_symlink())
        self.assertEqual([path.name for path in clean.glob("*.rlib") if path.read_text() != "clean"], [])

    def test_a_named_crate_that_the_change_cannot_reach_is_an_error_not_a_pass(self):
        self.clean_build()
        result, built = self.run_test_sh("server", STACK_REUSE=str(self.root / "clean"), STACK_DIRTY="json")
        self.assertEqual(result.returncode, 2)
        self.assertIn("does not reach server", result.stderr)
        self.assertNotIn(("test", "server"), built)

    def test_a_reuse_without_a_changed_folder_is_an_error_for_the_named_crate(self):
        self.clean_build()
        result, built = self.run_test_sh("http", STACK_REUSE=str(self.root / "clean"))
        self.assertEqual(result.returncode, 2)
        self.assertNotIn(("test", "http"), built)


@unittest.skipUnless(rattle_sh_runs_here(), "rattle.sh needs bash 4 and the realpath of GNU")
class WhatRattleShBuilds(unittest.TestCase):
    """What rattle.sh builds with a clean build to take from: the same choice as test.sh makes."""

    @classmethod
    def setUpClass(cls):
        tmp = tempfile.TemporaryDirectory()
        cls.addClassCleanup(tmp.cleanup)
        root = Path(tmp.name)
        (root / "package" / "std").mkdir(parents=True)
        (root / "package" / "std" / "std.rti").write_text("")
        rattle = root / "package" / "rattle"
        rattle.write_text(FAKE_RATTLE)
        rattle.chmod(rattle.stat().st_mode | stat.S_IEXEC)
        # Only the scripts and the harness: the stand-in does not look at the sources.
        (root / "stack").mkdir()
        for name in ("test.sh", "reach.sh", "rattle.sh"):
            (root / "stack" / name).write_bytes((STACK / name).read_bytes())
        harness = root / "rattle" / "bazel" / "harness"
        harness.mkdir(parents=True)
        for name in ("plain.rt", "protocol.rt"):
            (harness / name).write_text("")
        cls.root = root
        # One clean build for every test: no test changes it.
        cls.clean = root / "clean"
        cls.clean_run = cls.run_rattle_sh(out=cls.clean, STACK_BUILD_ONLY="1")

    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.out = Path(tmp.name) / "out"

    @classmethod
    def run_rattle_sh(cls, *args, out, **env):
        """The run, what the stand-in was asked for as [(step, crate)], and the crates whose library it built."""
        log = cls.root / "built"
        log.write_text("")
        result = subprocess.run(
            ["bash", str(cls.root / "stack" / "rattle.sh"), str(cls.root / "package"), *args],
            capture_output=True, text=True, env=dict(os.environ, BUILT=str(log), STACK_OUT=str(out), **env))
        asked = [tuple(line.split(" ", 1)) for line in log.read_text().splitlines()]
        return result, asked, [name for step, name in asked if step == "object" and " " not in name
                               and not name.endswith(("_tests", "_main"))]

    def rest(self, *crates, sources=None):
        """What `rattle.sh --rest` prints, with one line in each list, and with these files of the crates."""
        with tempfile.TemporaryDirectory() as tmp:
            stack = Path(tmp) / "stack"
            stack.mkdir()
            for folder in crate_graph():
                (stack / folder / "src").mkdir(parents=True)
            for name, text in (sources or {}).items():
                (stack / name).write_text(text)
            shutil.copy(STACK / "test.sh", stack)
            script = (STACK / "rattle.sh").read_text()
            for name, line in (("LIBRARY", "lsp|x"), ("TESTS_DO_NOT_BUILD", "https|x"), ("PROGRAM", "gpu|x"),
                               ("TEST_FAILS", "ui_state::tests::a|it says json::tests")):
                script, found = re.subn(rf"^(KNOWN_{name}=\()\n.*?^\)$", lambda m: f'{m[1]}\n  "{line}"\n)', script, flags=re.M | re.S)
                self.assertEqual(found, 1, name)
            (stack / "rattle.sh").write_text(script)
            result = subprocess.run(["bash", str(stack / "rattle.sh"), "--rest", *crates], capture_output=True, text=True)
            return result.returncode, result.stdout.split()

    def test_rustc_is_left_the_crates_with_something_that_rattle_cannot_test(self):
        self.assertEqual(self.rest(), (0, ["ui-state", "https", "lsp", "gpu"]))
        unwinds = {"rpc/src/tests.rs": '#[cfg(panic = "unwind")]\nmod tests {}\n', "json/src/lib.rs": "fn panic() {}\n"}
        self.assertEqual(self.rest("json", "rpc", "ui-state", sources=unwinds), (0, ["ui-state", "rpc"]))
        self.assertEqual(self.rest("json"), (0, []))
        self.assertEqual(self.rest("jsn"), (2, []), "a misspelled crate is not one with nothing to test")

    def test_the_workflow_leaves_rustc_that_rest_alone(self):
        workflow = (STACK.parent / ".github" / "workflows" / "antt.yml").read_text()
        self.assertEqual(re.findall(r"^ *(stack/test\.sh\b.*)$", workflow, re.M), ["stack/test.sh --rest $CRATES"])

    def test_a_test_that_came_to_no_verdict_catches_no_bug(self):
        module = load_controls()
        program = "#!/bin/sh\ncase $1 in 1) exit 132 ;; 2) exec sleep 20 ;; 3) exit 133 ;; esac\n"
        for ids, why, caught in (("1", "panicked", [("", "t1")]), ("12", "timed out", []), ("13", "ran out of room", [])):
            listed = "".join(f"{i} http::tests::t{i} passes\n" for i in ids)
            result, _, _ = self.run_rattle_sh("http", out=self.out, LIST=listed, PROGRAM=program, STACK_TEST_TIMEOUT="1")
            self.assertIn(f"ERROR: http::tests::t{ids[-1]} fails and is not listed: {why} (see ", result.stdout)
            self.assertEqual(module.failures(module.in_words_of_test_sh(result.stdout), ["t1"]), caught, ids)

    def test_a_test_runs_in_the_process_group_of_its_run(self):
        # controls.py counts the memory of that group and stops it as one.
        program = '#!/bin/sh\nps -o pgid= -p $$ > "$BUILT.group"; exit 50\n'
        self.run_rattle_sh("http", out=self.out, LIST="1 http::tests::t1 passes\n", PROGRAM=program)
        self.assertEqual(int((self.root / "built.group").read_text()), os.getpgrp())

    def from_the_clean_build(self, *args, clean=None, **env):
        return self.run_rattle_sh(*args, out=self.out, STACK_REUSE=str(clean or self.clean), **env)

    def test_without_a_clean_build_every_library_is_built_and_the_named_crate_is_tested(self):
        result, asked, libraries = self.run_rattle_sh("http", out=self.out)
        self.assertEqual(set(libraries), {name for name, _ in crate_graph().values()})
        self.assertIn(("object", "http tests"), asked)
        self.assertIn(("link", "http_tests"), asked)
        self.assertNotIn(("object", "server tests"), asked)

    def test_the_one_crate_that_changed_is_built_once_with_its_tests_and_without_its_program(self):
        source = self.root / "stack" / "docs" / "src"
        source.mkdir(parents=True)
        self.addCleanup(shutil.rmtree, source.parent)
        (source / "main.rs").write_text("")
        _, asked, libraries = self.from_the_clean_build("docs", STACK_DIRTY="docs")
        self.assertEqual(libraries, [])
        self.assertIn(("object", "docs tests"), asked)
        self.assertEqual([crate for step, crate in asked if step == "link"], ["docs_tests"])
        # The program is still built where it is not one planted change that is judged.
        _, asked, libraries = self.run_rattle_sh("docs", out=self.out)
        self.assertIn("docs", libraries)
        self.assertIn(("link", "docs_main"), asked)

    def test_the_tests_of_a_crate_run_side_by_side_and_are_told_in_order(self):
        # Each waits until the other has started: one after the other, neither would ever end well.
        program = ('#!/bin/sh\n: > "$BUILT.$1"; other=$((3 - $1)); n=0\n'
                   'while [ ! -e "$BUILT.$other" ]; do n=$((n + 1)); [ $n -lt 100 ] || exit 51; sleep 0.1; done\n'
                   '[ $1 = 2 ] || sleep 0.5\nexit 50\n')
        listed = "1 http::tests::t1 passes\n2 http::tests::t2 passes\n3 http::tests::t3 ignored\n"
        self.run_rattle_sh("http", out=self.out, LIST=listed, PROGRAM=program)
        self.assertEqual((self.out / "log" / "http.results").read_text(),
                         "ignored http::tests::t3\nok http::tests::t1\nok http::tests::t2\n")

    def test_a_clean_build_is_what_the_stand_in_compiler_lets_it_be(self):
        # The stand-in builds everything, also what rattle.sh lists as not building: the verdict names each
        # such line, and that is all it has to say against this clean build.
        result, asked, libraries = self.clean_run
        self.assertEqual(set(libraries), {name for name, _ in crate_graph().values()})
        self.assertEqual({step for step, _ in asked}, {"interface", "bodies", "object"},
                         "a clean build builds no tests and links no program")
        said = result.stdout
        self.assertIn("== results", said)
        self.assertNotIn("== tests\n== programs\n  ", said)
        for line in re.findall(r"^ERROR: .*$", said, re.M):
            self.assertIn("listed in KNOWN_LIBRARY", line)

    def test_only_the_changed_crate_and_what_the_named_crate_uses_of_it_are_rebuilt(self):
        # session uses crypto and server, and server uses http: a change in http reaches session through
        # server, crypto is taken from the clean build, and what else uses http is not built at all.
        result, asked, libraries = self.from_the_clean_build("session", STACK_DIRTY="http")
        self.assertNotEqual(result.returncode, 2, result.stderr)
        self.assertEqual(libraries, ["http", "server", "session"])
        self.assertIn(("link", "session_tests"), asked)
        lib = self.out / "lib"
        self.assertTrue((lib / "crypto.rti").is_symlink())
        self.assertEqual((lib / "crypto.rts").resolve(), (self.clean / "lib" / "crypto.rto").resolve())
        self.assertFalse((lib / "http.rti").is_symlink())
        self.assertEqual((self.out / "log" / "crypto.lib").read_text(), "ok\n")

    def test_a_second_change_in_the_same_folder_leaves_the_clean_build_as_it_was(self):
        # The first run links json to the clean build, and the second rebuilds it: not through that link.
        clean = self.out.parent / "clean"
        shutil.copytree(self.clean, clean, symlinks=True)
        built = [path for path in (clean / "lib").iterdir() if not path.is_symlink()]
        for path in built:
            path.write_text("clean")
        self.from_the_clean_build("http", clean=clean, STACK_DIRTY="http")
        self.assertTrue((self.out / "lib" / "json.rti").is_symlink())
        _, _, libraries = self.from_the_clean_build("ui-pwa", clean=clean, STACK_DIRTY="json")
        self.assertEqual(libraries, ["json", "ui_pwa"])
        self.assertFalse((self.out / "lib" / "json.rti").is_symlink())
        self.assertEqual([path.name for path in built if path.read_text() != "clean"], [])

    def test_a_named_crate_that_the_change_cannot_reach_is_an_error_not_a_pass(self):
        result, asked, _ = self.from_the_clean_build("server", STACK_DIRTY="json")
        self.assertEqual(result.returncode, 2)
        self.assertIn("does not reach server", result.stderr)
        self.assertNotIn(("object", "server tests"), asked)

    def test_a_reuse_without_a_changed_folder_is_an_error_for_the_named_crate(self):
        result, asked, _ = self.from_the_clean_build("http")
        self.assertEqual(result.returncode, 2)
        self.assertNotIn(("object", "http tests"), asked)

    def test_a_folder_that_holds_no_clean_build_is_an_error(self):
        (self.out.parent / "empty" / "lib").mkdir(parents=True)
        for folder in ("empty", "missing"):
            result, asked, _ = self.from_the_clean_build("http", clean=self.out.parent / folder, STACK_DIRTY="http")
            self.assertEqual(result.returncode, 2, folder)
            self.assertIn("holds no clean build", result.stderr)
            self.assertNotIn(("link", "http_tests"), asked)

    def test_the_links_to_a_clean_build_hold_when_its_path_is_not_absolute(self):
        # (from stack/, where the script goes before it looks at a path, as it does for the package)
        _, _, libraries = self.from_the_clean_build("ws", clean="../clean", STACK_DIRTY="http")
        self.assertEqual(libraries, ["http", "ws"])
        self.assertEqual((self.out / "lib" / "json.rts").resolve(), (self.clean / "lib" / "json.rto").resolve())

    def test_a_library_that_the_clean_build_could_not_build_is_as_it_was_there(self):
        clean = self.out.parent / "clean"
        shutil.copytree(self.clean, clean, symlinks=True)
        # as if json had not built: what uses it was blocked there, and is blocked here
        (clean / "log" / "json.lib").write_text("failed\n")
        (clean / "log" / "json.lib.log").write_text("error: no\n")
        for found in (clean / "lib").glob("json.*"):
            found.unlink()
        result, _, libraries = self.from_the_clean_build("ws", clean=clean, STACK_DIRTY="http")
        self.assertEqual(libraries, ["http", "ws"])
        self.assertIn("ERROR: json: the library does not build and is not listed: error: no", result.stdout)
        self.assertEqual(result.returncode, 1)

    def test_a_clean_build_and_a_build_from_one_are_not_asked_for_at_once(self):
        result, asked, _ = self.from_the_clean_build(STACK_BUILD_ONLY="1")
        self.assertEqual(result.returncode, 2)
        self.assertEqual(asked, [])


class Parts(unittest.TestCase):
    def test_the_parts_of_a_run_are_all_of_it_and_no_control_is_in_two(self):
        module = load_controls()
        controls = module.CONTROLS
        for parts in range(1, 8):
            seen = [c for part in range(1, parts + 1) for c in module.shard(controls, part, parts)]
            self.assertEqual(sorted(map(id, seen)), sorted(map(id, controls)), f"{parts} parts")

    def test_a_part_that_cannot_be_run_is_an_error_not_an_empty_run(self):
        for value in ("0/2", "3/2", "1/0", "x", "2", "1/2/3", ""):
            result = subprocess.run([sys.executable, "-B", str(STACK / "controls.py"), "--shard", value],
                                    capture_output=True, text=True)
            self.assertEqual(result.returncode, 2, f"--shard {value!r}: {result.stdout}{result.stderr}")
        result = subprocess.run([sys.executable, "-B", str(STACK / "controls.py"), "--shard"],
                                capture_output=True, text=True)
        self.assertEqual(result.returncode, 2)

    def test_the_workflow_runs_every_part_through_one_key_of_a_matrix(self):
        workflow = (STACK.parent / ".github" / "workflows" / "antt.yml").read_text()
        job = re.search(r"^  stack:\n(.*?)^  \w", workflow, re.M | re.S).group(1)
        # job-total counts every job of the matrix, so a second key would make parts of it.
        keys = re.search(r"^      matrix:\n((?:        .*\n)+)", job, re.M).group(1)
        self.assertEqual(re.findall(r"^        (\w+):", keys, re.M), ["part"], keys)
        self.assertIn('--shard "$(( ${{ strategy.job-index }} + 1 ))/${{ strategy.job-total }}"', job)
        self.assertIn("fail-fast: false", job)

    def test_the_matrix_has_a_part_for_every_300_controls(self):
        # 580 controls on one runner ran out of the job's 15 minutes on three PRs
        # (#748). After that PR's rebuild shortcut a part of 300 takes about 3
        # minutes; past it, add a part to the matrix before the job times out.
        # The matrix comes from stack_scope.py, which makes one part for every
        # PER_PART controls in scope, so it grows with the list by itself.
        workflow = (STACK.parent / ".github" / "workflows" / "antt.yml").read_text()
        job = re.search(r"^  stack:\n(.*?)^  \w", workflow, re.M | re.S).group(1)
        self.assertIn("part: ${{ fromJSON(needs.changes.outputs.stack_parts) }}", job)
        sys.path.insert(0, str(Path(__file__).resolve().parent))
        import stack_scope
        self.assertLessEqual(stack_scope.PER_PART, CONTROLS_PER_PART)
        count = len(load_controls().CONTROLS)
        for n in (1, count, 2 * count + 7):
            self.assertGreaterEqual(len(stack_scope.parts(n)), -(-n // CONTROLS_PER_PART), n)


class RunPassesTheChangedFolder(unittest.TestCase):
    def test_a_control_rebuilds_from_its_changed_folder_and_the_clean_build(self):
        module = load_controls()
        seen = {}

        def fake_output(command, env):
            seen.update(command=command, env=env)
            return ""

        with tempfile.TemporaryDirectory() as work:
            (Path(work) / "ui" / "src").mkdir(parents=True)
            (Path(work) / "ui" / "src" / "diff.rs").write_text("let a = 1;")
            module.output_of = fake_output
            module.run(("ui-server", "ui/src/diff.rs", "a = 1", "a = 2", "a_test"), work, "/clean")
            self.assertEqual(Path(work, "ui", "src", "diff.rs").read_text(), "let a = 1;")
        self.assertEqual(seen["command"][1:], ["ui-server"])
        self.assertEqual(seen["env"]["STACK_DIRTY"], "ui")
        self.assertEqual(seen["env"]["STACK_REUSE"], "/clean")


@unittest.skipIf(sys.platform == "win32", "the scripts run in a Unix shell")
class RattleJudgesFirst(unittest.TestCase):
    CONTROL = ("ws", "ws/src/a.rs", "a = 1", "a = 2", "a_test")
    CAUGHT = "ERROR: ws::tests::a_test fails and is not listed: panicked (see x)\nrattle.sh: 1 problem(s); outputs are in x\n"
    AS_LISTED = "rattle.sh: everything is as listed (outputs: x)\n"

    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.root = Path(tmp.name)
        self.work = self.root / "0" / "stack"
        (self.work / "ws" / "src").mkdir(parents=True)
        (self.work / "ws" / "src" / "a.rs").write_text("let a = 1;")
        self.package = self.root / "package"
        (self.package / "std").mkdir(parents=True)
        (self.package / "std" / "std.rti").write_text("")
        (self.package / "rattle").write_text("#!/bin/sh\n")
        (self.package / "rattle").chmod(0o755)

    def judged(self, rattle, rustc="tests::a_test --- FAILED\n", clean=0):
        """The verdict where the two scripts are stand-ins that say RATTLE and RUSTC, and the clean build with rustc
        ends with CLEAN. self.asked is what they were asked, with the text of the source they saw."""
        for name, said in (("rattle.sh", rattle), ("test.sh", rustc)):
            (self.work / (name + ".said")).write_text(said)
            (self.work / name).write_text(f'#!/bin/sh\ncd "$(dirname "$0")"\n'
                                          f'echo "{name} $* [$STACK_BUILD_ONLY] $(cat ws/src/a.rs)" >> "{self.root}/asked"\n'
                                          f'cat {name}.said\n[ -z "$STACK_BUILD_ONLY" ] || exit {clean}\n')
            (self.work / name).chmod(0o755)
        (self.root / "asked").write_text("")
        module = load_controls()
        verdict = module.judge(self.CONTROL, str(self.work), "/clean", str(self.package),
                               module.CleanOfRustc(str(self.root / "clean-rustc")))
        self.asked = (self.root / "asked").read_text().splitlines()
        self.assertEqual((self.work / "ws" / "src" / "a.rs").read_text(), "let a = 1;")
        return verdict

    def test_a_bug_that_rattle_catches_is_never_built_with_rustc(self):
        self.assertEqual(self.judged(self.CAUGHT), (None, False))
        self.assertEqual(self.asked, [f"rattle.sh {self.package} ws [] let a = 2;"])

    def test_whatever_else_rattle_says_rustc_judges(self):
        with_rustc = ["test.sh  [1] let a = 1;", "test.sh ws [] let a = 2;"]
        for said in (self.AS_LISTED,  # the test is listed as one that fails with Rattle, or is not in its build
                     "ERROR: ws: the library does not build and is not listed: x\n",
                     "ERROR: ws::tests::b_test fails and is not listed: panicked (see x)\n",
                     "ERROR: ws::tests::a_test fails and is not listed: timed out (see x)\n"):
            self.assertEqual(self.judged(said), (None, True), said)
            self.assertEqual(self.asked[1:], with_rustc, said)

    def test_a_bug_that_neither_catches_is_not_caught(self):
        self.assertEqual(self.judged(self.AS_LISTED, "test result: ok. 3 passed\n"), ("undetected: every test passed", True))

    def test_clean_code_that_rustc_does_not_build_judges_nothing(self):
        problem, _ = self.judged(self.AS_LISTED, clean=1)
        self.assertIn("the clean code does not build with rustc", problem or "nothing is wrong")
        self.assertEqual(len(self.asked), 2)

    def test_the_runner_reads_the_words_that_rattle_sh_says(self):
        script = (STACK / "rattle.sh").read_text()
        self.assertIn('problem "$test fails and is not listed: ${line#*: } (see ', script)
        self.assertIn('problem() { echo "ERROR: $*"', script)
        self.assertIn('echo "rattle.sh: everything is as listed (', script)
        self.assertIn("../" + load_controls().HARNESS.replace(os.sep, "/"), script)

    def test_every_part_of_ci_has_the_compiler_and_names_it(self):
        workflow = (STACK.parent / ".github" / "workflows" / "antt.yml").read_text()
        job = re.search(r"^  stack:\n(.*?)^  \S", workflow, re.M | re.S)[1]
        fetch, run = job.index('rattle_compiler.py fetch "$RUNNER_TEMP/rattle"\n'), job.index("stack/controls.py --shard \"")
        self.assertLess(fetch, run)
        self.assertIn("          STACK_RATTLE: ${{ runner.temp }}/rattle/package\n", job[fetch:run])
        self.assertIn("actions: read ", job)

    def test_a_package_that_is_not_there_is_an_error_not_a_run_with_rustc(self):
        module = load_controls()
        self.assertEqual(module.package_of(str(self.package)), str(self.package))
        (self.package / "std" / "std.rti").unlink()
        self.assertIsNone(module.package_of(str(self.package)))
        result = subprocess.run([sys.executable, "-B", str(STACK / "controls.py"), "ws"], capture_output=True, text=True,
                                env=dict(os.environ, STACK_RATTLE=str(self.package)))
        self.assertEqual(result.returncode, 2, result.stdout)
        self.assertIn("STACK_RATTLE is not a package", result.stderr)


class StopsTestsThatRunAway(unittest.TestCase):
    """The program that runs away is a child of the command, as a test program is one of test.sh."""

    def child(self, code):
        return ["sh", "-c", '"$0" -c "$1"; echo after', sys.executable, code]

    def stopped_by(self, code, **limits):
        module = load_controls()
        try:
            module.output_of(self.child(code), dict(os.environ), **limits)
        except (module.TooMuchMemory, subprocess.TimeoutExpired) as stopped:
            return type(stopped).__name__

    def test_what_both_streams_say_comes_back(self):
        code = "import sys; print('said'); print('warned', file=sys.stderr)"
        log = load_controls().output_of(self.child(code), dict(os.environ))
        self.assertEqual(log, "said\nafter\nwarned\n")

    def test_a_program_that_fills_the_memory_is_stopped(self):
        code = "import time; held = b'x' * (200 << 20); time.sleep(60)"
        self.assertEqual(self.stopped_by(code, most_memory=100 << 20, most_seconds=30), "TooMuchMemory")

    def test_a_program_that_takes_too_long_is_stopped_with_what_it_started(self):
        with tempfile.TemporaryDirectory() as work:
            ended = Path(work, "ended")
            code = "import time; time.sleep(20); open(%r, 'w')" % str(ended)
            self.assertEqual(self.stopped_by(code, most_seconds=2), "TimeoutExpired")
            # A child that lives on holds the pipes open, so output_of comes back only after it.
            self.assertFalse(ended.exists())

    def test_the_control_that_ran_away_is_named_and_its_change_undone(self):
        module = load_controls()

        def fills(command, env):
            raise module.TooMuchMemory()

        module.output_of = fills
        with tempfile.TemporaryDirectory() as work:
            source = Path(work, "a.rs")
            source.write_text("let a = 1;")
            said = module.run(("ui", "a.rs", "a = 1", "a = 2", "a_test"), work, "/clean")
            self.assertEqual(source.read_text(), "let a = 1;")
        self.assertEqual(said, "errored: a program of the tests took more than 3 GB of memory")


if __name__ == "__main__":
    unittest.main()
