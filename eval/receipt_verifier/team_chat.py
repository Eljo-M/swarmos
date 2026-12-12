# SPDX-License-Identifier: MIT
# Copyright (c) 2026 Eljo Mustafaj <mustafajeljo@gmail.com>
"""Validate the team-v2 conversation after receipt verification."""

from hashlib import sha256
import json

if __package__:
    from .bundle import AGENTS, ROLES, require, steps
else:
    from bundle import AGENTS, ROLES, require, steps


def assignment_roles(assignments):
    """Read the exact pre-dispatch Agent array, including its empty output fields."""
    require(type(assignments) is bytes and 0 < len(assignments) <= 4096, "invalid roster size")
    try:
        roster = json.loads(assignments.decode("utf-8"))
    except (ValueError, RecursionError):
        require(False, "invalid roster encoding")
    require(type(roster) is list and len(roster) <= len(AGENTS), "invalid roster")
    tasks = set()
    roles = []
    for entry in roster:
        require(type(entry) is dict and list(entry) == ["role", "task", "output"]
                and entry["output"] == "", "invalid assignment fields")
        role, task = entry["role"], entry["task"]
        require(type(role) is str and role in ROLES and type(task) is str
                and 3 <= len(task) <= 140 and task.strip() and task.lower() not in tasks
                and all(ord(c) >= 32 and not 127 <= ord(c) <= 159
                        and not 0xD800 <= ord(c) <= 0xDFFF for c in task),
                "invalid or repeated assignment")
        roles.append(role)
        tasks.add(task.lower())
    # Rust emits compact UTF-8 in declaration order. This also rejects duplicate keys.
    require(json.dumps(roster, ensure_ascii=False, separators=(",", ":")).encode() == assignments,
            "noncanonical assignment bytes")
    return roles


def chat_outputs(rows, count, *, assignments=None, analysis=None):
    """Return final answer and per-slot digests. Pass analysis=False to require standalone work."""
    require(type(count) is int and 0 <= count <= len(AGENTS), "invalid team size")
    ops = steps(rows)
    require(rows[0]["plan_hash"] == rows[0]["pre_state_hash"], "chat initial state")
    empty = sha256(b"").hexdigest()
    require(all(r["post_state_hash"] != empty for r in rows), "empty request or reply")
    pos = 0

    def next_tool():
        return ops[pos][0] if pos < len(ops) else None

    def take(tool, status):
        nonlocal pos
        require(pos < len(ops) and ops[pos] == (tool, status), "unexpected chat action")
        pos += 1
        return rows[pos - 1]["post_state_hash"]

    if next_tool() == "team.request":
        request = take("team.request", "prepared")
        plan = take("team.plan", "observed")
        if next_tool() == "team.request":
            require(take("team.request", "prepared") != request, "unchanged planner request")
            # The second parser can repair duplicate tasks in an unchanged model reply.
            require(take("team.plan", "observed") != plan or count >= 2, "unchanged invalid plan")
        roster = take("team.assignments", "verified")
        require((roster == sha256(b"[]").hexdigest()) == (count == 0), "roster size mismatch")
        if assignments is not None:
            require(len(assignment_roles(assignments)) == count
                    and sha256(assignments).hexdigest() == roster, "assignment commitment mismatch")
    else:
        require(count == 0 and assignments is None, "missing signed assignments")

    outputs = {}
    computed = 0
    for start in range(0, count, 2):
        batch = AGENTS[start:min(count, start + 2)]
        for agent in batch:
            take(agent + ".request", "prepared")
        pending = {agent + ".answer": agent for agent in batch}
        while pending:
            tool = next_tool()
            require(tool in pending, "missing or duplicate completion")
            agent = pending.pop(tool)
            outputs[agent] = take(tool, "observed")
            if next_tool() == agent + ".compute":
                outputs[agent] = take(agent + ".compute", "verified")
                computed += 1

    request = take("answer.request", "prepared")
    answer = take("answer.complete", "observed")
    action = next_tool()
    if action in ("answer.csv", "answer.retry"):
        require(analysis is not False, "missing reader evidence")
    if action == "answer.retry":
        require(take(action, "prepared") != request, "unchanged retry request")
        answer = take("answer.retry.result", "observed")
    elif action in ("answer.csv", "answer.arithmetic"):
        answer = take(action, "verified")

    # Checked table jobs cover the whole team. Plain arithmetic can skip jobs,
    # whereas itemized purchase calculations replace every specialist draft.
    require(computed in (0, count) and (action != "answer.csv" or computed == count)
            and (not computed or action in ("answer.csv", "answer.arithmetic")),
            "inconsistent checked outputs")
    require(pos == len(ops), "unexpected trailing chat actions")
    return [answer] + [outputs[a] for a in AGENTS[:count]]
