# SPDX-License-Identifier: MIT
# Copyright (c) 2026 Eljo Mustafaj <mustafajeljo@gmail.com>
"""Offline desktop team bundle profile. The fixed-role v1 profile stays independent."""

import argparse
import csv
from hashlib import sha256
from io import BytesIO
import json
from pathlib import Path
import re
import stat

if __package__:
    from .facts import CSV_LIMIT, profile, summary
    from .verify import Rejected, parse, require, verify
else:
    from facts import CSV_LIMIT, profile, summary
    from verify import Rejected, parse, require, verify

ROLES = set("Analyst Auditor Designer Engineer Strategist Editor Critic Planner Architect "
            "Researcher Teacher Tester Writer Economist Organizer Translator".split())
ANCHOR = set("v run nonce public_key final_hash count".split())
EXPORT_POLICY = sha256(b"user-approved-new-text-files").hexdigest()
AGENTS = [f"agent{i}" for i in range(1, 5)]


def regular(path, directory=False):
    info = path.lstat()
    require(not (getattr(info, "st_file_attributes", 0) & stat.FILE_ATTRIBUTE_REPARSE_POINT)
            and (stat.S_ISDIR if directory else stat.S_ISREG)(info.st_mode),
            "expected a plain directory or file")


def read(path, limit):
    regular(path)
    with path.open("rb") as stream:
        data = stream.read(limit + 1)
    require(0 < len(data) <= limit, "empty or oversized input")
    return data


def manifest(anchors):
    # This exchange hashes the original anchor bytes, in path order, with
    # an uppercase hex digest and a CRLF after every entry including the last.
    rows = [sha256(anchors[k]).hexdigest().upper() + "\r\n" for k in sorted(anchors)]
    return sha256("".join(rows).encode("ascii")).hexdigest()


def steps(rows):
    require(rows and all(len(r["tool_invocations"]) == 1 and r["rollback_pointer"] == "none"
                         and r["policy_proof"] == rows[0]["policy_proof"] for r in rows),
            "tool, rollback or policy mismatch")
    return [(r["tool_invocations"][0], r["status"]) for r in rows]


