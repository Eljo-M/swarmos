# SPDX-License-Identifier: MIT
"""Offline verifier for signed SwarmOS research exports and acquisition evidence.

python check_research.py BUNDLE TRUSTED_PIN.json [--source-proof REDACTED_DIR]
python check_research.py --source-proof REDACTED_DIR --source-pin TRUSTED_ANCHOR.json

Acquire {anchor, source_anchor, plan_hash} outside the export, from the reviewed
session. Use a separate source anchor for standalone redacted checks. Use fixed
local copies. No files are executed, rendered, extracted or sent anywhere.
Use --algorithm ES256-TPM-PCP for independently pinned platform receipts.
Both checks default to Ed25519-SW. Signing provenance and local file integrity
cannot establish hardware attestation, factuality, server identity, peer
review, human approval or the elapsed time of a run.

A redacted list omits the full collection. Its DOI labels alone are unverified.
With a bundle, each selected source's digest can be reconstructed from its
approved fields, locator and provider hash. When all retrieved rows were
selected, the checker also reconstructs the ordered collection commitment,
including provider counts and the retrieval timestamp. The index response cannot
be independently reread without retaining the full provider payload.
"""
import argparse
from datetime import date, datetime, timezone
from io import BytesIO
import json
import os
from pathlib import Path
import re
import sys
from urllib.parse import urlencode
from zipfile import BadZipFile, ZIP_STORED, ZipFile

from cryptography.exceptions import InvalidSignature

if __package__:
    from . import check_work as work
else:
    import check_work as work
from receipt_verifier.verify import Frontier

require, digest, parse, binary = work.require, work.digest, work.parse, work.binary
OUTPUTS = ["Study.pdf", "Briefing.pptx", "Evidence.xlsx"]
PROVIDERS = ["Crossref", "OpenAlex"]
BUNDLE_POLICY = digest(b"research.bundle.v1/offline/selected-evidence/three-local-files")
SOURCE_POLICY = digest(b"scholar-index-v1/abstract-only/public-https/no-follow/no-credentials/no-model")
RUN = re.compile("[a-f0-9]{32}")
DOI = re.compile(r"10\.[0-9]{4,9}/[a-z0-9._;()/:+-]+")
SOURCE = "id title authors year venue doi url provider kind excerpt digest"
INVISIBLE = re.compile(r"[\x00-\x1f\x7f-\x9f\u061c\u200b-\u200f\u2028-\u202e\u2060-\u206f\ufeff]")


def encode(data):
    return json.dumps(data, ensure_ascii=False, separators=(",", ":")).encode("utf-8")


def fields(obj, names):
    require(type(obj) is dict and set(obj) == set(names.split()), "unexpected object fields")


def integer(n, low, high):
    require(type(n) is int and low <= n <= high, "integer outside profile")


def text(s, limit, optional=False):
    require(type(s) is str and len(s) <= limit and not INVISIBLE.search(s)
            and (optional or s.strip()), "invalid display text")
    s.encode("utf-8")


def directory(folder):
    raw = os.fspath(folder)
    require(not raw.startswith(("//", "\\\\")) and ".." not in Path(raw).parts, "unsafe directory path")
    path = Path(raw).absolute()
    if os.name == "nt":
        import ctypes
        require(re.fullmatch(r"[A-Za-z]:", path.drive)
                and ctypes.windll.kernel32.GetDriveTypeW(path.anchor) == 3,
                "a local fixed disk is required")
    work.safe_directory(path)
    return path


def load(path, limit):
    require(path.lstat().st_nlink == 1, "aliased file")
    return work.load(path, limit)


def external(path, folder):
    raw = os.fspath(path)
    require(not raw.startswith(("//", "\\\\")), "unsafe external pin")
    pin = Path(raw)
    require(pin.name and ":" not in pin.name, "invalid pin name")
    pin = directory(pin.parent) / pin.name
    require(not pin.is_relative_to(folder), "pin must be independent")
    return parse(load(pin, 16384))


def inventory(folder, expected):
    remaining = set(expected)
    for child in folder.iterdir():
        require(child.name in remaining, "unexpected file")
        remaining.remove(child.name)
    require(not remaining, "missing file")


def anchor(a, count, schemas, *, algorithm=work.SOFTWARE):
    require(schemas["anchor"].is_valid(a), "invalid anchor")
    integer(a["v"], 1, 1)
    integer(a["count"], count, count)
    require(RUN.fullmatch(a["run"]), "invalid run identifier")
    work.pinned_checker(algorithm, a["public_key"])
    for key in ("nonce", "final_hash"):
        binary(a[key], 32)


