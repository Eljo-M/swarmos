# SPDX-License-Identifier: MIT
# Copyright (c) 2026 Eljo Mustafaj <mustafajeljo@gmail.com>
"""Validate the reviewed v1 work DAG and derive its constant grant commitment."""

from hashlib import sha256
import json
import re


FIELDS = {"v", "run", "goal_hash", "revision", "grant", "nodes"}
IDENTIFIER = re.compile(r"[A-Za-z0-9_-]{1,96}")
DOMAIN = re.compile(r"[ -~]{1,256}")
DIGEST = re.compile(r"[0-9a-f]{64}")


def matches(value, pattern=IDENTIFIER):
    return isinstance(value, str) and bool(pattern.fullmatch(value))


def bounded(value):
    return type(value) is int and 0 <= value < 2**53


def names(values, pattern=IDENTIFIER):
    return (isinstance(values, list) and len(values) <= 256
            and all(matches(v, pattern) for v in values)
            and len(set(values)) == len(values))


def grant_digest(doc, run, require):
    require(type(doc["v"]) is int and doc["v"] == 1 and doc["run"] == run
            and matches(run) and bounded(doc["revision"]) and matches(doc["goal_hash"], DIGEST),
            "invalid work plan identity")
    grant = doc["grant"]
    require(isinstance(grant, dict) and grant.keys() == {
        "roots", "domains", "apps", "tools", "critical", "cost_micros", "bytes", "expires_utc_ms"
    }, "invalid work grant fields")
    require(all(bounded(grant[k]) for k in ("cost_micros", "bytes", "expires_utc_ms")),
            "invalid work grant limits")
    require(all(names(grant[k]) for k in ("roots", "apps", "tools", "critical"))
            and grant["tools"] and names(grant["domains"], DOMAIN), "invalid work grant scope")
    tools = set(grant["tools"])
    nodes = doc["nodes"]
    require(isinstance(nodes, list) and 1 <= len(nodes) <= 256, "invalid work node count")
    # The desktop work profile lists prerequisites first. Requiring earlier
    # nodes also rules out cycles without recursion or a second graph pass.
    seen = set()
    for node in nodes:
        require(isinstance(node, dict) and node.keys() == {"id", "agent", "needs", "actions"}
                and matches(node["id"]) and matches(node["agent"]) and node["id"] not in seen,
                "invalid or duplicate work node")
        require(names(node["needs"]) and seen.issuperset(node["needs"]), "invalid work dependency")
        actions = node["actions"]
        require(isinstance(actions, list) and 1 <= len(actions) <= 8, "invalid work action count")
        for action in actions:
            require(isinstance(action, dict) and action.keys() == {
                "arguments_hash", "assertion", "critical", "target", "tool"
            } and type(action["critical"]) is bool and matches(action["target"])
                and matches(action["tool"]) and matches(action["arguments_hash"], DIGEST)
                and matches(action["assertion"], DIGEST), "invalid work action")
            require(action["tool"] in tools, "work tool outside grant")
        seen.add(node["id"])
    encoded = json.dumps(grant, sort_keys=True, separators=(",", ":"), allow_nan=False).encode("utf-8")
    return sha256(encoded).hexdigest()