def chat_outputs(rows, count):
    require(0 <= count <= 4, "invalid team size")
    ops = steps(rows)
    require(rows[0]["plan_hash"] == rows[0]["pre_state_hash"], "chat initial state")
    # A planner may make one correction. Solo requests skip planning entirely.
    pos = len(ops) - 2 * count - 2
    require(pos in ((2, 4) if count else (0, 2, 4)) and
            ops[:pos] == [("team.request", "prepared"), ("team.plan", "observed")] * (pos // 2),
            "planner trace mismatch")
    require(all(r["post_state_hash"] != sha256(b"").hexdigest() for r in rows),
            "empty request or reply")
    if pos == 4:
        require(all(rows[i]["post_state_hash"] != rows[i+2]["post_state_hash"] for i in (0, 1)),
                "repeated planner attempt")
    outputs = {}
    for start in range(0, count, 2):
        batch = AGENTS[start:min(count, start + 2)]
        end = pos + len(batch)
        require(ops[pos:end] == [(a + ".request", "prepared") for a in batch],
                "dispatch order mismatch")
        pos = end + len(batch)
        require(sorted(ops[end:pos]) == [(a + ".answer", "observed") for a in batch],
                "missing or duplicate completion")
        for (tool, _), row in zip(ops[end:pos], rows[end:pos]):
            outputs[tool.split(".")[0]] = row["post_state_hash"]
    require(ops[pos:] == [("answer.request", "prepared"), ("answer.complete", "observed")],
            "missing final answer")
    return [rows[-1]["post_state_hash"]] + [outputs[a] for a in AGENTS[:count]]


def exports(rows, terminal, outputs):
    ops = steps(rows)
    require(len(rows) == len(outputs) * 2 and rows[0]["policy_proof"] == EXPORT_POLICY
            and rows[0]["plan_hash"] == rows[0]["pre_state_hash"] == terminal,
            "wrong export origin")
    roles = []
    for i, digest in enumerate(outputs):
        name = ops[2*i][0][5:]
        if i:
            match = re.fullmatch(f"{i:02d}-([A-Za-z]+)[.]txt", name)
            require(match and match[1] in ROLES, "invalid note role")
            roles.append(match[1])
        else:
            require(name == "Answer.txt", "missing answer file")
        require(ops[2*i:2*i+2] == [("save." + name, "prepared"), ("readback." + name, "verified")]
                and rows[2*i]["post_state_hash"] == rows[2*i+1]["post_state_hash"] == digest,
                "note verification mismatch")
    return roles


def editor(rows, agent, digest):
    ops = steps(rows)
    prefix = "x11." + agent + "."
    actions = ["focus", "click"] + ["type"] * (len(ops)-6) + ["write", "verified"]
    require(7 <= len(ops) <= 26 and rows[0]["pre_state_hash"] == digest
            and ops[:-2] == [(prefix + a, "observed") for a in actions]
            and ops[-2:] == [("report.copy", "prepared"), ("report.readback", "verified")]
            and rows[-2]["pre_state_hash"] == rows[-2]["post_state_hash"],
            "editor input or action mismatch")


def desktop(rows, roles):
    ops = steps(rows)
    require(ops[0] == ("host.start", "prepared") and
            rows[0]["plan_hash"] == rows[0]["pre_state_hash"] == rows[0]["post_state_hash"],
            "invalid desktop start")
    traces = {f"windows.{i}.{role}": [] for i, role in enumerate(roles or ["Assistant"])}
    for tool, status in ops[1:]:
        name, _, action = tool.rpartition(".")
        require(name in traces, "unexpected desktop target")
        traces[name].append((action, status))
    for trace in traces.values():
        require(3 <= len(trace) <= 26 and trace == [("open", "observed")] +
                [("insert", "observed")] * (len(trace)-2) + [("save", "verified")],
                "incomplete desktop trace")


def inspect(root, pin, expected_roles=None, source=None, *, version="team-v1",
            assignments=None, expected_answer=None, project=None, replay=None):
    require(version in ("team-v1", "team-v2"), "unknown profile")
    modern = version == "team-v2"
    require(modern or (assignments is None and project is None), "incompatible profile")
    if modern:
        if __package__:
            from . import team_chat, team_desktop, table
        else:
            import team_chat, team_desktop, table
    regular(root, True)
    names = {p.name for p in root.iterdir()}
    require({"chat", "windows"} <= names <= set(AGENTS + ["chat", "windows", "desktop", "analysis"]),
            "invalid bundle layout")
    anchors = {}
    for name in sorted(names):
        directory = root / name
        regular(directory, True)
        require({p.name for p in directory.iterdir()} == {"anchor.json", "receipts.jsonl"},
                "unexpected chain files")
        anchors[name] = read(directory / "anchor.json", 4096)
    require(manifest(anchors) == pin.lower(), "anchor manifest mismatch")
    runs, nonces, keys = set(), set(), set()
    chains, heads = {}, {}
    for name, data in anchors.items():
        anchor = parse(data, ANCHOR)
        raw = read(root / name / "receipts.jsonl", 4 * 1024 * 1024)
        require(type(anchor["count"]) is int and anchor["count"] <= 1024, "too many records")
        heads[name] = verify(BytesIO(raw), **anchor)["final_hash"]
        runs.add(anchor["run"])
        nonces.add(anchor["nonce"])
        keys.add(anchor["public_key"])
        # Interpret the identical bytes already checked for signatures, fields,
        # sequence, state continuity and terminal commitment.
        chains[name] = [json.loads(bytes.fromhex(json.loads(row)["body"])) for row in BytesIO(raw)]
    require(len(keys) == 1 and len(nonces) == len(runs) == len(names), "mixed identity or replay")
    count = len(chains["windows"]) // 2 - 1
    if modern:
        roster = read(assignments, 4096) if assignments is not None else None
        outputs = team_chat.chat_outputs(chains["chat"], count, assignments=roster,
                                        analysis="analysis" in names)
    else:
        outputs = chat_outputs(chains["chat"], count)
    roles = exports(chains["windows"], heads["chat"], outputs)
    if assignments is not None:
        require(team_chat.assignment_roles(roster) == roles, "assignment and export roles differ")
    if expected_answer is not None:
        answer = read(expected_answer, 16000)
        require(sha256(answer).hexdigest() == outputs[0], "unexpected final answer")
    if expected_roles is not None:
        require(roles == expected_roles, "unexpected specialist roster")
    editors = names.intersection(AGENTS)
    if editors:
        require(editors == set(AGENTS[:count]) and
                len({chains[a][0]["plan_hash"] for a in editors}) == 1, "editor set mismatch")
        for i, agent in enumerate(AGENTS[:count]):
            editor(chains[agent], agent, outputs[i+1])
    require(source is None or "analysis" in names, "missing reader trace")
    if "analysis" in names:
        rows = chains["analysis"]
        plan = json.dumps([rows[0]["pre_state_hash"], rows[0]["policy_proof"]], separators=(",", ":"))
        require(sha256(plan.encode()).hexdigest() == rows[0]["plan_hash"], "reader plan mismatch")
        require(steps(rows) == [("csv.profile", "prepared"), ("csv.aggregate", "observed")]
                and rows[0]["pre_state_hash"] == rows[0]["post_state_hash"], "invalid reader")
        if source is not None:
            data = read(source, CSV_LIMIT)
            require(sha256(data).hexdigest() == rows[0]["pre_state_hash"] and
                    sha256(summary(profile(data))).hexdigest() == rows[1]["post_state_hash"],
                    "reader input or aggregate mismatch")
    columns = 0
    if modern and "desktop" in names:
        columns = team_desktop.desktop(chains["desktop"], roles)
        require(not columns or "analysis" in names, "project without reader evidence")
        if columns and source is not None:
            require(len(profile(data)["columns"]) == columns, "wrong project width")
    elif "desktop" in names:
        desktop(chains["desktop"], roles)
    if project is not None:
        require(columns and source is not None, "project requires mixed trace and original CSV")
        regular(project, True)
        table.check_table(data, read(project / "Table.tsv", 1024), read(project / "Checks.txt", 512))
    events = 0
    if replay is not None:
        require(modern and project is not None, "native replay requires checked project outputs")
        if __package__:
            from .native_replay import verify_replay
        else:
            from native_replay import verify_replay
        events = verify_replay(replay, project, roles, chains, heads, outputs, columns)
    return dict(profile=version, verified=True, roles=roles, export_roles_pinned=expected_roles is not None,
                native_events_checked=events,
                assignments_checked=assignments is not None, project_columns=columns,
                project_files_recomputed=project is not None, expected_answer_matched=expected_answer is not None,
                records=sum(map(len, chains.values())), chains=len(names), editors=len(editors),
                desktop="desktop" in names, csv_recomputed=source is not None,
                answer_accuracy_checked=False, hardware_attested=False)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("directory", type=Path)
    parser.add_argument("--manifest-sha256", required=True)
    parser.add_argument("--profile", choices=["team-v1", "team-v2"], default="team-v1")
    parser.add_argument("--assignments", type=Path, help="canonical signed pre-dispatch array")
    parser.add_argument("--expected-answer", type=Path, help="independently established answer bytes")
    parser.add_argument("--project", type=Path, help="check the table and checklist against --csv")
    parser.add_argument("--replay", type=Path, help="check native readbacks against the signed project")
    parser.add_argument("--csv", type=Path, help="recompute the signed aggregate from original bytes")
    parser.add_argument("--roles", nargs="*", help="expected ordered roles, empty for solo")
    args = parser.parse_args()
    try:
        print(json.dumps(inspect(args.directory, args.manifest_sha256, args.roles, args.csv,
                                 version=args.profile, assignments=args.assignments,
                                 expected_answer=args.expected_answer, project=args.project,
                                 replay=args.replay)))
    except (OSError, ValueError, RecursionError, csv.Error):
        print(json.dumps({"verified": False}))
        return 1
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
