# Independent Linux seat checks

Run `python3 -B eval/seat_isolation/desktop_profile.py desktop/guest` from a combined checkout to check the disposable desktop profile. The test compares the packaged arguments to the independent runtime allowlist with the history bind removed. It checks an active host listener, mount limits, absence of history, namespace separation and invalid requests before launching two editors with the maximum number of anonymous descriptors. Each reported size is metadata. No large input files are allocated. Captured PNGs, frame order, typed text and final editor readbacks are checked locally. The test uses the packaged worker only after checking its digest. It does not start a Windows application or load a model.

This harness exercises the reviewed inventory and duplicate report workers. It uses two actual Xvfb displays, editors and temporary job directories. It never connects to the host display. It cannot run arbitrary agent programs. A different guest revision requires review and a new source digest. The executable passed as the volume helper must be built locally from trusted source.

Use a non-root account with user namespaces enabled on x86-64 Ubuntu 24.04. Install bubblewrap, xvfb, xterm, xfonts-base, python3-xlib, python3-pil, nano, g++ and libssl-dev in the guest. From the repository root, with the matching desktop checkout available, use these commands.

```sh
set -eu
d=$(mktemp -d)
g++ -std=c++20 -O3 -Wall -Wextra -Werror -Iengine eval/seat_isolation/volume.cpp \
    engine/storage/cow_fs.cpp -lcrypto -o "$d/volume"
python3 -B eval/seat_isolation/exercise.py "$d/volume" desktop/guest/seat.py
```

The independent fixture is three anonymous file descriptors with two equal references and one unique reference. No user file contents enter the worker. The harness checks each decoded frame, focus surface, typed report, saved result and overlap of the observed frame intervals. Clock values use the same Linux monotonic clock. Frame hashes authenticate nothing on their own.

## Storage and permissions

The supervisor holds an exclusive directory lease. Mounts contain selected read-only system runtime directories, a minimal device tree, a private process view, private temporary directories and one read-only history. The editor writes to bounded temporary storage. The supervisor compares the returned report with its own expected bytes before publishing a new immutable-by-convention file in that seat's volume. The worker cannot choose the published filename or mount its snapshot store. Reopening the seat verifies file hashes. The integration test removes only its own temporary data at the end. A caller can use a stable private Linux directory with Seat to retain a volume across starts.

Restore requires a reviewed current root and a verified target. A durable intent allows recovery on either side of the kernel directory exchange. A different current root stops recovery. The tests persist the intermediate states and reopen the volume, simulating interrupted control flow. They do not cut power. Durations cover the helper's kernel operations including verification. They exclude process startup. The snapshot implementation stores content-addressed data and may copy bytes.

## Limits

Use only the pinned worker with trusted host software. This is a local guest experiment, not approval to execute hostile code. The caller must own an exclusive private base on the Linux filesystem, free of nested mounts. Leases coordinate cooperating writers. An independent process running as the supervisor's user is outside this boundary. The process checks use a separate instance of the same sandbox profile. They test isolation relative to the parent, denied host loopback, read-only history, different seat files and absent host paths. They do not prove hardware isolation, full resource accounting or absence of kernel vulnerabilities. The Windows desktop launcher has a separate integration path.
