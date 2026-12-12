"""Check the ABI lock, declaration compatibility and JSON wire contracts."""

import argparse
import copy
import hashlib
import json
import os
from pathlib import Path
import subprocess

from jsonschema import Draft202012Validator

ROOT = Path(__file__).resolve().parent
LOCK = ROOT / "v1.sha256"
NAMES = ("ifc_policy", "claim_dag", "ast_merge", "conformal_gate", "mcp_rpc")
FILES = ["swarmos_abi.h", "vectors.json", *(name + ".schema.json" for name in NAMES)]


def read_json(name):
    def unique(pairs):
        result = dict(pairs)
        if len(pairs) != len(result):
            raise ValueError(f"{name} has duplicate keys")
        return result

    def invalid(token):
        raise ValueError(f"{name} contains {token}")

    return json.loads((ROOT / name).read_bytes(), object_pairs_hook=unique, parse_constant=invalid)


def digest():
    # Source checkouts may have CRLF line endings. Payload bytes are never normalized.
    rows = []
    for name in sorted(FILES):
        data = (ROOT / name).read_bytes().replace(b"\r\n", b"\n")
        rows.append(f"{hashlib.sha256(data).hexdigest()}  {name}\n")
    return "".join(rows)


def compile_header():
    source = b"""
#include "swarmos_abi.h"
#include "swarmos_abi.h"
#ifdef __cplusplus
#undef NDEBUG
#include <cassert>
#else
#include <assert.h>
#define static_assert _Static_assert
#endif
static_assert(SWARMOS_ABI_VERSION == 1, "version");
static_assert(sizeof(swarmos_status) == 4, "status");
static_assert(offsetof(swarmos_buffer, data) == 0, "data");
static_assert(offsetof(swarmos_buffer, size) == sizeof(void *), "size");

int32_t consume(const uint8_t *path, size_t path_len,
                const uint8_t *doc, size_t doc_len) {
    swarmos_kernel *kernel = NULL;
    swarmos_buffer output = {NULL, 0};
    uint32_t (*version)(void) = &swarmos_abi_version;
    int32_t (*start)(uint32_t, const uint8_t *, size_t, swarmos_kernel **) = &swarmos_open;
    int32_t (*invoke)(swarmos_kernel *, uint32_t, const uint8_t *, size_t,
                      swarmos_buffer *) = &swarmos_call;
    void (*release)(swarmos_buffer *) = &swarmos_buffer_free;
    void (*finish)(swarmos_kernel *) = &swarmos_close;
    int32_t result = start(version(), path, path_len, &kernel);
    if (result == SWARMOS_OK) {
        result = invoke(kernel, SWARMOS_MERGE, doc, doc_len, &output);
        if (result == SWARMOS_OK) {
            assert(output.data != NULL && output.size > 0);
        }
        release(&output);
        finish(kernel);
    }
    return result;
}
"""
    for compiler, language, standard in (
        (os.getenv("CC", "gcc"), "c", "c11"),
        (os.getenv("CXX", "g++"), "c++", "c++20"),
    ):
        subprocess.run(
            [compiler, "-x", language, "-std=" + standard, "-Wall", "-Wextra", "-Werror",
             "-pedantic", "-O3", "-DNDEBUG", "-fsyntax-only", "-I", str(ROOT), "-"],
            input=source, check=True,
        )


def mutate(doc, pointer, value):
    if pointer == "":
        return value
    result = copy.deepcopy(doc)
    parent = result
    parts = pointer.lstrip("/").split("/")
    for token in parts[:-1]:
        parent = parent[int(token) if isinstance(parent, list) else token]
    last = int(parts[-1]) if isinstance(parent, list) else parts[-1]
    parent[last] = value
    return result


def check_examples():
    examples = read_json("vectors.json")
    valid = invalid = 0
    for name in NAMES:
        schema = read_json(name + ".schema.json")
        Draft202012Validator.check_schema(schema)
        validator = Draft202012Validator(schema)
        rows = examples[name]
        for direction, doc in rows.items():
            if direction == "reject":
                continue
            validator.validate(doc)
            validator.evolve(schema=schema["$defs"][direction]).validate(doc)
            valid += 1
            if validator.is_valid(dict(doc, unexpected=True)):
                raise ValueError(f"Unrecognized key accepted by {name}/{direction}")
            invalid += 1
        for direction, pointer, replacement in rows["reject"]:
            if validator.is_valid(mutate(rows[direction], pointer, replacement)):
                raise ValueError(f"Unexpected acceptance by {name}/{direction}{pointer}")
            invalid += 1
    evidence = examples["claim_dag"]["request"]["evidence"][0]
    raw = evidence["source"].encode()
    if hashlib.sha256(raw).hexdigest() != evidence["sha256"]:
        raise ValueError("Provenance digest mismatch")
    if raw[evidence["byte_start"]:evidence["byte_end"]] != evidence["quote"].encode():
        raise ValueError("Invalid byte interval")
    return valid, invalid


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--lock", action="store_true", help="Create the initial lock exclusively")
    args = parser.parse_args()
    manifest = digest()
    if not args.lock and manifest != LOCK.read_text(encoding="ascii"):
        raise SystemExit("Contract drift detected. Review the version and coordinate changes.")
    compile_header()
    valid, invalid = check_examples()
    if manifest != digest():
        raise SystemExit("Contract changed during verification")
    if args.lock:
        with LOCK.open("x", encoding="ascii", newline="\n") as out:
            out.write(manifest)
    print(json.dumps({
        "abi_version": 1, "manifest_sha256_lf": hashlib.sha256(manifest.encode()).hexdigest(),
        "headers_compiled": ["C11", "C++20"], "schemas": len(NAMES),
        "accepted": valid, "rejected": invalid,
    }, sort_keys=True))


if __name__ == "__main__":
    main()
