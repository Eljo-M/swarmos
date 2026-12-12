# SPDX-License-Identifier: MIT
"""Offline synthetic receipt profiles and intentionally inconsistent, signed witnesses."""
from io import BytesIO
from pathlib import Path
from tempfile import TemporaryDirectory
from zipfile import ZipFile
import unittest

from cryptography.hazmat.primitives.asymmetric.ed25519 import Ed25519PrivateKey
if __package__:
    from . import check_reconcile as c
    from .test_check_research import chain
    from .test_check_signatures import SoftwareP256, PLATFORM
else:
    import check_reconcile as c
    from test_check_research import chain
    from test_check_signatures import SoftwareP256, PLATFORM

enc, h = c.encode, c.digest


def pack(parts):
    stream = BytesIO()
    with ZipFile(stream, "w") as z:
        for filename, text in parts.items():
            z.writestr(filename, text)
    return stream.getvalue()


def bundle(root, fault="", *, platform=False, modern=3, balanced=False):
    run = "d"*32
    folder = root/("reconcile-"+run)
    folder.mkdir()
    source = [b"Reference,Amount\n001,3.21\nB,1.01\nC,-4.00\nC,3.00\nD,0.15\n",
              b"Reference,Amount\n001,3.21\nB,1.00\nE,0.16\n"]
    if balanced:
        source = [b"Reference,Amount\n001,3.21\n"]*2
    original = []
    for i, name in enumerate(["left.csv", "right.csv"]):
        (root/name).write_bytes(source[i])
        original.append(dict(kind="csv", name=name, hash=h(source[i]), bytes=len(source[i]),
                             rows=source[i].count(b"\n")-1))

    def line(i, amount):
        return dict(at=f"R{i}", amount=amount)

    entries = [
        dict(reference="001", statement=[line(2,"3.21")], ledger=[line(2,"3.21")], delta="0.00", status="matched"),
        dict(reference="B", statement=[line(3,"1.01")], ledger=[line(3,"1.00")], delta="0.01", status="variance"),
        dict(reference="C", statement=[line(4,"-4.00"),line(5,"3.00")], ledger=[], delta=None, status="duplicate"),
        dict(reference="D", statement=[line(6,"0.15")], ledger=[], delta=None, status="statement_only"),
        dict(reference="E", statement=[], ledger=[line(4,"0.16")], delta=None, status="ledger_only"),
    ]
    totals = dict(statement="3.37", ledger="4.37", delta="-1.00", matched=1, exceptions=4)
    if balanced:
        totals = dict(statement="3.21", ledger="3.21", delta="0.00", matched=1, exceptions=0)
        entries = entries[:1]
    view = dict(run=run, expires_utc_ms=1800000000000, decimal="dot", currency="USD",
                sources=original, rows=entries, totals=totals, brief="", email="", files=c.FILES)
    view["brief"], view["email"] = c.narrative(view, c.figures(view), modern)
    book, word = c.parts(view, modern)
    eml = c.email_file(view["email"])
    if fault == "bad_delta":
        entries[1]["delta"] = "0.00"
    if fault == "false_match":
        entries[1]["status"] = "matched"
    if fault == "duplicate":
        entries[2]["status"] = "statement_only"
    if fault == "location":
        entries[3]["statement"][0]["at"] = "R4"
    if fault == "formula":
        entries[0]["reference"] = "=2+2"
    if fault == "wrong_sum":
        totals["statement"] = "3.38"
    if fault == "negative_zero":
        entries[0]["delta"] = "-0.00"
    if fault == "unsupported":
        view["currency"] = "XAU"
    if fault == "brief":
        view["brief"] += "Claimed extra status."
    if fault == "word":
        word["word/document.xml"] = word["word/document.xml"].replace("USD 3.37", "USD 3.38")
    if fault == "workbook":
        key = "xl/worksheets/sheet1.xml"
        book[key] = book[key].replace(">variance<", ">matched<")
    if fault == "fabricated_zero":
        key = "xl/worksheets/sheet1.xml"
        book[key] = book[key].replace('<c r="B4" s="2"/>', '<c r="B4" s="2" t="n"><v>0.00</v></c>')
    if fault == "audit":
        key = "xl/worksheets/sheet2.xml"
        book[key] = book[key].replace(">R4<", ">R5<")
    if fault == "active":
        book["xl/vbaProject.bin"] = "extra"
    if fault == "link":
        word["_rels/.rels"] += '<Relationship TargetMode="External"/>'
    if fault == "recipient":
        eml = b"Bcc: test@example.invalid\r\n"+eml
    if fault == "unsent":
        eml = eml.replace(b"X-Unsent: 1", b"X-Unsent: 0")
    if fault == "body":
        eml += b"ZGF0YQ==\r\n"
    artifacts = (pack(book), pack(word), eml)
    inventory = []
    for name, blob in zip(c.FILES, artifacts):
        (folder/name).write_bytes(blob)
        inventory.append(dict(name=name, hash=h(blob), bytes=len(blob)))
    (folder/"files.json").write_bytes(enc(inventory))
    plan = dict(v=1, run=run, guest_hash=h(b"synthetic"), policy=h(c.POLICY),
                boundary=c.BOUNDARY, reader=c.READER, source_hashes=[x["hash"] for x in original],
                rows_hash=h(enc(entries)), files=c.FILES, view_hash=h(enc(view)),
                expires_utc_ms=view["expires_utc_ms"])
    if modern:
        plan["renderer"] = "reconcile.ooxml.v" + str(modern)
    if fault == "reader":
        plan["reader"] = h(b"changed")
    approval = h(enc(plan))
    (folder/"plan.json").write_bytes(enc(plan))
    events = []
    previous = h(b"reconcile.v1")

    def add(name, status, target):
        nonlocal previous
        events.append(("reconcile."+name, status, previous, target))
        previous = target

    add("approve", "prepared", approval)
    add("statement", "verified", original[0]["hash"])
    add("ledger", "verified", original[1]["hash"])
    add("rows", "observed", plan["rows_hash"])
    for n in ((2,1,2) if fault=="repeat" else (2,1,0)):
        for step,status in (("render","observed"), ("write","prepared"), ("readback","verified")):
            add(f"{n}.{step}", status, inventory[n]["hash"])
    add("send" if fault=="send" else "unsent", "verified", h(enc(inventory)))
    key = SoftwareP256() if platform else Ed25519PrivateKey.generate()
    anchor, data = chain(key, run, approval, c.POLICY, events, fault)
    (folder/"receipts.jsonl").write_bytes(data)
    (folder/"anchor.json").write_bytes(enc(anchor))
    (root/"pin.json").write_bytes(enc(dict(anchor=anchor, approval=approval, view_sha256=plan["view_hash"])))
    (root/"view.json").write_bytes(enc(view))
    return folder, root/"pin.json", root/"view.json"


