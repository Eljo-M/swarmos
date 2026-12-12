# SPDX-License-Identifier: MIT
# Copyright (c) 2026 Eljo Mustafaj <mustafajeljo@gmail.com>
"""Check exact role and file commitments against a caller-supplied desktop transcript."""

from hashlib import sha256


FIELDS = {"kind", "plan_hash", "policy_proof", "requests", "outputs"}
FILES = {"lead": "Answer.txt", "Writer": "Writer.txt", "Reviewer": "Reviewer.txt"}


class Conversation:
    def __init__(self, spec, check, binary):
        self.check = check
        self.plan = spec["plan_hash"]
        self.policy = spec["policy_proof"]
        self.kind = spec["kind"]
        self.requests = spec["requests"]
        self.outputs = spec["outputs"]
        check(self.kind in ("turn", "notes") and type(self.requests) is dict
              and type(self.outputs) is dict and set(self.outputs) in ({"lead"}, set(FILES)),
              "invalid conversation profile")
        if self.kind == "turn":
            check(self.requests.keys() == self.outputs.keys(), "missing role commitment")
        else:
            check(not self.requests and self.policy == sha256(b"user-approved-new-text-files").hexdigest(),
                  "invalid note export policy")
        for digest in (self.plan, self.policy, *self.requests.values(), *self.outputs.values()):
            binary(digest, 32)
        self.roles = [role for role in FILES if role in self.outputs]
        self.seen = set()
        self.index = 0

    def observe(self, body):
        check = self.check
        i = self.index
        self.index += 1
        check(i < 2 * len(self.roles) and body["plan_hash"] == self.plan
              and body["policy_proof"] == self.policy and body["rollback_pointer"] == "none"
              and len(body["tool_invocations"]) == 1, "conversation scope mismatch")
        op = body["tool_invocations"][0]
        before, after = body["pre_state_hash"], body["post_state_hash"]
        if self.kind == "notes":
            role = self.roles[i // 2]
            verb, status = ("readback", "verified") if i % 2 else ("save", "prepared")
            check(op == verb + "." + FILES[role] and body["status"] == status
                  and before == after == self.outputs[role], "note readback mismatch")
            return

        # The global signature order remains fixed. Only the two peer results
        # may arrive in either order, each against its own prepared request.
        if len(self.roles) == 3 and i < 4:
            if i < 2:
                role, answer = ("Writer", "Reviewer")[i], False
            else:
                role, answer = op.partition(".")[0], True
                check(role in ("Writer", "Reviewer") and role not in self.seen,
                      "unexpected role completion")
                self.seen.add(role)
        else:
            role, answer = "lead", bool(i % 2)
        check(op == role + (".answer" if answer else ".request")
              and body["status"] == ("observed" if answer else "prepared")
              and before == self.requests[role]
              and after == (self.outputs[role] if answer else before),
              "role request or answer mismatch")

    def result(self):
        self.check(self.index == 2 * len(self.roles), "incomplete conversation")
        return dict(conversation_scope=self.kind, checked_roles=self.roles)
