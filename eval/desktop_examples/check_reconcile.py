# SPDX-License-Identifier: MIT
"""Offline check of a two-input local reconciliation. See RECONCILE.md for the trust boundary."""
import argparse
import base64
from collections import Counter
from io import BytesIO
import json
import os
from pathlib import Path
import re
import stat
import struct
import sys
from zipfile import BadZipFile, ZIP_STORED, ZipFile

if __package__:
    from . import check_research as core
else:
    import check_research as core

work = core.work
require, parse, digest, encode = core.require, core.parse, core.digest, core.encode
fields, integer = core.fields, core.integer
LIMIT = 4 * 1024 * 1024
FILES = ["Reconciliation.xlsx", "Brief.docx", "Follow-up.eml"]
POLICY = b"reconcile.v1/selected-inputs/two-private-readers/no-network/integer-cents/fresh-files/no-recipient/no-send"
READER = "46f11ee3123c0c96ac15a1ccfd45e3a39ca36ad87729eac0643893d67927dee3"
BOUNDARY = "29247709663267087a734ae9cc66819c2c1882ae609613e24509c343a00644bb"
TEMPLATES = "0665338d3aa198cdcbdfe52edad52df12b48d00e37bbe5d383ac95ca020244f1"
UPDATED = "c2d6b40f1979dbd2701b0b9448b7854e97b34c425180bff81701bc2faa9099ae"
BAD = "inconsistent reconciliation"
SERIES = ("statement", "ledger")


def sha(value):
    require(type(value) is str and re.fullmatch(r"[0-9a-f]{64}", value), BAD)
    return value


def independent(path, folder, limit):
    raw = os.fspath(path)
    p = Path(raw)
    require(not raw.startswith(("//", "\\\\")) and p.name and ":" not in p.name, BAD)
    p = core.directory(p.parent) / p.name
    require(not p.is_relative_to(folder), "expected an external file")
    return core.load(p, limit)


def cents(s):
    require(type(s) is str and re.fullmatch(r"-?(?:0|[1-9][0-9]{0,12})\.[0-9]{2}", s)
            and s != "-0.00", "invalid fixed-point amount")
    return int(s.replace(".", ""))


def amount(value):
    require(abs(value) <= 999_999_999_999_999, BAD)
    return ("-" if value < 0 else "") + "%d.%02d" % divmod(abs(value), 100)


def locate(kind, code):
    require(type(code) is str, BAD)
    if kind == "pdf":
        m = re.fullmatch(r"P([1-9][0-9]?):L([1-9][0-9]{0,3})", code)
        require(m and int(m[1]) <= 32 and 2 <= int(m[2]) <= 8192, BAD)
        return int(m[1]), int(m[2])
    m = re.fullmatch(r"R([1-9][0-9]{0,2})" if kind == "csv" else r"A([1-9][0-9]{0,2}):B\1", code)
    require(m, BAD)
    return 0, int(m[1])


