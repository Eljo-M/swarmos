# SPDX-License-Identifier: MIT
from pathlib import Path
import hashlib
import json
from jsonschema import Draft202012Validator as Validator

root = Path(__file__).resolve().parent
schemas = sorted(root.glob("*.schema.json"))
files = [root / "README.md", *schemas]
pin = "".join(hashlib.sha256(p.read_bytes().replace(b"\r\n", b"\n")).hexdigest() + "  " + p.name + "\n" for p in files)
if pin != (root / "lock.sha256").read_text():
    raise SystemExit("v1 contract changed")
for path in schemas:
    definition = json.loads(path.read_bytes())
    Validator.check_schema(definition)
    validator = Validator(definition)
    if validator.is_valid({}) or validator.is_valid({"v": 2}):
        raise SystemExit("missing fields allowed")
    print("schema", path.name, "OK")
