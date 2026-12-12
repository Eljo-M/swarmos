# SPDX-License-Identifier: MIT
# Copyright (c) 2026 Eljo Mustafaj <mustafajeljo@gmail.com>
"""Scope checks for a completed v1 workspace import, organization and restore."""

from hashlib import sha256
import re


class Audit:
    def __init__(self, raw, plan, run, require):
        self.check = require
        self.plan_hash = sha256(raw).hexdigest()
        require(type(plan) is dict and plan.get("v") == 1 and plan.get("run") == run,
                "plan identity mismatch")
        nodes = plan.get("nodes")
        require(type(nodes) is list and 3 <= len(nodes) <= 129 and len(nodes) % 2 == 1,
                "unexpected audit plan layout")
        self.files = []
        size = len(nodes) // 2
        for i, node in enumerate(nodes):
            actions = node.get("actions") if type(node) is dict else None
            require(type(actions) is list and all(type(a) is dict for a in actions),
                    "invalid audit node")
            if i == size:
                require(len(actions) == 1 and actions[0].get("tool") == "snapshot"
                        and actions[0].get("target") == "workspace", "missing snapshot step")
                continue
            item = i if i < size else i - size - 1
            verb = "copy" if i < size else "move"
            require([a.get("tool") for a in actions] == [verb, "readback"]
                    and all(a.get("target") == f"item_{item}" for a in actions),
                    "unexpected file operation")
            digest = actions[0].get("assertion")
            require(type(digest) is str and re.fullmatch("[0-9a-f]{64}", digest)
                    and actions[1].get("assertion") == digest, "inconsistent file assertion")
            if i < size:
                self.files.append(digest)
            else:
                require(digest == self.files[item], "move changed file assertion")
        self.workspace = self.snapshot = self.pending = None
        self.imported = self.copied = self.moved = self.restored = 0
        self.folders = set()
        self.phase = "start"

    def observe(self, body):
        check = self.check
        check(body["plan_hash"] == self.plan_hash and len(body["tool_invocations"]) == 1,
              "different plan or unexpected invocation count")
        op = body["tool_invocations"][0]
        before, after = body["pre_state_hash"], body["post_state_hash"]
        status = body["status"]
        size = len(self.files)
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
        return dict(file_readbacks=self.copied, restored_snapshot=self.snapshot)
