#!/usr/bin/env python3
"""The programs of examples/places, and the one of docs/environment-programs.md, lend a place as the page says.

  scripts/tests/places.test.py [--docker]

ssh is a stand-in that runs its command on this machine. With --docker the container is a real one: it takes a
docker that may pull an image and make containers.
"""
import json
import os
import pathlib
import re
import shutil
import subprocess
import sys
import tempfile
import time
import unittest

ROOT = pathlib.Path(__file__).resolve().parents[2]
NAME = "yw-php-0123456789abcdef"
WITH_DOCKER = "--docker" in sys.argv

# ssh [options] -- <host> <command>: the host `lost` does not answer. What runs on a host is no process of the
# one who signs in, so it gets a session of its own.
SSH = """#!/usr/bin/env python3
import subprocess, sys
host, command = sys.argv[sys.argv.index("--") + 1:]
if "LogLevel=ERROR" not in sys.argv:
    print("Host build.example.com, release 7.1", file=sys.stderr)
if host == "lost":
    sys.exit("ssh: connect to host lost port 22: No route to host")
sys.exit(subprocess.call(["sh", "-c", command], start_new_session=True))
"""
# For a system that has none.
SETSID = """#!/usr/bin/env python3
import os, sys
os.setsid()
os.execvp(sys.argv[1], sys.argv[1:])
"""


def program(path, text):
    path.write_text(text)
    path.chmod(0o755)


