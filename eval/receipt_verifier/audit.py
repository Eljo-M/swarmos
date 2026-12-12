# SPDX-License-Identifier: MIT
# Copyright (c) 2026 Eljo Mustafaj <mustafajeljo@gmail.com>
"""Scope checks for a completed v1 workspace import, organization and restore."""

from hashlib import sha256
import json
import re


def approved_policy(plan, digest, require):
    """Reconstruct the desktop v1 decision from the exact pinned plan digest."""
    require(set(plan) == {"v", "run", "goal_hash", "revision", "grant", "nodes"}
            and plan["goal_hash"] == sha256(b"workspace.organize.copies.v1").hexdigest()
            and type(plan["revision"]) is int and 0 <= plan["revision"] < 2**32,
            "unexpected audit purpose or revision")
    grant = plan["grant"]
    require(type(grant) is dict and set(grant) == {
        "roots", "domains", "apps", "tools", "critical", "bytes", "cost_micros", "expires_utc_ms"
    }, "unexpected grant fields")
    require(grant["roots"] == ["selected_inputs", "workspace"] and grant["domains"] == []
            and grant["apps"] == [] and grant["tools"] == ["copy", "readback", "snapshot", "move"]
            and grant["critical"] == ["external_send", "delete", "login", "payment"],
            "unexpected audit authority")
    require(all(type(grant[k]) is int for k in ("bytes", "cost_micros", "expires_utc_ms"))
            and grant["cost_micros"] == 0 and 0 < grant["expires_utc_ms"] < 2**53
            and 0 <= grant["bytes"] <= len(plan["nodes"])//2 * (16 << 20)
            and grant["bytes"] % 2 == 0, "unexpected budget or expiry")
    decision = dict(grant=grant, decision="approved", plan_hash=digest)
    return sha256(json.dumps(decision, sort_keys=True, separators=(",", ":")).encode()).hexdigest()