class CheckReconcile(unittest.TestCase):
    def test_both_pinned_profiles(self):
        for platform in (True,False):
            for modern in (3,2,0):
                for clean in (True,False):
                    with self.subTest(platform=platform, modern=modern, clean=clean), TemporaryDirectory() as d:
                        root = Path(d)
                        args = bundle(root, platform=platform, modern=modern, balanced=clean)
                        algo = PLATFORM if platform else c.work.SOFTWARE
                        summary = c.verify(*args, statement=root/"left.csv", ledger=root/"right.csv", algorithm=algo)
                        self.assertTrue(summary["source_bytes_checked"])
                        self.assertEqual(summary["exceptions"], 0 if clean else 4)
                        self.assertFalse(summary["hardware_attested"])
                        with self.assertRaises(c.work.Rejected):
                            c.verify(*args, algorithm=c.work.SOFTWARE if platform else PLATFORM)

    def test_bad_signed_profiles(self):
        for fault in ("bad_delta", "false_match", "duplicate", "location", "formula", "wrong_sum", "negative_zero",
                      "unsupported", "brief", "word", "workbook", "fabricated_zero", "audit", "active", "link", "recipient", "unsent",
                      "body", "reader", "repeat", "send", "flow", "policy", "rollback", "previous", "signature_scope",
                      "merkle"):
            with self.subTest(fault=fault), TemporaryDirectory() as d:
                args = bundle(Path(d), fault)
                with self.assertRaises(c.work.Rejected):
                    c.verify(*args)

    def test_wrong_pin_swapped_sources_and_missing_sources(self):
        with TemporaryDirectory() as d:
            root = Path(d)
            args = bundle(root)
            self.assertFalse(c.verify(*args)["source_bytes_checked"])
            with self.assertRaises(c.work.Rejected):
                c.verify(*args, statement=root/"right.csv", ledger=root/"left.csv")
            with self.assertRaises(c.work.Rejected):
                c.verify(*args, statement=root/"left.csv")
            other = root/"other"
            other.mkdir()
            _, bad_pin, _ = bundle(other)
            with self.assertRaises(c.work.Rejected):
                c.verify(args[0], bad_pin, args[2])

    def test_unsigned_mutations(self):
        for target in ("receipts.jsonl", "anchor.json", "plan.json", "files.json", "extraneous", *c.FILES):
            with self.subTest(target=target), TemporaryDirectory() as d:
                args = bundle(Path(d))
                (args[0]/target).write_bytes(b"{}")
                with self.assertRaises(c.work.Rejected):
                    c.verify(*args)


if __name__ == "__main__":
    unittest.main()