class Place:
    """What every program that lends a place keeps to."""

    arguments = ()
    settings = {}

    def setUp(self):
        self.dir = pathlib.Path(tempfile.mkdtemp(prefix="yw-places."))
        self.addCleanup(shutil.rmtree, self.dir)
        tools = self.dir / "bin"
        tools.mkdir()
        program(tools / "ssh", SSH)
        if not shutil.which("setsid"):
            program(tools / "setsid", SETSID)
        self.environment = {**os.environ, "HOME": str(self.dir), "PATH": f"{tools}:{os.environ['PATH']}"}
        self.tree = self.dir / "tree"
        self.git("init", "--quiet", str(self.tree), within=self.dir)
        self.lender = self.installed()
        self.addCleanup(self.asks, "release")

    def git(self, *words, within=None):
        who = ["-c", "user.name=Alice", "-c", "user.email=alice@example.com", "-c", "commit.gpgsign=false"]
        subprocess.run(["git", *who, *words], cwd=within or self.tree, check=True, stdout=subprocess.DEVNULL)

    def commits(self, **files):
        for name, text in files.items():
            path = self.tree / name
            path.unlink() if text is None else path.write_text(text)
        self.git("add", "--all")
        self.git("commit", "--quiet", "--message", "Change")

    def begins(self, method, **params):
        params = {"protocol": 1, "name": NAME, "settings": self.settings, "seconds_left": 60, **params}
        if method == "provide":
            commit = subprocess.check_output(["git", "rev-parse", "HEAD"], cwd=self.tree, text=True).strip()
            params = {"tree": str(self.tree), "commit": commit, "needs": {}, "context": {}, **params}
        # A file, as yw gives it: something that is left at work can hold it open.
        said = open(self.dir / "said", "wb")
        self.addCleanup(said.close)
        begun = subprocess.Popen(
            [self.lender, *self.arguments], cwd=self.lender.parent, env=self.environment, start_new_session=True,
            stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=said)
        request = {"jsonrpc": "2.0", "id": "7", "method": method, "params": params}
        begun.stdin.write(json.dumps(request).encode() + b"\n")
        begun.stdin.close()
        begun.stdin = None
        return begun

    def asks(self, method, **params):
        answer, _ = self.begins(method, **params).communicate(timeout=300)
        self.printed = (self.dir / "said").read_bytes()
        answer = json.loads(answer)
        self.assertEqual(answer["id"], "7")
        return answer["result"]

    def is_ready(self, **needs):
        lent = self.asks("provide", needs=needs)
        self.assertEqual(lent["outcome"], "ready", lent)
        return lent

    def runs(self, lent, command, **variables):
        return self.asks("execute", handle=lent["handle"], command=command, variables=variables)

    def test_the_place_follows_the_work_and_keeps_what_was_prepared(self):
        far = "глибоко/" * 12 + "далеко.txt"
        (self.tree / far).parent.mkdir(parents=True)
        self.commits(**{"old.txt": "old", "it's here.txt": "first", far: "far"})
        lent = self.is_ready()
        made = self.runs(lent, f"echo made > prepared; cat {far} \"it's here.txt\"; exit 3")
        self.assertEqual(made, {"outcome": "ended", "status": 3})
        self.assertIn(b"farfirst", self.printed)

        self.commits(**{"old.txt": None, "it's here.txt": "second"})
        again = self.is_ready()
        self.assertEqual(again["handle"], lent["handle"])
        seen = self.runs(again, "test ! -e old.txt && cat prepared \"it's here.txt\"")
        self.assertEqual(seen["status"], 0)
        self.assertIn(b"second", self.printed)

    def test_a_command_gets_its_variables_and_no_input(self):
        self.commits(a="a")
        value = "it's $HOME\n\"two\""
        seen = self.runs(self.is_ready(), 'cat; printf "<%s>" "$SHOP_TOKEN"', SHOP_TOKEN=value)
        self.assertEqual(seen, {"outcome": "ended", "status": 0})
        self.assertIn(f"<{value}>".encode(), self.printed)

    def test_a_name_that_is_no_text_is_the_name_there_too(self):
        name = b"caf\xe9.txt"
        try:
            pathlib.Path(os.fsdecode(os.fsencode(self.tree) + b"/" + name)).write_text("coffee")
        except OSError:
            self.skipTest("the files here have no such names")
        self.commits(a="a")
        seen = self.runs(self.is_ready(), "cat caf*.txt; ls | od -An -tx1")
        self.assertEqual(seen["status"], 0)
        self.assertIn(b"coffee", self.printed)
        self.assertIn(b"e9", self.printed)

    def test_a_command_ends_with_the_program_that_was_stopped(self):
        self.commits(a="a")
        lent = self.is_ready()
        begun = self.begins(
            "execute", handle=lent["handle"], command="touch begun; sleep 5; touch late", variables={})
        self.addCleanup(begun.communicate)
        until = time.monotonic() + 30
        while self.runs(lent, "test -e begun")["status"] != 0:
            self.assertLess(time.monotonic(), until)
        os.killpg(begun.pid, 9)
        time.sleep(6)
        self.assertEqual(self.runs(lent, "test ! -e late")["status"], 0)

    def test_a_place_that_was_made_anew_has_another_handle_and_runs_nothing_for_the_earlier_one(self):
        self.commits(a="a")
        first = self.is_ready()
        for _ in range(2):
            self.assertEqual(self.asks("release", handle=first["handle"]), {"outcome": "released"})
        self.assertEqual(self.runs(first, "true")["outcome"], "lost")
        second = self.is_ready()
        self.assertNotEqual(second["handle"], first["handle"])
        self.assertEqual(self.runs(first, "true")["outcome"], "lost")

    def test_what_a_command_leaves_at_work_does_not_keep_its_answer(self):
        self.commits(a="a")
        lent = self.is_ready()
        begun = time.monotonic()
        self.assertEqual(self.runs(lent, "sleep 60 & exit 4")["status"], 4)
        self.assertLess(time.monotonic() - begun, 30)

    def test_it_says_what_is_there(self):
        self.commits(a="a")
        offers = self.is_ready(tools={"tar": "1", "no-such-tool": "1"}).get("offers", {})
        self.says(offers)


