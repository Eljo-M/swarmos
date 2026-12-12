# SPDX-License-Identifier: MIT
"""Check one PowerPoint render and its signed research export entirely offline.

Provide stationary local folders and independent trusted pins. The slide pin
contains {anchor, worker}, where worker is the approved SwarmActions.exe
SHA-256. The research pin contains {anchor, source_anchor, plan_hash}. Use
--source-proof to check the preceding redacted acquisition chain as well.
Select --algorithm ES256-TPM-PCP only for that independently expected profile.

The checker reads bounded package and PNG data. It never starts Office,
renders content, calls a model or prints source text. It verifies signed
commitments, sequence, image structure and exact output bytes. It cannot
prove historical consent, installed software, actual app execution, visual
fidelity, factual accuracy or hardware attestation.
"""
import argparse
from io import BytesIO
import json
from pathlib import Path
import re
import struct
import sys
from zipfile import ZipFile, BadZipFile
import zlib

if __package__:
    from . import check_browser as browser
else:
    import check_browser as browser

fmt, work = browser.fmt, browser.work
require, load, binary, integer = fmt.require, fmt.load, fmt.binary, fmt.integer
digest, encode = fmt.digest, fmt.encode
SIZE = [1600, 900]
LIMIT = 8 * 1024 * 1024
PROFILE = "research.powerpoint.v1"
POLICY = PROFILE + "/verified-local-deck/read-only/hidden/macro-disabled/no-repair/png-only"


def raster(raw):
    """Decode only the fixed, non-interlaced indexed or RGB(A) export profile."""
    require(45 <= len(raw) <= LIMIT and raw.startswith(b"\x89PNG\r\n\x1a\n"), "invalid PNG")
    pos, channels = 8, 0
    metadata = {b"sRGB": 1, b"gAMA": 4, b"pHYs": 9, b"cHRM": 32, b"bKGD": 6}
    palette, started = None, False
    payload = bytearray()
    while True:
        require(pos + 12 <= len(raw), "truncated PNG")
        size, tag = struct.unpack_from(">I4s", raw, pos)
        end = pos + 8 + size
        require(end + 4 <= len(raw) and zlib.crc32(raw[pos+4:end]) == struct.unpack_from(">I", raw, end)[0],
                "invalid chunk checksum")
        body, pos = raw[pos+8:end], end+4
        if not channels:
            require(tag == b"IHDR" and size == 13, "missing header")
            w, h, depth, mode, comp, filt, interlace = struct.unpack(">IIBBBBB", body)
            require([w, h] == SIZE and depth == 8 and mode in (2, 3, 6) and not (comp or filt or interlace),
                    "wrong slide dimensions or mode")
            channels = {2: 3, 3: 1, 6: 4}[mode]
            if channels == 1:
                metadata[b"bKGD"] = 1
        elif tag == b"PLTE":
            require(channels == 1 and not started and palette is None and 3 <= size <= 768 and size % 3 == 0,
                    "bad palette")
            palette = [body[i:i+3] for i in range(0, size, 3)]
        elif tag == b"IDAT":
            require(channels != 1 or palette, "missing palette")
            started = True
            payload.extend(body)
        elif tag == b"IEND":
            require(not size and pos == len(raw) and payload, "unexpected PNG trailer")
            break
        else:
            require(not started and metadata.pop(tag, None) == size, "unexpected PNG metadata")
            if tag in (b"sRGB", b"gAMA", b"cHRM"):
                require(palette is None, "unexpected color profile order")
            if tag == b"pHYs":
                require(body[8] <= 1, "bad resolution unit")
            if tag == b"sRGB":
                require(body[0] <= 3, "bad color intent")
            if tag == b"gAMA":
                require(any(body), "invalid gamma")
            if tag == b"bKGD":
                require(palette and body[0] < len(palette) if channels == 1 else not any(body[::2]),
                        "bad background color")
    stride = SIZE[0]*channels + 1
    expected = SIZE[1]*stride
    reader = zlib.decompressobj()
    pixels = reader.decompress(payload, expected + 1)
    require(reader.eof and not reader.unused_data and not reader.unconsumed_tail and len(pixels) == expected
            and max(pixels[::stride]) <= 4, "invalid compressed scanlines")
    require(variation(pixels, stride, channels, palette), "blank image")


def paeth(left, up, diagonal):
    dl, du = abs(up-diagonal), abs(left-diagonal)
    dd = abs(left+up-2*diagonal)
    if dl <= du and dl <= dd:
        return left
    return up if du <= dd else diagonal


def variation(data, stride, channels, palette=None):
    # Match the desktop's threshold of 128 visible pixels differing from the
    # first. Every palette sample must be in range, even after that threshold.
    first = data[1:1+channels]
    if palette:
        require(first[0] < len(palette), "invalid first sample")
        distinct = bytes(int(color != palette[first[0]]) for color in palette).ljust(256, b"\0")
    previous = bytearray(stride-1)
    changed = 0
    for row in range(0, len(data), stride):
        kind, line = data[row], bytearray(data[row+1:row+stride])
        if kind:
            for i in range(len(line)):
                left = line[i-channels] if i >= channels else 0
                up = previous[i]
                if kind == 1:
                    offset = left
                elif kind == 2:
                    offset = up
                elif kind == 3:
                    offset = (left+up)//2
                else:
                    offset = paeth(left, up, previous[i-channels] if i >= channels else 0)
                line[i] = (line[i] + offset) & 255
        if palette:
            require(max(line) < len(palette), "invalid palette sample")
            changed += line.translate(distinct).count(1)
            previous = line
            continue
        for i in range(0, len(line), channels):
            if (channels == 3 or line[i+3]) and line[i:i+channels] != first:
                changed += 1
                if changed == 128:
                    return True
        previous = line
    return changed >= 128


