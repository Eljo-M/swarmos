# SPDX-License-Identifier: MIT
# Copyright (c) 2026 Eljo Mustafaj <mustafajeljo@gmail.com>
"""Check the recorded mixed17 question and three matched jobs against the pinned exchange."""

import argparse
import csv
from hashlib import sha256
import json
from pathlib import Path
from tempfile import TemporaryDirectory

if __package__:
    from .bundle import CSV_LIMIT, inspect, profile, read, require
else:
    from bundle import CSV_LIMIT, inspect, profile, read, require


PIN = "c491f5a78deaa4e34c5707dcc1f93bf5c6c25e1a76b2f5e0d94ed79cc082b871"
FIXTURE = Path(__file__).resolve().parents[1] / "desktop_examples" / "mixed17"


def commitments(chains, name):
    """Read the relevant post-state commitments from the already verified local copy."""
    stream = read(chains / name / "receipts.jsonl", 4 * 1024 * 1024)
    result = {}
    for line in stream.splitlines():
        row = json.loads(bytes.fromhex(json.loads(line)["body"]))
        if row["status"] == "verified":
            result[row["tool_invocations"][0]] = row["post_state_hash"]
    return result


def check(directory):
    chains, outputs = directory / "chains", directory / "outputs"
    source = directory / "source.csv.txt"
    table = profile(read(source, CSV_LIMIT))
    require((table["rows"], len(table["columns"])) == (3, 4), "unexpected table shape")
    column = table["columns"][1]
    require(column == dict(blank=1, numeric=2, total="0.30"), "unexpected second column")
    answer = f"In column 2, {column['blank']} row has a blank value and the sum is {column['total']}."
    jobs = [
        ("Analyst", "Report the exact sum for column 2", "sum", column["total"]),
        ("Auditor", "Check missing values in column 2", "blank values", column["blank"]),
        ("Analyst", "Count numeric values in column 2", "numeric values", column["numeric"]),
    ]
    roster = [dict(role=role, task=task, output="") for role, task, _, _ in jobs]
    with TemporaryDirectory() as tmp:
        assignments = Path(tmp) / "assignments.json"
        expected = Path(tmp) / "answer.txt"
        assignments.write_bytes(json.dumps(roster, separators=(",", ":")).encode())
        expected.write_bytes(answer.encode())
        result = inspect(chains, PIN, [item["role"] for item in roster], source,
                         version="team-v2", assignments=assignments, expected_answer=expected,
                         project=outputs, replay=directory / "desktop.json")

    require((result["records"], result["chains"], result["native_events_checked"]) == (70, 7, 18),
            "incomplete mixed run")
    chat = commitments(chains, "chat")
    require(read(outputs / "Answer.txt", 16000) == answer.encode(), "wrong exported answer")
    require(chat.get("answer.csv") == sha256(answer.encode()).hexdigest(), "wrong checked answer")
    for i, (role, _, label, value) in enumerate(jobs, 1):
        agent = f"agent{i}"
        note = f"Column 2 · {label}: {value}.".encode()
        require(read(outputs / f"{i:02d}-{role}.txt", 16000) == note
                and chat.get(agent + ".compute") == sha256(note).hexdigest(),
                "wrong specialist output")
        # The guest writer appends one LF to its report. The note export does not.
        require(commitments(chains, agent).get("report.readback") == sha256(note + b"\n").hexdigest(),
                "wrong editor report")
    require(read(outputs / "Agent-3.txt", 16000) == read(outputs / "03-Analyst.txt", 16000),
            "native note differs from checked output")
    return dict(result, mixed17_answer_recomputed=True, checked_contributions=len(jobs),
                editor_reports_matched=len(jobs))


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("directory", type=Path, nargs="?", default=FIXTURE)
    try:
        print(json.dumps(check(parser.parse_args().directory), sort_keys=True))
    except (OSError, ValueError, csv.Error, RecursionError) as error:
        parser.exit(1, f"mixed17 verification failed: {error}\n")
