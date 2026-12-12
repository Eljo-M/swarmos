# SPDX-License-Identifier: MIT
# Copyright (c) 2026 Eljo Mustafaj <mustafajeljo@gmail.com>
"""Generate the small offline data file from the two archived benchmark runs."""
from pathlib import Path
import json

base = Path(__file__).resolve().parent
def read(name):
    return json.loads((base.parent / "results" / (name + "_benchmarks.json")).read_bytes())

kernel = read("kernel")
arms = read("e2e")["hidden_profile"]["arms"]
receipt = kernel["verification"]["ctest"]["receipt_mutation"]
if receipt["accepted"] != receipt["controls"] or receipt["false_accepts"]:
    raise ValueError("Check receipt controls before presenting results")
timings = []
for row in kernel["benchmarks"]["async_prefetch"]["latencies"]:
    if not row["outputs_equal"]:
        raise ValueError("Prefetch changed outputs")
    timings.append(dict(delay=row["latency_ms"], baseline=row["demand_only"]["elapsed_ms"],
                        asyncMs=row["async"]["elapsed_ms"]))
data = dict(mutations=receipt["mutations"], pool=arms["blind"]["accuracy"], timings=timings)
(base / "measurements.js").write_text("const results = " + json.dumps(data, indent=2) + ";\n",
                                     encoding="utf8", newline="\n")
