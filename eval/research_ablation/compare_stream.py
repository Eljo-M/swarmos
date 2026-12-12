"""Write a deterministic big-endian stream for the Go proof benchmark."""
import struct
import sys

if __package__:
    from . import aci_shift as experiment
else:
    import aci_shift as experiment


def emit(out):
    for seed in experiment.SEEDS:
        calibration, scores, _ = experiment._sample(seed)
        for arm in ("aci", "aci_conservative"):
            trace = experiment._run(calibration, scores, *experiment.ARMS[arm])
            out.write(struct.pack(">II", len(calibration), len(scores)))
            out.write(struct.pack(f">{len(calibration)}d", *calibration))
            for pair, err, hit in zip(scores, trace.errors, trace.supported_accepts, strict=True):
                out.write(struct.pack(">ddBB", *pair, err, hit))


if __name__ == "__main__":
    emit(sys.stdout.buffer)