def figures(v):
    rows, sources = v["rows"], v["sources"]
    require(type(rows) is list and 1 <= len(rows) <= 1000 and type(sources) is list and len(sources) == 2, BAD)
    for i, src in enumerate(sources):
        fields(src, "kind name hash bytes rows")
        sha(src["hash"])
        core.text(src["name"], 120)
        require(src["kind"] in ("csv", ("pdf", "xlsx")[i])
                and src["name"].lower().endswith("." + src["kind"])
                and not re.search(r'[\\/:*?<>"|]', src["name"]), BAD)
        integer(src["bytes"], 1, LIMIT)
        integer(src["rows"], 1, 500)
    totals = [0, 0]
    positions = [[], []]
    counts = Counter()
    last = ""
    for row in rows:
        fields(row, "reference statement ledger delta status")
        key = row["reference"]
        require(type(key) is str and re.fullmatch(r"[a-zA-Z0-9][A-Za-z0-9._-]{0,47}", key)
                and not re.search("_x[0-9a-f]{4}_", key, re.I) and key > last, BAD)
        last = key
        for slot, side in enumerate(SERIES):
            entries = row[side]
            require(type(entries) is list and len(entries) <= 500, BAD)
            prior = (-1, -1)
            for entry in entries:
                fields(entry, "at amount")
                here = locate(sources[slot]["kind"], entry["at"])
                require(here > prior, BAD)
                prior = here
                positions[slot].append(here)
                totals[slot] += cents(entry["amount"])
        a, b = row["statement"], row["ledger"]
        require(a or b, BAD)
        delta = None
        if max(len(a), len(b)) > 1:
            label = "duplicate"
        elif not a or not b:
            label = "statement_only" if a else "ledger_only"
        else:
            delta = amount(cents(a[0]["amount"]) - cents(b[0]["amount"]))
            label = "matched" if delta == "0.00" else "variance"
        require(row["status"] == label and row["delta"] == delta, BAD)
        counts[label] += 1
    for src, group in zip(sources, positions):
        require(len(group) == len(set(group)) == src["rows"], BAD)
        if src["kind"] == "pdf":
            pages = {p for p, _ in group}
            require(pages == set(range(1, max(pages)+1)), BAD)
        else:
            require(sorted(i for _, i in group) == list(range(2, len(group)+2)), BAD)
    summary = dict(statement=amount(totals[0]), ledger=amount(totals[1]), delta=amount(totals[0]-totals[1]),
                   matched=counts["matched"], exceptions=len(rows)-counts["matched"])
    require(encode(v["totals"]) == encode(summary), "misstated totals")
    return counts


def examples(v):
    lines = []
    for issue in ["variance", "duplicate", "statement_only", "ledger_only"]:
        for n, row in enumerate(v["rows"], 2):
            if issue != row["status"]:
                continue
            left, right = row["statement"], row["ledger"]
            c = v["currency"]
            if issue == "variance":
                msg = f"Statement {left[0]['amount']} vs ledger {right[0]['amount']} {c}. Difference {row['delta']} {c}."
            elif issue == "duplicate":
                msg = f"Repeated reference. Statement entries   {len(left)}    Ledger entries   {len(right)}"
            elif left:
                msg = f"The ledger has no matching entry for {c} {left[0]['amount']}."
            else:
                msg = f"The statement has no matching entry for {c} {right[0]['amount']}."
            lines.append(f"Row {n}   ·   {msg}")
            break
    return lines


def narrative(v, counts, modern):
    t, c = v["totals"], v["currency"]
    heading = f"Matched   {t['matched']} of {len(v['rows'])}     ·     Review   {t['exceptions']}"
    action = ("Resolve the exceptions in the comparison sheet before closing the review. "
              "Check duplicates against the source rows. Offsetting differences can produce a zero net balance."
              if t["exceptions"] else
              "All extracted references agree. Confirm the coverage and currency against the originals before closing the review.")
    subject = "Statement and ledger review"
    paragraphs = [
        subject, heading,
        f"Statement   {c} {t['statement']}\nLedger   {c} {t['ledger']}\nDifference   {c} {t['delta']}",
        f"Amount differences   {counts['variance']}     ·     Duplicate references   {counts['duplicate']}\n"
        f"Statement only   {counts['statement_only']}     ·     Ledger only   {counts['ledger_only']}",
        action,
        "Method\nThe difference is statement minus ledger. Totals include every extracted entry. "
        "Rows match by exact reference and amount. Missing or repeated references have no row difference. "
        "The comparison uses the selected currency without conversion. Check extracted text against visible source pages."
    ]
    if modern and t["exceptions"]:
        paragraphs.insert(4, "Review examples from the comparison sheet\n" + "\n".join(examples(v)))
    body = (f"Hello,\n\nWe compared the statement with the ledger. The statement total minus the ledger total is {c} "
            f"{t['delta']}.\n\n{heading}\n\n{action}\n\nPlease confirm the figures against the original records. Thank you.")
    return "\n\n".join(paragraphs), "Subject: " + subject + "\n\n" + body


