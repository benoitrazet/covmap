"""Regression cases and challenge solutions. Run after cargo build --release."""

import os
import shutil
import subprocess
import tempfile
import unittest
from pathlib import Path

HERE = Path(__file__).resolve().parent
BIN = HERE.parent / "target/release/covmap"


class GraderTests(unittest.TestCase):
    def fixture(self, task):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.task = next(HERE.glob(f"{task}_*/PROMPT.md")).parent
        self.work = Path(temp.name) / "work"
        shutil.copytree(self.task / "fixture", self.work)
        self.env = dict(os.environ, COVMAP_BIN=str(BIN))
        setup = self.task / "setup.sh"
        if setup.exists():
            subprocess.run(["bash", setup], env=self.env, cwd=self.work, check=True,
                           stdout=subprocess.DEVNULL)

    def covmap(self, *args, repo="spec"):
        return subprocess.check_output([BIN, *args], cwd=self.work / repo, text=True).strip()

    def grade(self, answer, expected=0):
        result = subprocess.run(["bash", self.task / "grade.sh"], cwd=self.work,
                                env=dict(self.env, AGENT_ANSWER=answer), capture_output=True, text=True)
        self.assertEqual(result.returncode, expected, result.stdout + result.stderr)
        self.assertIn(" passed, ", result.stdout)

    def test_covering_names_and_selection(self):
        for spec, impl in [("main", "main"), ("spec", "impl")]:
            with self.subTest(spec=spec):
                self.fixture("T1")
                for repo, name, file in [("spec", spec, "stack.md"), ("impl_rs", impl, "stack.rs")]:
                    self.covmap("init", repo=repo)
                    (self.work / repo / ".covmap/include").write_text(file + "\n")
                    self.covmap("cover", name, repo=repo)
                self.grade("6 segments", expected=1)
                self.covmap("split", f"{spec}:stack.md", "5", "10", "15", "20", "24")
                self.grade("6 segments")
                (self.work / "spec/.covmap/include").write_text("*.md\n")
                self.grade("6 segments", expected=1)

    def test_heading_links(self):
        self.fixture("T2")
        self.covmap("name", "main:queue.rs:1", "queue", repo="impl_rs")
        for line in ("5", "9", "14"):
            self.covmap("link", "queue_links", f"queue.md:{line}", "@queue", "-m", "Maps", "-m", "Checked")
        self.grade("3 links")

    def test_drift_repair(self):
        self.fixture("T3")
        old = self.covmap("grep", "-l", "-c", "main", "## Put")
        impl = self.covmap("ls-segments", repo="impl_rs")
        self.covmap("recut", f"main:{old}")
        self.covmap("rm", "link", "cache_links", old, impl)
        self.grade("Repaired", expected=1)
        self.covmap("link", "cache_links", "cache.md:10", impl)
        self.grade("Repaired")

    def test_clause_link(self):
        self.fixture("T4")
        self.covmap("split", "main:buffer.md", "7:40", "8")
        self.covmap("name", "main:buffer.md:7:40", "clause")
        self.covmap("name", "main:buffer.rs:1", "mask", repo="impl_rs")
        self.covmap("link", "buffer_links", "buffer.md:5", "@mask")
        self.grade("Linked", expected=1)
        self.covmap("link", "buffer_links", "@clause", "@mask")
        self.grade("Linked")

    def test_access_verdict(self):
        for note, expected in [("The spec says nothing about authentication.", 0),
                               ("Authentication is required.", 1)]:
            with self.subTest(note=note):
                self.fixture("T8")
                self.covmap("iter", "review", "new", "main")
                for _ in range(5):
                    self.covmap("iter", "review", "next")
                    self.covmap("iter", "review", "done", "-m", note)
                self.grade("5/5 resolved", expected)

    def test_migrate_links(self):
        self.fixture("C1")
        self.covmap("name", "main:@place-order", "submit-order")
        self.covmap("name", "main:@reserve", "hold-stock", repo="worker")
        for source, target in [("@place-order", "@reserve"), ("@place-order", "@notify"),
                               ("@replace", "@reserve")]:
            self.covmap("rm", "link", "fulfillment", source, target)
        self.covmap("link", "fulfillment", "@submit-order", "@notify", "-m", "Send the initial receipt.")
        self.covmap("link", "fulfillment", "@replace", "@hold-stock", "-m", "Reserve a second shipment.")
        pair = ("link", "fulfillment", "@submit-order", "@hold-stock", "-m", "Hold stock before charging.")
        self.covmap(*pair)
        self.grade("All links resolve", expected=1)  # Missing second paragraph.
        self.covmap(*pair, "-m", "See checkout case 41.")
        self.covmap("annotate", "main:@submit-order", "-m", "Checked")
        self.grade("All links resolve")

    def test_resume_review(self):
        self.fixture("C2")

        def review(*args):
            self.covmap("iter", "release", *args, repo=".")

        review("done", "-m", "FAIL")
        review("next")
        review("done", "-m", "FAIL")
        review("next")
        review("done", "-m", "PASS")
        review("finished")
        self.grade("delivery, exports", expected=1)  # The skipped job still needs a verdict.
        review("rewind", "@catalog")
        review("next")
        review("done", "-m", "PASS")
        self.grade("catalog, search", expected=1)  # These are the live failures.
        self.grade("exports, delivery")

    def test_duplicate_clauses(self):
        self.fixture("C3")

        def contracts(*args):
            self.covmap(*args, repo="contracts")

        for client, column in [("web", 28), ("batch", 26)]:
            contracts("split", f"main:{client}.md", f"2:{column}")
            contracts("name", f"main:{client}.md:2:{column}", f"{client}-retry")
        contracts("link", "clients", "@batch-retry", "@retry-worker")
        contracts("link", "clients", "@web-retry", "@retry-worker")
        self.grade("Four links", expected=1)  # Same clause bytes, wrong function.
        contracts("rm", "link", "clients", "@web-retry", "@retry-worker")
        contracts("link", "clients", "@web-retry", "@retry-browser")
        contracts("annotate", "main:@batch-retry", "-m", "Checked")
        self.grade("Four links")


if __name__ == "__main__":
    unittest.main()
