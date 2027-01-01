"""Check local, existing-system visual receipts for Jira Desk desktop fixtures."""

import argparse
import hashlib
import json
from pathlib import Path
import re
import struct
import zlib


def require(condition, message):
    if not condition:
        raise ValueError(message)


def text(record, key):
    value = record.get(key)
    require(isinstance(value, str) and value.strip(), f"Missing or invalid {key}")
    return value


def records(record, key):
    values = record.get(key)
    require(isinstance(values, list) and values and all(isinstance(v, dict) for v in values),
            f"Expected a nonempty list of {key}")
    return values


def file_bytes(directory, entry):
    path = directory / text(entry, "path")
    require(path.is_file(), f"Missing local file {path}")
    data = path.read_bytes()
    require(data and hashlib.sha256(data).hexdigest() == text(entry, "sha256"),
            f"Empty or stale file {path}")
    return data


def check_png(data, size, path):
    # Validate chunk boundaries and checksums without decoding the screenshot.
    error = f"Invalid PNG {path}"
    require(data.startswith(b"\x89PNG\r\n\x1a\n\x00\x00\x00\rIHDR") and len(data) >= 33, error)
    actual = struct.unpack_from(">II", data, 16)
    require(actual == size, f"{path} has size {actual}, expected {size}")
    pos, compressed = 8, 0
    while pos + 12 <= len(data):
        length, kind = struct.unpack_from(">I4s", data, pos)
        end = pos + 8 + length
        require(end + 4 <= len(data), error)
        require(zlib.crc32(data[pos + 4:end]) == struct.unpack_from(">I", data, end)[0], error)
        pos = end + 4
        if kind == b"IDAT":
            compressed += length
        if kind == b"IEND":
            require(not length and compressed and pos == len(data), error)
            return
    raise ValueError(error)


def verify_check(directory, check):
    name = text(check, "id")
    require(check.get("status") == "pass", f"{name} did not pass")
    text(check, "state")
    text(check, "observed")
    steps = check.get("steps")
    require(isinstance(steps, list) and steps and all(isinstance(s, str) and s.strip() for s in steps),
            f"{name} needs reproduction steps")
    env = check.get("environment")
    require(isinstance(env, dict) and env.get("kind") == "device", f"{name} needs a native device")
    viewport = env.get("width"), env.get("height")
    require(all(type(n) is int and n > 0 for n in viewport), f"Invalid viewport for {name}")
    match = re.search(r"(?<![\w.])(\d+(?:\.\d+)?)\s*[×x](?!\w)", text(env, "name"))
    scale = float(match[1]) if match else 1
    require(scale >= 1 and scale < float("inf"), f"Invalid scale for {name}")
    size = tuple(round(n * scale) for n in viewport)

    images = {}
    for artifact in records(check, "artifacts"):
        role = text(artifact, "role")
        if role == "previous desktop pass":
            role = "before"
        require(artifact.get("kind") == "image" and role in ("result", "before") and role not in images,
                f"Invalid or duplicate image role in {name}")
        path = (directory / text(artifact, "path")).resolve()
        require(path not in images.values(), f"Reused before and result file in {name}")
        images[role] = path
        check_png(file_bytes(directory, artifact), size, artifact["path"])
    require("result" in images, f"Missing result for {name}")
    return len(images)


def verify(path):
    receipt = json.loads(path.read_text(encoding="utf-8"))
    require(isinstance(receipt, dict) and receipt.get("schemaVersion") == "uizze.visual-evidence.v1",
            "Invalid visual evidence receipt")
    require(receipt.get("platform") in ("macos", "linux-wayland"), "Unsupported desktop platform")
    require(receipt.get("comparison") == "existing-system", "Expected an existing-system comparison")
    require(receipt.get("unresolved") == [], "Expected an empty unresolved list")
    text(receipt, "scope")
    text(receipt, "baseline")
    sources = records(receipt, "sources")
    for source in sources:
        file_bytes(path.parent, source)

    required = set()
    for item in records(receipt, "requiredChecks"):
        name = text(item, "id")
        require(item.get("kind") == "visual" and name not in required, f"Invalid declaration for {name}")
        required.add(name)
    images = 0
    checks = records(receipt, "checks")
    for check in checks:
        name = text(check, "id")
        require(name in required, f"Undeclared or duplicate check {name}")
        images += verify_check(path.parent, check)
        required.remove(name)
    require(not required, f"Missing checks {sorted(required)}")
    return f"Verified {len(checks)} {receipt['platform']} checks, {images} PNGs and {len(sources)} sources"


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("receipt", type=Path)
    args = parser.parse_args()
    try:
        print(verify(args.receipt))
    except (OSError, ValueError, OverflowError) as error:
        parser.exit(1, f"Desktop evidence failed — {error}\n")
