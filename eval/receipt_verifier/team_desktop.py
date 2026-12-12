# SPDX-License-Identifier: MIT
# Copyright (c) 2026 Eljo Mustafaj <mustafajeljo@gmail.com>
"""Check Windows team-v2 operation order after signature and chain verification."""

if __package__:
    from .bundle import ROLES, require, steps
else:
    from bundle import ROLES, require, steps


def desktop(rows, roles):
    """Return the project column count, or zero for a notes-only run.

    The caller checks the roster against exports and binds projects to CSV analysis.
    Signed state hashes commit to events, not file digests. Without the replay
    and inputs we cannot recover coordinates, timing, readbacks, display approval,
    or the host plan's link to a turn. Calculator runs have no team binding.
    """
    require(len(roles) <= 4 and all(role in ROLES for role in roles), "invalid desktop roles")
    ops = steps(rows)
    head = rows[0]
    require(ops[0] == ("host.start", "prepared") and
            head["plan_hash"] == head["pre_state_hash"] == head["post_state_hash"],
            "invalid desktop start")

    # Windows advances each slot independently. Repeated roles remain distinct.
    slots = {f"windows.{i}.{role}": [] for i, role in enumerate(roles or ["Assistant"])}
    for tool, status in ops[1:]:
        target, _, action = tool.rpartition(".")
        require(target in slots, "unexpected desktop target")
        require(status == ("verified" if action == "save" else "observed"),
                "wrong desktop action status")
        slots[target].append(action)

    traces = list(slots.values())
    columns = traces[0].count("row")
    if columns:
        require(len(traces) >= 2 and columns <= 12, "invalid project dimensions")
        require(traces[0] == ["open"] + ["row"] * columns + ["sort", "save"],
                "invalid table trace")
        require(traces[1] == ["open"] + ["check"] * columns + ["save"],
                "invalid checklist trace")
        traces = traces[2:]

    # Actions.cs advances by at least ceil(UTF-16 length / 28) per insert
    # except for the last chunk. There must be at least one nonempty chunk.
    for trace in traces:
        inserts = len(trace) - 2
        require(1 <= inserts <= 28 and trace == ["open"] + ["insert"] * inserts + ["save"],
                "invalid note trace")
    return columns