def ledger(data, a, plan, policy, schemas, *, algorithm=work.SOFTWARE):
    """Validate the same envelope bytes used for subsequent typed edge checks."""
    require(data.endswith(b"\n") and data.count(b"\n") == a["count"], "wrong receipt count")
    check = work.pinned_checker(algorithm, a["public_key"])
    tree = Frontier()
    previous = "0" * 64
    steps = []
    for i, line in enumerate(data[:-1].split(b"\n")):
        require(0 < len(line) <= 35000, "invalid line size")
        env = parse(line)
        require(schemas["envelope"].is_valid(env) and env["alg"] == algorithm
                and env["public_key"] == a["public_key"], "untrusted envelope")
        raw = binary(env["body"])
        try:
            check(binary(env["signature"], 64), raw)
        except InvalidSignature as exc:
            raise work.Rejected("receipt signature mismatch") from exc
        body = parse(raw)
        require(schemas["receipt"].is_valid(body), "invalid receipt")
        integer(body["seq"], i, i)
        integer(body["v"], 1, 1)
        require(body["run"] == a["run"] and body["nonce"] == a["nonce"]
                and body["previous"] == previous and body["policy_proof"] == policy
                and body["plan_hash"] == plan and body["rollback_pointer"] == "none"
                and len(body["tool_invocations"]) == 1, "receipt scope mismatch")
        before, after = body["pre_state_hash"], body["post_state_hash"]
        binary(before, 32)
        require(tree.add(binary(after, 32)).hex() == body["merkle_root"], "incorrect Merkle root")
        steps.append((body["tool_invocations"][0], body["status"], before, after))
        previous = digest(raw)
    require(previous == a["final_hash"], "wrong terminal hash")
    return steps


def identifier(doi):
    require(type(doi) is str and DOI.fullmatch(doi) and len(doi) <= 200
            and ".." not in doi and all(x not in ("", ".") for x in doi.split("/")),
            "invalid DOI")


def brief_check(brief, ids):
    fields(brief, "topic date requested sources findings cautions")
    text(brief["topic"], 120)
    integer(brief["requested"], 1, 60)
    text(brief["date"], 10)
    require(date.fromisoformat(brief["date"]).isoformat() == brief["date"], "invalid report date")
    rows = brief["sources"]
    require(type(ids) is list and type(rows) is list and 1 <= len(ids) == len(rows) <= 60,
            "invalid source count")
    for n in ids:
        integer(n, 1, brief["requested"])
    require(ids == sorted(set(ids)), "duplicate or unordered citation IDs")
    dois = set()
    for n, row in zip(ids, rows):
        fields(row, SOURCE)
        integer(row["id"], n, n)
        identifier(row["doi"])
        require(row["doi"] not in dois and row["url"] == "https://doi.org/" + row["doi"],
                "duplicate or mismatched citation")
        dois.add(row["doi"])
        text(row["title"], 480)
        text(row["venue"], 240, optional=True)
        text(row["authors"], 520)
        integer(row["year"], 0, 2100)
        require(row["year"] == 0 or row["year"] >= 1450, "invalid publication year")
        require(row["provider"] in PROVIDERS and row["kind"] in ("abstract", "metadata"),
                "unexpected source type")
        text(row["excerpt"], 240, optional=True)
        require(len(row["excerpt"].split()) <= 22 and
                ((row["kind"] == "abstract" and row["excerpt"].strip()) or
                 (row["kind"] == "metadata" and row["excerpt"] == "")), "invalid excerpt")
        binary(row["digest"], 32)
    findings, cautions = brief["findings"], brief["cautions"]
    require(type(findings) is list and len(findings) <= 6
            and type(cautions) is list and len(cautions) <= 4, "report bounds exceeded")
    for finding in findings:
        fields(finding, "title text citations")
        text(finding["title"], 70)
        text(finding["text"], 280)
        refs = finding["citations"]
        require(type(refs) is list and 1 <= len(refs) <= 5
                and all(type(k) is int and k in ids for k in refs)
                and len(set(refs)) == len(refs), "unknown or repeated citation")
    for note in cautions:
        text(note, 200)


def requests(topic, requested):
    # Reconstruct the two exact URLs as bytes only. No DNS or HTTP client.
    size = str(max(12, min(100, requested * 3)))
    params = [
        ("https://api.crossref.org/works?", [
            ("query.bibliographic", topic), ("filter", "has-abstract:true"), ("rows", size),
            ("select", "DOI,title,author,issued,container-title,abstract,type,update-to,updated-by")]),
        ("https://api.openalex.org/works?", [
            ("search", topic), ("filter", "has_abstract:true,is_retracted:false"), ("per_page", size),
            ("select", "id,doi,title,publication_year,authorships,primary_location,abstract_inverted_index,type,is_retracted")]),
    ]
    return [digest((host + urlencode(pairs)).encode()) for host, pairs in params]


