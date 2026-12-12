# SPDX-License-Identifier: MIT
# Copyright (c) 2026 Eljo Mustafaj <mustafajeljo@gmail.com>
"""Bind a Windows project replay to verified team-v2 chains and supplied files."""

from base64 import b64encode
from hashlib import sha256
import json
import re

if __package__:
    from .bundle import ROLES, parse, read, regular, require
else:
    from bundle import ROLES, parse, read, regular, require


def _digest(data):
    return sha256(data).hexdigest()


def _compact(value):
    return json.dumps(value, ensure_ascii=False, separators=(",", ":")).encode()


def _integer(value, low, high):
    return type(value) is int and low <= value <= high


def _display(d):
    require(type(d) is dict and list(d) == "id x y width height primary dpi".split()
            and type(d["id"]) is str and re.fullmatch(r"\\\\\.\\DISPLAY[0-9]{1,10}", d["id"])
            and type(d["primary"]) is bool and _integer(d["dpi"], 72, 480),
            "invalid display identity")
    for origin, size in (("x", "width"), ("y", "height")):
        require(_integer(d[size], 1, 65535) and _integer(d[origin], -1000000, 1000000 - d[size]),
                "invalid display work area")


def _events(replay, roles, rows):
    keys = "version mode display events".split()
    log = parse(read(replay, 512 * 1024), set(keys))
    require(list(log) == keys and _integer(log["version"], 1, 1) and log["mode"] == "project"
            and type(log["events"]) is list and len(log["events"]) == len(rows) - 1,
            "invalid project replay")
    d = log["display"]
    _display(d)
    lanes = [[] for _ in roles]
    elapsed = 0
    for event, row in zip(log["events"], rows[1:]):
        require(type(event) is dict and list(event) ==
                "slot role action x y elapsed_ms readback_hash".split(), "invalid event fields")
        slot, action = event["slot"], event["action"]
        require(_integer(slot, 0, len(roles) - 1) and event["role"] == roles[slot]
                and type(action) is str and action in ("open", "row", "sort", "check", "insert", "save")
                and row["tool_invocations"] == [f"windows.{slot}.{roles[slot]}.{action}"]
                and row["status"] == ("verified" if action == "save" else "observed"),
                "unexpected replay action")
        require(_integer(event["x"], d["x"], d["x"] + d["width"] - 1)
                and _integer(event["y"], d["y"], d["y"] + d["height"] - 1)
                and _integer(event["elapsed_ms"], elapsed, 46000), "invalid replay position or time")
        elapsed = event["elapsed_ms"]
        value = event["readback_hash"]
        require(type(value) is str and re.fullmatch("[0-9a-f]{64}", value), "invalid readback hash")
        commitment = _compact(["swarmos.windows.event.v1", "project", d, event])
        require(_digest(commitment) == row["post_state_hash"], "event commitment mismatch")
        lanes[slot].append((action, value))
    return d, lanes


def _note(text, events):
    require(3 <= len(events) <= 30 and events[0] == ("open", _digest(b""))
            and events[-1] == ("save", _digest(text.encode())), "note open or save mismatch")
    # A single pass over Unicode scalars prevents empty, repeated, partial-codepoint
    # and backwards insertions without guessing the Windows editor's chunk sizes.
    chars, prefix = iter(text), sha256()
    for action, expected in events[1:-1]:
        require(action == "insert", "unexpected note action")
        for ch in chars:
            prefix.update(ch.encode())
            if prefix.hexdigest() == expected:
                break
        else:
            require(False, "invalid note prefix")
    require(next(chars, None) is None, "incomplete note before save")


def verify_replay(replay, project, roles, chains, heads, outputs, columns):
    """Require the mixed project files after CSV, role and trace checks in bundle.

    The host policy digest is signed but opaque without the companion build.
    The replay establishes commitments, not physical input or user consent.
    """
    require(project is not None and _integer(columns, 1, 12) and "desktop" in chains
            and "chat" in heads and 2 <= len(roles) <= 4 and len(outputs) == len(roles) + 1
            and all(role in ROLES for role in roles), "mixed project evidence required")
    regular(project, True)
    rows = chains["desktop"]
    display, lanes = _events(replay, roles, rows)
    require(_digest(read(project / "Answer.txt", 16000)) == outputs[0], "answer file mismatch")
    payload = [str(len(roles)).encode()]
    for i, role in enumerate(roles):
        raw = read(project / f"{i+1:02d}-{role}.txt", 16000)
        require(_digest(raw) == outputs[i+1] and b"\0" not in raw, "specialist export mismatch")
        # The editor signs the original submission plus its final LF. Compare
        # the numbered seat before applying Windows note normalization.
        agent = f"agent{i+1}"
        if agent in chains:
            require(chains[agent][-1]["post_state_hash"] == _digest(raw + b"\n"),
                    "editor report does not match specialist export")
        note = raw.replace(b"\r\n", b"\n").replace(b"\r", b"\n")
        text = note.decode("utf-8")
        payload.extend([role.encode(), b64encode(note)])
        if i >= 2:
            require(read(project / f"Agent-{i+1}.txt", 16000) == note, "saved draft mismatch")
            _note(text, lanes[i])

    grid = read(project / "Table.tsv", 1024)
    checks = read(project / "Checks.txt", 512)
    header, *descending = grid.split(b"\n")
    lines = [header, *reversed(descending)]
    review = checks.split(b"\n")
    require(len(descending) == len(review) == columns, "project width mismatch")
    opened = ("open", _digest(b""))
    table = [("row", _digest(b"\n".join(lines[:i+2]))) for i in range(columns)]
    checklist = [("check", _digest(b"\n".join(review[:i+1]))) for i in range(columns)]
    require(lanes[0] == [opened, *table, ("sort", _digest(grid)), ("save", _digest(grid))],
            "table readback mismatch")
    require(lanes[1] == [opened, *checklist, ("save", _digest(checks))], "checklist readback mismatch")

    # Reconstruct the payload before the first two drafts were replaced with
    # the table and checklist. Explicit display selection adds one final line.
    payload.append(b64encode(_compact([line.decode().split("\t") for line in lines])))
    data = b"\n".join(payload) + b"\n"
    start = rows[0]
    suffixes = [display["id"].encode() + b"\n"]
    if display["primary"]:
        suffixes.append(b"")
    require(any(_digest(_compact([start["policy_proof"], _digest(data + tail), heads["chat"]]))
                == start["plan_hash"] for tail in suffixes), "host plan mismatch")
    return len(rows) - 1
