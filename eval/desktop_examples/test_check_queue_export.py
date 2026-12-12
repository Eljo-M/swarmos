# SPDX-License-Identifier: MIT
"""Real signature checks on generated, offline collections and queue handoffs."""
from tempfile import TemporaryDirectory
import unittest
if __package__:
    from .test_check_queue import Synthetic, q, encode, h
    from .test_check_research import fixture
    from .test_check_signatures import SoftwareP256, PLATFORM
else:
    from test_check_queue import Synthetic, q, encode, h
    from test_check_research import fixture
    from test_check_signatures import SoftwareP256, PLATFORM


def link(f, mode="all", fault=""):
    archive = f.base.parent / "archive"
    archive.mkdir()
    bundle, pin, source = fixture(archive, mode, key=f.key)
    anchors = q.parse(pin.read_bytes())
    src, out = anchors["source_anchor"], anchors["anchor"]
    (source / "anchor.json").write_bytes(encode(src))
    for path, a in [(source, src), (bundle, out)]:
        path.rename(f.base / ("research-" + a["run"]))
    jobs = [
        dict(tool="research", subject="solar photovoltaic energy", count=3, after=None),
        dict(tool="research_export", subject="Prepare a cited research package", count=1, after=0),
    ]
    if fault == "parent":
        jobs[1]["after"] = None
    if fault == "count":
        jobs[1]["count"] = True
    if fault == "subject":
        jobs[1]["subject"] = " "
    ids = [h(encode(["queue.job.v2", i, task])) for i, task in enumerate(jobs)]
    if fault == "old-domain":
        ids[1] = h(encode(["queue.job.v1", 1, jobs[1]]))
    rev = f.handoff(q.MANUAL, dict(v=1, origin=None, previous=None, accepted=[], jobs=ids), "revision")
    f.events.append(dict(kind="revision", anchor=rev, jobs=jobs))
    name = h(jobs[1]["subject"].encode())
    target = src["final_hash"] if fault != "foreign" else out["final_hash"]
    scopes = [h(b"queue.result.v2/research/3/solar photovoltaic energy"),
              h(f"queue.result.v2/research_export/{target}/{name}".encode())]
    parent = None
    for i, a in enumerate((src, out)):
        body = dict(v=1, revision=rev["final_hash"], slot=i, job=ids[i], requires=parent,
                    evidence=a["final_hash"], observed_scope=scopes[i], summary=h(b"reviewed"))
        if i and fault == "approval":
            body["requires"] = src["final_hash"]
        if i and fault == "stale":
            body["revision"] = parent
        accept = f.handoff(a["final_hash"], body, "accept")
        f.events.append(dict(kind="accept", anchor=accept, revision=rev["run"], slot=i, evidence=a))
        parent = accept["final_hash"]
    if fault == "order":
        f.events[1:] = f.events[1:][::-1]
    if fault == "redacted":
        jobs[0] = q.projection(jobs[0], 0)
    f.finish()
    return [f.base / ("research-" + a["run"]) for a in (src, out)]


class ExportTests(unittest.TestCase):
    def test_both_signing_profiles(self):
        for alg in (q.fmt.work.SOFTWARE, PLATFORM):
            with self.subTest(alg=alg), TemporaryDirectory() as tmp:
                f = Synthetic(tmp)
                if alg == PLATFORM:
                    f.key = SoftwareP256()
                link(f)
                for host in (None, "1"*64):
                    result = q.verify(f.base, f.pin, algorithm=alg, files_with_host=host)
                    self.assertTrue(result["complete"])
                    self.assertFalse(result["factual_accuracy_checked"])
                    self.assertEqual(1, result["research_exports_checked"])
                with self.assertRaises(q.Rejected):
                    q.verify(f.base, f.pin, algorithm=alg, legacy_research=True)

    def test_signed_but_unrelated_or_incomplete(self):
        for mode in (None, "false_collection", "signer", "wrong_initial", "metadata", "duplicate_slot", "id"):
            with self.subTest(mode=mode), TemporaryDirectory() as tmp:
                f = Synthetic(tmp)
                link(f, mode)
                with self.assertRaises(q.Rejected):
                    q.verify(f.base, f.pin)

    def test_wrong_queue_binding(self):
        for fault in ("parent", "count", "subject", "old-domain", "foreign", "approval",
                      "stale", "order", "redacted"):
            with self.subTest(fault=fault), TemporaryDirectory() as tmp:
                f = Synthetic(tmp)
                link(f, fault=fault)
                with self.assertRaises(q.Rejected):
                    q.verify(f.base, f.pin)

    def test_changed_files_including_locator(self):
        for item in ["locators.json", "plan.json", *q.fmt.OUTPUTS, "files.json"]:
            with self.subTest(item=item), TemporaryDirectory() as tmp:
                f = Synthetic(tmp)
                source, output = link(f)
                file = (source if item == "locators.json" else output) / item
                if item == "locators.json":
                    doc = q.parse(file.read_bytes())
                    doc["locators"][0]["digest"] = "9"*64
                    file.write_bytes(encode(doc))
                else:
                    file.write_bytes(file.read_bytes() + b" ")
                with self.assertRaises(q.Rejected):
                    q.verify(f.base, f.pin)


if __name__ == "__main__":
    unittest.main()