def project(row, locator, provider_hash):
    require(all(row[k] == locator[k] for k in ("id", "doi", "kind", "digest", "provider")),
            "citation changed after acquisition")
    ordered = {key: row[key] for key in SOURCE.split()[:-1]}
    ordered.update(locator=locator["locator"], digest="")
    require(digest(encode(["research-source/v1", provider_hash, ordered])) == row["digest"],
            "source evidence differs from its locator")
    ordered["digest"] = row["digest"]
    return ordered


def verify_sources(folder, trusted_anchor, brief=None, *, algorithm=work.SOFTWARE, queue_source=False):
    folder = directory(folder)
    expected = {"locators.json", "receipts.jsonl"}
    if queue_source:
        expected.add("anchor.json")
    inventory(folder, expected)
    doc = parse(load(folder / "locators.json", 131072))
    fields(doc, "anchor providers retrieved_utc_ms topic requested abstracts metadata_only complete locators note")
    schemas = work.validators()
    a = trusted_anchor
    anchor(a, 5, schemas, algorithm=algorithm)
    if queue_source:
        local = parse(load(folder / "anchor.json", 4096))
        anchor(local, 5, schemas, algorithm=algorithm)
        require(local == a, "wrong collection anchor")
    anchor(doc["anchor"], 5, schemas, algorithm=algorithm)
    require(doc["anchor"] == a, "unexpected source anchor")
    text(doc["topic"], 120)
    integer(doc["requested"], 1, 60)
    integer(doc["retrieved_utc_ms"], 1, 253402300799999)
    for k in ("abstracts", "metadata_only"):
        integer(doc[k], 0, doc["requested"])
    require(type(doc["complete"]) is bool and doc["complete"] == (doc["abstracts"] == doc["requested"]),
            "inconsistent source count")
    inputs = requests(doc["topic"], doc["requested"])
    plan = digest(encode(["research/v1", a["run"], doc["topic"], doc["requested"], inputs]))
    steps = ledger(load(folder / "receipts.jsonl", 65536), a, plan, SOURCE_POLICY, schemas,
                   algorithm=algorithm)
    providers = doc["providers"]
    require(type(providers) is list and len(providers) == 2, "wrong provider roster")
    for i, (name, item) in enumerate(zip(PROVIDERS, providers)):
        fields(item, "name status returned hash")
        integer(item["returned"], 0, 100)
        require(item["name"] == name and item["status"] in ("read", "failed"), "wrong provider")
        if item["status"] == "read":
            binary(item["hash"], 32)
            response = item["hash"]
            state = "observed"
        else:
            require(item["returned"] == 0 and item["hash"] == "", "failed index supplied records")
            response = digest(b"index unavailable")
            state = "failed"
        require(steps[i] == (f"research.{name}.get", "prepared", plan, inputs[i])
                and steps[i+2] == (f"research.{name}.index", state, inputs[i], response),
                "wrong index branch")
    require(steps[4][:3] == ("research.collection", "observed" if doc["complete"] else "failed", plan),
            "wrong acquisition outcome")
    locators = doc["locators"]
    require(type(locators) is list and len(locators) == doc["abstracts"] + doc["metadata_only"]
            and len(locators) <= doc["requested"], "locator count mismatch")
    seen, pointers = set(), set()
    for n, hint in enumerate(locators, 1):
        fields(hint, "id provider doi kind locator digest")
        integer(hint["id"], n, n)
        identifier(hint["doi"])
        binary(hint["digest"], 32)
        require(hint["provider"] in PROVIDERS and
                hint["kind"] == ("abstract" if n <= doc["abstracts"] else "metadata"), "locator type")
        idx = PROVIDERS.index(hint["provider"])
        text(hint["locator"], 32)
        prefix = ["/message/items/", "/results/"][idx]
        pointer = re.fullmatch(prefix + r"(0|[1-9][0-9]?)", hint["locator"])
        require(pointer and int(pointer[1]) < providers[idx]["returned"] and
                hint["locator"] not in pointers and hint["doi"] not in seen, "invalid or duplicate locator")
        pointers.add(hint["locator"])
        seen.add(hint["doi"])
    reconstructed = False
    projections = []
    if brief is not None:
        day = datetime.fromtimestamp(doc["retrieved_utc_ms"] // 1000, timezone.utc).date()
        require(brief["topic"] == doc["topic"] and brief["date"] == day.isoformat()
                and brief["requested"] == doc["requested"], "report scope mismatch")
        for row in brief["sources"]:
            require(row["id"] <= len(locators), "source missing from index map")
            hint = locators[row["id"]-1]
            projections.append(project(row, hint, providers[PROVIDERS.index(hint["provider"])]["hash"]))
        if len(projections) == len(locators):
            # Match Rust Collection::digest. Re-encode the typed structures in
            # declaration order, not the arbitrary input JSON object order.
            roster = [{k: p[k] for k in ("name", "status", "returned", "hash")} for p in providers]
            collection = ["research-collection/v1", a["run"], doc["topic"], doc["requested"],
                          doc["complete"], doc["abstracts"], doc["metadata_only"],
                          doc["retrieved_utc_ms"], roster, projections]
            require(digest(encode(collection)) == steps[4][3], "signed collection does not match evidence")
            reconstructed = True
    return dict(source_run=a["run"], source_receipts=5, source_chain_verified=True,
                algorithm=algorithm, hardware_attested=False,
                provider_response_hashes=[item["hash"] for item in providers],
                signed_collection_digest=steps[4][3], selected_projections_checked=len(projections),
                redacted_locator_count=len(locators), full_collection_reconstructed=reconstructed,
                raw_provider_responses_checked=False, answer_accuracy_checked=False)


def renderer(name, data):
    """Minimal container identity only. Never render, unzip or read embedded content."""
    if name == "Study.pdf":
        require(data.startswith(b"%PDF-") and data.rstrip().endswith(b"%%EOF"), "invalid study container")
        return
    require(data.startswith(b"PK\x03\x04") and data[-22:-18] == b"PK\x05\x06"
            and 2 <= int.from_bytes(data[-12:-10], "little") <= 256
            and data[-2:] == b"\0\0", "invalid Office container")
    expected = "ppt/presentation.xml" if name == "Briefing.pptx" else "xl/workbook.xml"
    try:
        with ZipFile(BytesIO(data)) as document:
            names = document.namelist()
            require(len(names) <= 256 and len(names) == len(set(names))
                    and "[Content_Types].xml" in names and expected in names, "wrong Office package")
            for item in names:
                if name == "Briefing.pptx" and item == "ppt/embeddings/Coverage.xlsx":
                    info = document.getinfo(item)
                    require(info.compress_type == ZIP_STORED and not info.flag_bits & 1
                            and 0 < info.file_size == info.compress_size <= 262144,
                            "invalid chart workbook")
                    renderer("Evidence.xlsx", document.read(info))
                    continue
                require(item.endswith((".xml", ".rels")) and not any(s in item for s in ("\\", ":", "\x00"))
                        and not any(p in ("", ".", "..") for p in item.split("/")), "unexpected ZIP name")
    except (BadZipFile, UnicodeError, NotImplementedError) as exc:
        raise work.Rejected("unreadable Office container") from exc


def verify(folder, pin_path, source_proof=None, *, commitments_only=False, algorithm=work.SOFTWARE):
    folder = directory(folder)
    pin = external(pin_path, folder)
    return _verify_manifest(folder, pin, source_proof, commitments_only=commitments_only, algorithm=algorithm)


def _verify_manifest(folder, pin, source_proof, *, algorithm, commitments_only=False, queue_terms=None):
    """Use only an external pin or the anchors and plan already authenticated in a queue."""
    fields(pin, "anchor source_anchor plan_hash")
    schemas = work.validators()
    a, source = pin["anchor"], pin["source_anchor"]
    anchor(a, 11, schemas, algorithm=algorithm)
    anchor(source, 5, schemas, algorithm=algorithm)
    require(a["run"] != source["run"] and a["nonce"] != source["nonce"]
            and a["public_key"] == source["public_key"], "wrong source signer or reused identity")
    expected = {"files.json", "receipts.jsonl", "anchor.json"}
    if not commitments_only:
        expected.update([*OUTPUTS, "plan.json"])
    inventory(folder, expected)
    disk_anchor = parse(load(folder / "anchor.json", 4096))
    anchor(disk_anchor, 11, schemas, algorithm=algorithm)
    require(disk_anchor == a, "wrong export anchor")
    plan_hash = pin["plan_hash"]
    binary(plan_hash, 32)
    if not commitments_only:
        raw = load(folder / "plan.json", 1024*1024)
        plan_hash = digest(raw)
        require(plan_hash == pin["plan_hash"], "approved plan changed")
        plan = parse(raw)
        fields(plan, "v run source_anchor ids brief outputs")
        integer(plan["v"], 1, 1)
        anchor(plan["source_anchor"], 5, schemas, algorithm=algorithm)
        require(plan["run"] == a["run"] and plan["source_anchor"] == source
                and plan["outputs"] == OUTPUTS, "wrong research export scope")
        brief_check(plan["brief"], plan["ids"])
        if queue_terms is not None:
            topic, count = queue_terms
            brief = plan["brief"]
            require(source_proof is not None and brief["topic"] == topic and brief["requested"] == count
                    and plan["ids"] == list(range(1, count + 1))
                    and all(row["kind"] == "abstract" for row in brief["sources"]),
                    "export did not use the full reviewed collection")
    steps = ledger(load(folder / "receipts.jsonl", 131072), a, plan_hash, BUNDLE_POLICY, schemas,
                   algorithm=algorithm)
    require(steps[0] == ("research.approve", "prepared", source["final_hash"], plan_hash),
            "missing approved source link")
    manifest = load(folder / "files.json", 4096)
    entries = parse(b'{"items":'+manifest+b'}')
    fields(entries, "items")
    entries = entries["items"]
    require(type(entries) is list and len(entries) == 3, "invalid file count")
    files = {}
    for name, item in zip(OUTPUTS, entries):
        fields(item, "name hash bytes")
        binary(item["hash"], 32)
        integer(item["bytes"], 1, 8*1024*1024)
        require(item["name"] == name, "unexpected output name")
        if not commitments_only:
            data = load(folder / name, item["bytes"])
            require(len(data) == item["bytes"] and digest(data) == item["hash"], "output bytes differ")
            renderer(name, data)
        files[name] = item["hash"]
    previous = plan_hash
    remaining = set(range(3))
    for i in range(1, 10, 3):
        match = re.fullmatch(r"research\.([012])\.render", steps[i][0])
        require(match and int(match[1]) in remaining, "missing or repeated renderer")
        slot = int(match[1])
        remaining.remove(slot)
        after = files[OUTPUTS[slot]]
        for j, (action, status) in enumerate((("render", "observed"), ("write", "prepared"),
                                              ("readback", "verified"))):
            require(steps[i+j] == (f"research.{slot}.{action}", status, previous, after),
                    "invalid export state transition")
            previous = after
    require(steps[-1] == ("research.finish", "verified", previous, digest(manifest)), "invalid final inventory")
    if commitments_only:
        result = dict(complete=False, commitments_verified=True, output_bytes_checked=False,
                      run=a["run"], source_run=source["run"], receipts=11, files=files,
                      algorithm=algorithm, hardware_attested=False,
                      source_chain_verified=False, plan_checked=False, answer_accuracy_checked=False)
        if source_proof is not None:
            result.update(verify_sources(source_proof, source, algorithm=algorithm))
        return result
    result = dict(complete=True, output_bytes_checked=True, plan_checked=True, run=a["run"], source_run=source["run"], receipts=11, files=files,
                  selected=len(plan["ids"]), source_chain_verified=False, hardware_attested=False, algorithm=algorithm,
                  answer_accuracy_checked=False, rendered_content_checked=False)
    if source_proof is not None:
        result.update(verify_sources(source_proof, source, plan["brief"], algorithm=algorithm,
                                     queue_source=queue_terms is not None))
        if queue_terms is not None:
            require(result["full_collection_reconstructed"], "incomplete queue source reconstruction")
    return result


def main():
    cli = argparse.ArgumentParser(description=__doc__)
    cli.add_argument("folder", nargs="?")
    cli.add_argument("pin", nargs="?")
    cli.add_argument("--source-proof")
    cli.add_argument("--source-pin")
    work.algorithm_arg(cli)
    cli.add_argument("--commitments-only", action="store_true",
                     help="Verify a redacted receipt set. Excludes the plan and document bytes.")
    args = cli.parse_args()
    try:
        if args.folder and args.pin and not args.source_pin:
            result = verify(args.folder, args.pin, args.source_proof, commitments_only=args.commitments_only,
                            algorithm=args.algorithm)
        elif not args.commitments_only and not args.folder and not args.pin and args.source_pin and args.source_proof:
            folder = directory(args.source_proof)
            result = verify_sources(folder, external(args.source_pin, folder), algorithm=args.algorithm)
        else:
            cli.error("provide an export and independent pin, or source proof and source pin")
    except work.Rejected as exc:
        sys.exit("Evidence rejected. " + str(exc))
    except (OSError, ValueError, TypeError, KeyError, OverflowError, RuntimeError):
        sys.exit("Evidence rejected. Unreadable or malformed input.")
    print(json.dumps(result, indent=2))


if __name__ == "__main__":
    main()