def email_file(preview):
    subject, body = preview.split("\n\n", 1)
    name = base64.b64encode(subject.removeprefix("Subject: ").encode())
    payload = base64.b64encode(body.replace("\n", "\r\n").encode())
    # Exact header and payload comparison also rejects Bcc, folded recipients and multipart bodies.
    return (b"X-Unsent: 1\r\nSubject: =?UTF-8?B?" + name +
            b"?=\r\nMIME-Version: 1.0\r\nContent-Type: text/plain; charset=UTF-8\r\nContent-Transfer-Encoding: base64\r\n\r\n" +
            b"".join(payload[i:i+76]+b"\r\n" for i in range(0, len(payload), 76)))


def cell_row(index, values, styles, modern):
    height = (28 if index == 1 else 24) if modern else 21
    xml = [f'<row r="{index}" ht="{height}" customHeight="1">']
    for letter, val, style in zip("ABCDE"[:len(values)], values, styles, strict=True):
        if val is None:
            if modern == 3:
                xml.append(f'<c r="{letter}{index}" s="{style}"/>')
            continue
        if style in ("2", "4"):
            cents(val)
            cell = f't="n"><v>{val}</v>'
        else:
            require(not re.search("[<>&]", val), BAD)
            cell = f't="inlineStr"><is><t>{val}</t></is>'
        xml.append(f'<c r="{letter}{index}" s="{style}" {cell}</c>')
    return "".join(xml) + "</row>"


def parts(v, modern):
    # Trusted layouts have static relationships and style parts. Rebuild every
    # variable cell and Word paragraph. No XML from an artifact is executed.
    raw = (Path(__file__).with_name("reconcile_templates.json")).read_bytes().replace(b"\r\n", b"\n")
    require(digest(raw) == TEMPLATES, "template mismatch")
    layout = parse(raw)
    book, doc = layout["book"], layout["doc"]
    if modern:
        raw = (Path(__file__).with_name("reconcile_layout_v2.json")).read_bytes().replace(b"\r\n", b"\n")
        require(digest(raw) == UPDATED, "layout mismatch")
        updated = parse(raw)
        book["xl/styles.xml"] = updated["styles"]
        width = max(28, max(len(q["reference"])*2+5 for q in v["rows"]))
        layout["sheet_start"] = updated["sheet_start"].replace("@WIDTH@", str(width))
        snippets = examples(v)
        layout["word"] = updated["word"].replace("@DETAILS@", (updated["heading"] +
            updated["item"] * len(snippets)) if snippets else "")
    fields_xml = layout["word"].split("@VALUE@")
    lines = [q for q in v["brief"].splitlines() if q]
    require(len(fields_xml) == len(lines)+1, BAD)
    doc["word/document.xml"] = "".join(p+x for p,x in zip(fields_xml, lines+[""], strict=True))
    c, t = v["currency"], v["totals"]
    main = [layout["sheet_start"], cell_row(1, ("Reference", f"Statement · {c}", f"Ledger · {c}", "Difference", "Status"),
                                           "17771" if modern else "11111", modern)]
    audit = [layout["sheet_start"], cell_row(1, ("Reference", "Source", "Location", f"Amount · {c}"),
                                            "1117" if modern else "1111", modern)]
    for i, row in enumerate(v["rows"], 2):
        key, status = row["reference"], row["status"]
        cells = [key]
        for side in SERIES:
            entries = row[side]
            cells.append(entries[0]["amount"] if entries and status != "duplicate" else None)
            for item in entries:
                audit.append(cell_row(len(audit), (key, side.title(), item["at"], item["amount"]), "0002", modern))
        cells.extend([row["delta"], status.replace("_"," ")])
        main.append(cell_row(i, cells, ("02226" if modern else "02220") if status == "matched" else "02223", modern))
    main.append(cell_row(len(v["rows"])+3, ("All source entries", t["statement"], t["ledger"], t["delta"],
                                            "Review   "+str(t["exceptions"])), "54445" if modern else "12221", modern))
    for n, lines, span in [(1, main, "E"+str(len(v["rows"])+1)), (2, audit, "D"+str(len(audit)-1))]:
        book[f"xl/worksheets/sheet{n}.xml"] = "".join(lines)+f'</sheetData><autoFilter ref="A1:{span}"/></worksheet>'
    return book, doc


