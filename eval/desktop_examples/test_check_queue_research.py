# SPDX-License-Identifier: MIT
"""A requested number of abstracts is part of the reviewed queue scope."""
from tempfile import TemporaryDirectory
import unittest
if __package__:
    from .test_check_queue import Synthetic, q, encode, h
    from .test_check_signatures import SoftwareP256, PLATFORM
else:
    from test_check_queue import Synthetic, q, encode, h
    from test_check_signatures import SoftwareP256, PLATFORM


def evidence(f, reviewed, requested, *, legacy=False, swap_scope=False):
    topic = "harbor seal ecology"
    jobs = [dict(tool="research", subject=topic, count=reviewed, after=None),
            dict(tool="local", subject="notes", count=1, after=None)]
    version = "v1" if legacy else "v2"
    first = h(encode(["queue.job."+version, 0, jobs[0]]))
    job_hashes = [first, h(encode(["queue.job.v1", 1, jobs[1]]))]
    revision = f.handoff(q.MANUAL, dict(v=1, origin=None, previous=None, accepted=[], jobs=job_hashes), "revision")
    f.events.append(dict(kind="revision", anchor=revision, jobs=jobs))
    run = f"{f.counter+1:032x}"
    queries = q.fmt.requests(topic, requested)
    plan = h(encode(["research/v1", run, topic, requested, queries]))
    rows = []
    for provider, query in zip(q.fmt.PROVIDERS, queries):
        rows.append(("research."+provider+".get", "prepared", plan, query))
    for provider, query in zip(q.fmt.PROVIDERS, queries):
        rows.append(("research."+provider+".index", "observed", query, h(provider.encode())))
    rows.append(("research.collection", "observed", plan, h(b"abstracts")))
    capture = f.record("research", b"scholar-index-v1/abstract-only/public-https/no-follow/no-credentials/no-model",
                       plan, rows)
    if swap_scope:
        version = "v2" if legacy else "v1"
    scope = h(f"queue.result.{version}/research/{reviewed}/{topic}".encode())
    body = dict(v=1, slot=0, revision=revision["final_hash"], job=first, requires=None,
                evidence=capture["final_hash"], observed_scope=scope, summary=h(b"review"))
    a = f.handoff(capture["final_hash"], body, "accept")
    f.events.append(dict(kind="accept", anchor=a, revision=revision["run"], slot=0, evidence=capture))
    f.finish()


class ExactRequests(unittest.TestCase):
    def test_checked_sizes(self):
        for alg in (q.fmt.work.SOFTWARE, PLATFORM):
            for count in (1, 2, 9, 30, 59, 60):
                with self.subTest(alg=alg, count=count), TemporaryDirectory() as tmp:
                    f = Synthetic(tmp)
                    if alg == PLATFORM:
                        f.key = SoftwareP256()
                    evidence(f, count, count)
                    out = q.verify(f.base, f.pin, algorithm=alg)
                    self.assertEqual(out["accepted_slots"], [0])
                    with self.assertRaises(q.Rejected):
                        q.verify(f.base, f.pin, legacy_research=True, algorithm=alg)

    def test_legacy_is_explicit(self):
        with TemporaryDirectory() as tmp:
            f = Synthetic(tmp)
            evidence(f, 1, 30, legacy=True)
            self.assertTrue(q.verify(f.base, f.pin, legacy_research=True)["legacy_research"])
            with self.assertRaises(q.Rejected):
                q.verify(f.base, f.pin)

    def test_signed_count_substitution(self):
        # 1 vs 2 and 59 vs 60 have the exact same provider URLs. The plan must still differ.
        for reviewed, requested, swap in [(1,2,False),(30,2,False),(59,60,False),(60,59,False),
                                           (0,1,False),(61,60,False),(1,1,True),(30,30,True)]:
            with self.subTest(reviewed=reviewed, requested=requested, swap=swap), TemporaryDirectory() as tmp:
                f = Synthetic(tmp)
                evidence(f, reviewed, requested, swap_scope=swap)
                with self.assertRaises(q.Rejected):
                    q.verify(f.base, f.pin)


if __name__ == "__main__":
    unittest.main()