class Audit:
    def __init__(self, raw, plan, run, require):
        self.check = require
        self.plan_hash = sha256(raw).hexdigest()
        require(type(plan) is dict and type(plan.get("v")) is int
                and plan["v"] == 1 and plan.get("run") == run,
                "plan identity mismatch")
        nodes = plan.get("nodes")
        require(type(nodes) is list and 3 <= len(nodes) <= 65 and len(nodes) % 2 == 1,
                "unexpected audit plan layout")
        self.policy = approved_policy(plan, self.plan_hash, require)
        self.files = []
        arguments = []
        size = len(nodes) // 2
        for i, node in enumerate(nodes):
            actions = node.get("actions") if type(node) is dict else None
            require(type(actions) is list and set(node) == {"id", "agent", "actions", "needs"}
                    and len(actions) == (1 if i == size else 2),
                    "invalid audit node")
            for action in actions:
                require(type(action) is dict and set(action) == {
                    "arguments_hash", "assertion", "critical", "target", "tool"
                } and action["critical"] is False and type(action["arguments_hash"]) is str
                    and re.fullmatch("[0-9a-f]{64}", action["arguments_hash"]), "invalid action")
            if i == size:
                require(node["id"] == "checkpoint" and node["agent"] == "reviewer"
                        and node["needs"] == [f"import_{j}" for j in range(size)]
                        and actions[0]["tool"] == "snapshot" and actions[0]["target"] == "workspace"
                        and actions[0]["arguments_hash"] == actions[0]["assertion"],
                        "missing snapshot step")
                continue
            item = i if i < size else i - size - 1
            verb = "copy" if i < size else "move"
            expected = ((f"import_{item}", "importer", []) if i < size else
                        (f"organize_{item}", "organizer", ["checkpoint"]))
            require((node["id"], node["agent"], node["needs"]) == expected,
                    "invalid audit dependencies")
            args = actions[0]["arguments_hash"]
            require(args == actions[1]["arguments_hash"], "different readback arguments")
            require([a.get("tool") for a in actions] == [verb, "readback"]
                    and all(a.get("target") == f"item_{item}" for a in actions),
                    "unexpected file operation")
            digest = actions[0].get("assertion")
            require(type(digest) is str and re.fullmatch("[0-9a-f]{64}", digest)
                    and actions[1].get("assertion") == digest, "inconsistent file assertion")
            if i < size:
                self.files.append(digest)
                arguments.append(args)
            else:
                require(digest == self.files[item] and args == arguments[item],
                        "move changed file assertion or arguments")
        self.workspace = self.snapshot = self.pending = None
        self.imported = self.copied = self.moved = self.restored = 0
        self.folders = set()
        self.phase = "start"
        self.conflicts = 0

    def observe(self, body):
        check = self.check
        check(body["plan_hash"] == self.plan_hash and len(body["tool_invocations"]) == 1,
              "different plan or unexpected invocation count")
        op = body["tool_invocations"][0]
        before, after = body["pre_state_hash"], body["post_state_hash"]
        status = body["status"]
        size = len(self.files)
        check(body["policy_proof"] == self.policy, "audit policy changed")
        pointer = "none" if self.phase == "start" or (
            self.phase == "import" and self.imported < size) else "Snapshot"
        check(body["rollback_pointer"] == pointer, "unexpected rollback pointer")
        # A refusal describes an external observation. Neither it nor the
        # snapshot recheck may replace the last committed workspace root.
        if op in ("rollback.check", "rollback.snapshot.check"):
            check(self.phase in ("restore", "conflict") and not self.restored
                  and self.pending is None, "misplaced conflict")
            committed = self.workspace if op == "rollback.check" else self.snapshot
            check(status == "blocked" and before == after and before != committed,
                  "invalid conflict observation")
            self.conflicts += 1
            self.phase = "conflict"
            return
        if self.phase == "conflict":
            check(op == "rollback.snapshot.recheck" and status == "verified"
                  and before == after == self.snapshot, "snapshot recheck required")
            self.phase = "recheck"
            return
        if self.phase == "recheck":
            check(op == "rollback.recheck" and status == "verified"
                  and before == after == self.workspace, "workspace recheck required")
            self.phase = "retry"
            return
        if self.phase == "retry":
            check(op == f"restore.{size-1}" and status == "prepared", "restore must follow recheck")
            self.phase = "restore"
        if self.phase == "copies" and self.copied < size:
            # Only these signed, indexed readbacks are scoped to a file.
            check(op == f"snapshot.copy.{self.copied}" and status == "verified"
                  and before == after == self.files[self.copied], "snapshot file mismatch")
            self.copied += 1
            return
        if self.workspace is not None:
            check(before == self.workspace, "workspace discontinuity")
        if status != "applied":
            check(before == after, "unexpected write")
        self.workspace = after
        if self.phase == "start":
            check(op == "workspace.open" and status == "observed", "expected open")
            self.phase = "import"
        elif self.phase == "import" and self.imported == size:
            check(op == "snapshot" and status == "prepared", "missing snapshot preparation")
            self.snapshot = after
            self.phase = "copies"
        elif self.phase == "copies":
            check(op == "snapshot" and status == "verified" and after == self.snapshot,
                  "snapshot boundary mismatch")
            self.phase = "organize"
        elif self.phase == "organize" and self.moved == size:
            check(op == "workspace.verify" and status == "verified", "missing workspace check")
            self.phase = "restore"
        elif self.phase == "restore" and self.restored == size and not self.folders:
            check(op == "rollback.verify" and status == "restored" and after == self.snapshot,
                  "restore target mismatch")
            self.phase = "done"
        elif self.pending is None:
            check(self.phase != "done" and status == "prepared", "unexpected operation")
            self.pending = op
        else:
            check(status == "applied" and op == self.pending, "unpaired operation")
            self.pending = None
            if self.phase == "import":
                check(op == f"import.{self.imported}", "unexpected import")
                self.imported += 1
            elif self.phase == "organize":
                if op.startswith("folder."):
                    folder = op[len("folder."):]
                    check(folder and folder not in self.folders, "invalid folder record")
                    self.folders.add(folder)
                else:
                    check(op == f"organize.{self.moved}", "unexpected move")
                    self.moved += 1
            elif self.restored < size:
                check(op == f"restore.{size-1-self.restored}", "unexpected restore")
                self.restored += 1
            else:
                folder = op[len("remove.empty."):]
                check(op.startswith("remove.empty.") and folder in self.folders,
                      "unexpected folder removal")
                self.folders.remove(folder)

    def result(self):
        self.check(self.phase == "done", "incomplete audit")
        return dict(file_readbacks=self.copied, restored_snapshot=self.snapshot,
                    blocked_observations=self.conflicts)