def package(data, expected):
    require(data[:4] == b"PK\x03\x04" and data[-22:-18] == b"PK\x05\x06" and data[-2:] == b"\0\0", BAD)
    with ZipFile(BytesIO(data)) as z:
        require(not z.comment and len(z.infolist()) == len(expected) and set(z.namelist()) == set(expected), BAD)
        offset = 0
        for item in z.infolist():
            plain = expected[item.filename].encode()
            require(item.header_offset == offset and item.orig_filename == item.filename and not item.extra
                    and not item.comment and item.flag_bits == 0 and item.compress_type == ZIP_STORED
                    and not stat.S_ISLNK(item.external_attr >> 16) and item.file_size == item.compress_size == len(plain), BAD)
            # Match both the local and central directory. Disallow hidden data
            # descriptors, noncanonical duplicate members and archive padding.
            head = struct.unpack_from("<4s5H3I2H", data, offset)
            require(head[0] == b"PK\x03\x04" and head[2:4] == (0, 0)
                    and head[6:] == (item.CRC, len(plain), len(plain), len(item.filename), 0), BAD)
            require(z.read(item) == plain, "unexpected Office content")
            offset += 30 + len(item.filename) + len(plain)
        require(offset == z.start_dir and offset + sum(46+len(n) for n in expected) + 22 == len(data), BAD)


def trace(steps, plan, approval, files, file_hash):
    expected = []
    state = digest(b"reconcile.v1")

    def add(tool, status, after):
        nonlocal state
        expected.append(("reconcile."+tool, status, state, after))
        state = after

    add("approve", "prepared", approval)
    for label, checksum in zip(SERIES, plan["source_hashes"], strict=True):
        add(label, "verified", checksum)
    add("rows", "observed", plan["rows_hash"])
    remaining = set(range(3))
    for start in (4, 7, 10):
        match = re.fullmatch(r"reconcile\.([0-2])\.render", steps[start][0])
        require(match and int(match[1]) in remaining, "duplicate or missing renderer")
        index = int(match[1])
        remaining.remove(index)
        for suffix, status in (("render","observed"), ("write","prepared"), ("readback","verified")):
            add(f"{index}.{suffix}", status, files[index]["hash"])
    add("unsent", "verified", file_hash)
    require(expected == steps, "invalid receipt sequence")