def inspect(folder, pin, bundle, bundle_pin, proof, algorithm):
    folder, bundle = fmt.directory(folder), fmt.directory(bundle)
    roots = [folder, bundle]
    if proof is not None:
        proof = fmt.directory(proof)
        roots.append(proof)
    for i, root in enumerate(roots):
        require(all(not root.is_relative_to(d) and not d.is_relative_to(root) for d in roots[:i]),
                "overlapping evidence")
        require(all(not Path(p).absolute().is_relative_to(root) for p in (pin, bundle_pin)),
                "pins must be separate")
    trusted = fmt.external(pin, folder)
    fmt.fields(trusted, "anchor worker")
    binary(trusted["worker"], 32)
    prior = fmt.external(bundle_pin, bundle)
    source = prior["anchor"]
    reviewed = fmt.verify(bundle, bundle_pin, proof, algorithm=algorithm)
    source_hash = reviewed["files"]["Briefing.pptx"]
    deck = load(bundle/"Briefing.pptx", LIMIT)
    require(digest(deck) == source_hash, "changed presentation")
    with ZipFile(BytesIO(deck)) as package:
        names = [name for name in package.namelist() if re.fullmatch(r"ppt/slides/slide[0-9]+\.xml", name)]
    count = len(names)
    integer(count, 1, 20)
    require(set(names) == {f"ppt/slides/slide{i+1}.xml" for i in range(count)}, "unexpected slide set")
    names = [f"Slide-{i+1:02}.png" for i in range(count)]
    fmt.inventory(folder, set(names) | {"plan.json", "files.json", "receipts.jsonl", "anchor.json"})
    schemas = work.validators()
    anchor = trusted["anchor"]
    fmt.fields(anchor, browser.ANCHOR_KEYS)
    fmt.anchor(anchor, count+4, schemas, algorithm=algorithm)
    require(anchor["public_key"] == source["public_key"] and
            all(anchor[k] not in (source[k], prior["source_anchor"][k]) for k in ("run", "nonce", "final_hash")),
            "unexpected signer or reused run")
    # Pins themselves may be pretty-printed or sorted. Disk bytes use Rust's field order.
    def ordered(a):
        return {k: a[k] for k in browser.ANCHOR_KEYS.split()}
    require(load(folder/"anchor.json", 4096) == encode(ordered(anchor)), "different anchor")
    policy = digest(encode([POLICY, trusted["worker"]]))
    raw = encode([PROFILE, anchor["run"], ordered(source), source_hash, count, SIZE, policy])
    require(load(folder/"plan.json", 16384) == raw, "wrong render plan")
    plan_hash = digest(raw)
    events = fmt.ledger(load(folder/"receipts.jsonl", 131072), anchor, plan_hash, policy,
                        schemas, algorithm=algorithm)
    before = source_hash
    expected = [("powerpoint.review", "prepared", source["final_hash"], plan_hash),
                ("powerpoint.opened", "observed", plan_hash, source_hash)]
    manifest = []
    seen = set()
    for i, name in enumerate(names, 1):
        png = load(folder/name, LIMIT)
        after = digest(png)
        require(after not in seen and events[i+1][3] == after, "unexpected slide bytes")
        seen.add(after)
        raster(png)
        manifest.append(dict(name=name, hash=after, bytes=len(png)))
        expected.append((f"powerpoint.slide.{i}", "verified", before, after))
        before = after
    files = encode(manifest)
    require(load(folder/"files.json", 16384) == files, "changed slide inventory")
    expected += [("powerpoint.closed", "observed", before, source_hash),
                 ("powerpoint.finish", "verified", source_hash, digest(files))]
    require(events == expected, "invalid operation sequence")
    return dict(slides=count, width=SIZE[0], height=SIZE[1], receipts=len(events), algorithm=algorithm,
                image_bytes_checked=True, signed_research_export_checked=True,
                acquisition_chain_checked=reviewed["source_chain_verified"],
                rendering_fidelity_checked=False, hardware_attested=False, execution_replayed=False)


def verify(folder, pin, bundle, bundle_pin, *, source_proof=None, algorithm=work.SOFTWARE):
    try:
        return inspect(folder, pin, bundle, bundle_pin, source_proof, algorithm)
    except (OSError, ValueError, TypeError, IndexError, KeyError, AttributeError, OverflowError, RuntimeError,
            RecursionError, struct.error, BadZipFile, zlib.error):
        raise work.Rejected("malformed PowerPoint evidence") from None


def main():
    cli = argparse.ArgumentParser(description=__doc__)
    cli.add_argument("folder")
    cli.add_argument("pin")
    cli.add_argument("bundle")
    cli.add_argument("bundle_pin")
    cli.add_argument("--source-proof")
    work.algorithm_arg(cli)
    args = cli.parse_args()
    try:
        result = verify(args.folder, args.pin, args.bundle, args.bundle_pin,
                        source_proof=args.source_proof, algorithm=args.algorithm)
    except work.Rejected:
        sys.exit("PowerPoint verification failed. Check the trusted pins, source package and image records.")
    print(json.dumps(result, indent=2))


if __name__ == "__main__":
    main()