class Guide(Place, unittest.TestCase):
    """The first program of the guide."""

    def installed(self):
        guide = (ROOT / "docs/environment-programs.md").read_text()
        sample = re.search(r"^( *)```python\n(.*?)^ *```$", guide, re.M | re.S)
        lines = sample.group(2).splitlines()
        path = self.dir / "lend"
        program(path, "\n".join(line[len(sample.group(1)):] for line in lines) + "\n")
        return path

    def says(self, offers):
        self.assertEqual(offers, {"isolation": "none", "network": "open"})


class ByShell(Place):
    """A program that has a shell of the place set the variables."""

    def test_a_variable_that_no_shell_takes_is_refused_by_its_name_alone(self):
        self.commits(a="a")
        seen = self.runs(self.is_ready(), "true", **{"SHOP.TOKEN": "t-4711"})
        self.assertEqual(seen["outcome"], "lost")
        self.assertIn("SHOP.TOKEN", seen["reason"])
        self.assertNotIn("t-4711", seen["reason"])
        self.assertNotIn(b"t-4711", self.printed)


class Remote(ByShell, unittest.TestCase):
    arguments = ("remote",)

    def installed(self):
        self.settings = {"host": "build.example.com", "folder": str(self.dir / "on the host")}
        return ROOT / "examples/places/lend"

    def says(self, offers):
        self.assertEqual((offers["isolation"], offers["network"]), ("machine", "open"))
        self.assertEqual(list(offers["tools"]), ["tar"])
        self.assertRegex(offers["tools"]["tar"], r"^\d+\.\d+")

    def test_nobody_else_on_the_host_reads_the_work(self):
        self.commits(a="a")
        self.is_ready()
        self.assertEqual((self.dir / "on the host" / NAME).stat().st_mode & 0o777, 0o700)

    def test_a_tool_that_says_no_version_is_not_taken_for_one_by_the_greeting_of_the_host(self):
        self.commits(a="a")
        tools = self.is_ready(tools={"true": "1"})["offers"]["tools"]
        self.assertEqual(tools, {})

    def test_a_host_that_does_not_answer_is_no_verdict(self):
        self.commits(a="a")
        lent = self.is_ready()
        reached, self.settings = self.settings, {**self.settings, "host": "lost"}
        self.assertEqual(self.asks("provide")["outcome"], "broken")
        self.assertEqual(self.runs(lent, "true")["outcome"], "lost")
        kept = self.asks("release", handle=lent["handle"])
        self.assertEqual(kept["outcome"], "kept")
        self.assertIn("No route to host", kept["reason"])
        self.settings = reached


@unittest.skipUnless(WITH_DOCKER, "it takes --docker")
class Container(ByShell, unittest.TestCase):
    arguments = ("container",)
    settings = {"image": "debian:stable-slim"}

    def installed(self):
        return ROOT / "examples/places/lend"

    def says(self, offers):
        self.assertEqual((offers["isolation"], offers["network"]), ("container", "open"))
        self.assertEqual(list(offers["tools"]), ["tar"])

    def test_a_place_without_a_network_is_one_and_a_stopped_container_goes_on(self):
        self.commits(a="a")
        lent = self.is_ready(network="none", memory_mib=1)
        self.assertEqual(lent["offers"]["network"], "none")
        self.assertGreater(lent["offers"]["memory_mib"], 1)
        self.assertEqual(self.runs(lent, "echo made > prepared")["status"], 0)
        subprocess.run(["docker", "kill", NAME], check=True, stdout=subprocess.DEVNULL)
        self.assertEqual(self.runs(lent, "true")["outcome"], "lost")
        again = self.is_ready(network="none")
        self.assertEqual(again["handle"], lent["handle"])
        self.assertEqual(self.runs(again, "cat prepared")["status"], 0)


class SmallContainer(Container):
    """An image whose tools are those of busybox."""

    settings = {"image": "alpine:latest"}


if __name__ == "__main__":
    unittest.main(argv=[word for word in sys.argv if word != "--docker"])