def verify(folder, pin_path, view_path, *, statement=None, ledger=None, algorithm=work.SOFTWARE):
    folder = core.directory(folder)
    core.inventory(folder, [*FILES, "plan.json", "files.json", "anchor.json", "receipts.jsonl"])
    pin = core.external(pin_path, folder)
    fields(pin, "anchor approval view_sha256")
    anchor, approval = pin["anchor"], sha(pin["approval"])
    schemas = work.validators()
    core.anchor(anchor, 14, schemas, algorithm=algorithm)
    stored_anchor = parse(core.load(folder/"anchor.json", 4096))
    core.anchor(stored_anchor, 14, schemas, algorithm=algorithm)
    require(stored_anchor == anchor, BAD)
    raw = core.load(folder/"plan.json", 16384)
    require(digest(raw) == approval, "plan changed")
    plan = parse(raw)
    modern = "renderer" in plan
    fields(plan, "v run view_hash source_hashes rows_hash guest_hash policy reader boundary files expires_utc_ms" +
           (" renderer" if modern else ""))
    if modern:
        require(plan["renderer"] in ("reconcile.ooxml.v2","reconcile.ooxml.v3"), BAD)
        modern = int(plan["renderer"][-1])
    integer(plan["v"], 1, 1)
    integer(plan["expires_utc_ms"], 1, 2**63-1)
    sha(plan["guest_hash"])
    require(plan["run"] == anchor["run"] and plan["files"] == FILES and plan["policy"] == digest(POLICY), BAD)
    require(plan["boundary"] == BOUNDARY and plan["reader"] in {
        READER, "775a7ecbad69328b7c70df13d5380271b65ef65ef665d337fad0fd3c0bb5c4f7"
    }, "unsupported reader build")
    view = parse(independent(view_path, folder, LIMIT))
    if "approval" in view:
        require(view.pop("approval") == approval, BAD)
    fields(view, "run expires_utc_ms decimal currency sources rows totals brief email files")
    require(digest(encode(view)) == pin["view_sha256"] == plan["view_hash"] and
            digest(encode(view["rows"])) == plan["rows_hash"], "untrusted review")
    require(all(plan[k] == view[k] for k in ("run", "expires_utc_ms", "files")), BAD)
    require(view["decimal"] in ("dot", "comma") and
            view["currency"] in ("USD", "EUR", "GBP", "CAD", "AUD", "CHF", "ALL"), BAD)
    counts = figures(view)
    require(plan["source_hashes"] == [src["hash"] for src in view["sources"]], BAD)
    require((statement is None) == (ledger is None), "supply both original files or neither")
    if statement is not None:
        for src, path in zip(view["sources"], (statement, ledger), strict=True):
            data = independent(path, folder, LIMIT)
            require(len(data) == src["bytes"] and digest(data) == src["hash"], "source bytes changed")
    require((view["brief"], view["email"]) == narrative(view, counts, modern), "unexpected message or summary")
    raw_files = core.load(folder/"files.json", 4096)
    files = parse(b'{"items":' + raw_files + b'}')["items"]
    require(type(files) is list and len(files) == 3 and encode(files) == raw_files, BAD)
    for item, name in zip(files, FILES, strict=True):
        fields(item, "name hash bytes")
        require(item["name"] == name, BAD)
        sha(item["hash"])
        integer(item["bytes"], 1, LIMIT)
    steps = core.ledger(core.load(folder/"receipts.jsonl", 65536), anchor, approval,
                        digest(POLICY), schemas, algorithm=algorithm)
    trace(steps, plan, approval, files, digest(raw_files))
    packages = parts(view, modern)
    for index, item in enumerate(files):
        artifact = core.load(folder/FILES[index], LIMIT)
        require(digest(artifact) == item["hash"] and len(artifact) == item["bytes"], "artifact changed")
        if index < 2:
            package(artifact, packages[index])
        else:
            require(artifact == email_file(view["email"]), "not a recipient-free unsent draft")
    return dict(verified=True, algorithm=algorithm, records=anchor["count"], final_hash=anchor["final_hash"],
                references=len(view["rows"]), exceptions=view["totals"]["exceptions"], mail="unsent",
                source_bytes_checked=statement is not None, extraction_replayed=False,
                office_executed_by_verifier=False, hardware_attested=False)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    for field in ("folder", "pin", "view"):
        parser.add_argument(field)
    parser.add_argument("--statement")
    parser.add_argument("--ledger")
    work.algorithm_arg(parser)
    args = parser.parse_args()
    try:
        print(json.dumps(verify(args.folder, args.pin, args.view, statement=args.statement,
                                ledger=args.ledger, algorithm=args.algorithm)))
    except (work.Rejected, OSError, ValueError, TypeError, KeyError, IndexError,
            RecursionError, OverflowError, BadZipFile, struct.error, RuntimeError):
        print("Rejected reconciliation evidence.", file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main())
