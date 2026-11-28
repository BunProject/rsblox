#!/usr/bin/env python3
"""Read-only inspection of UniversalApp module names, bytecode strings and EXE offsets.

Requires: python3 -m pip install lz4 zstandard
Source properties are compiled bytecode, NOT recovered Lua source.
"""
import argparse
import hashlib
from pathlib import Path
import struct
import zipfile

import lz4.block
import zstandard

MODEL = "ExtraContent/models/UniversalApp/UniversalApp.rbxm"


def read_string(data, offset):
    length = struct.unpack_from("<I", data, offset)[0]
    end = offset + 4 + length
    if end > len(data):
        raise ValueError("Truncated model string")
    return data[offset + 4:end], end


def referents(data, offset, count):
    """Decode the model's byte-interleaved, zigzag/delta encoded referents."""
    values = []
    previous = 0
    for index in range(count):
        value = int.from_bytes(bytes(data[offset + index + byte * count] for byte in range(4)), "big")
        previous += (value >> 1) ^ -(value & 1)
        values.append(previous)
    return values


def modules(blob, full_names=False):
    if not blob.startswith(b"<roblox!"):
        raise ValueError("Not a binary Roblox model")
    classes = {}
    properties = {}
    offset = 32
    parents = {}
    while offset + 16 <= len(blob):
        kind, compressed, uncompressed, _ = struct.unpack_from("<4sIII", blob, offset)
        payload = blob[offset + 16:offset + 16 + (compressed or uncompressed)]
        if compressed:
            payload = (
                zstandard.ZstdDecompressor().decompress(payload, max_output_size=uncompressed)
                if payload.startswith(b"\x28\xb5\x2f\xfd")
                else lz4.block.decompress(payload, uncompressed_size=uncompressed)
            )
        if kind == b"INST":
            class_id = struct.unpack_from("<I", payload)[0]
            name, pos = read_string(payload, 4)
            count = struct.unpack_from("<I", payload, pos + 1)[0]
            classes[class_id] = (name, count, referents(payload, pos + 5, count) if full_names else [])
        if kind == b"PROP":
            class_id = struct.unpack_from("<I", payload)[0]
            name, pos = read_string(payload, 4)
            if name in (b"Name", b"Source") and payload[pos] in (1, 29):
                values = []
                pos += 1
                for _ in range(classes[class_id][1]):
                    value, pos = read_string(payload, pos)
                    values.append(value)
                properties[class_id, name] = (offset, values)
        if full_names and kind == b"PRNT":
            if payload[0] != 0:
                raise ValueError("Unsupported parent chunk version")
            count = struct.unpack_from("<I", payload, 1)[0]
            parents.update(zip(referents(payload, 5, count), referents(payload, 5 + 4 * count, count)))
        offset += 16 + (compressed or uncompressed)
        if kind == b"END\x00":
            break
    names_by_ref = {
        reference: name.decode()
        for class_id, (_, _, refs) in classes.items()
        for reference, name in zip(refs, properties[class_id, b"Name"][1])
    } if full_names else {}
    for class_id, (kind, _, refs) in classes.items():
        if kind != b"ModuleScript":
            continue
        name_offset, names = properties[class_id, b"Name"]
        source_offset, sources = properties[class_id, b"Source"]
        for index, (name, source) in enumerate(zip(names, sources)):
            full_name = name.decode()
            if full_names:
                reference = parents[refs[index]]
                while reference != -1:
                    full_name = names_by_ref[reference] + "/" + full_name
                    reference = parents[reference]
            yield index, full_name, source, name_offset, source_offset


def bytecode_strings(data):
    # This client version stores an eight-byte protected-string prefix,
    # followed by Luau bytecode version 14 and type encoding version 3.
    if len(data) < 10 or data[8:10] != b"\x0e\x03":
        raise ValueError("Unsupported bytecode header; do not interpret as source")
    offset = 10

    def varint():
        nonlocal offset
        value = 0
        for shift in range(0, 35, 7):
            byte = data[offset]
            offset += 1
            value |= (byte & 127) << shift
            if byte < 128:
                return value
        raise ValueError("Invalid bytecode varint")

    count = varint()
    for _ in range(count):
        length = varint()
        end = offset + length
        if end > len(data):
            raise ValueError("Truncated bytecode string")
        yield offset, data[offset:end].decode("utf-8", errors="backslashreplace")
        offset = end


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("archive", type=Path)
    parser.add_argument("--module", help="Exact module name; show its bytecode string table")
    parser.add_argument("--filter", default="home|navigation|tokens|dark|desktop|colors", help="Case-insensitive module-name terms separated by |")
    parser.add_argument("--exe", type=Path, help="Optional EXE to inspect; otherwise inspect ZIP's official RobloxPlayerBeta.exe")
    parser.add_argument("--paths", action="store_true", help="Show full instance paths, disambiguating palettes/modules")
    args = parser.parse_args()
    with zipfile.ZipFile(args.archive) as archive:
        model = archive.read(MODEL)
        executable = args.exe.read_bytes() if args.exe else archive.read("RobloxPlayerBeta.exe")
    print(f"Model: {MODEL}\nModel SHA256: {hashlib.sha256(model).hexdigest()}")
    terms = args.filter.lower().split("|")
    for index, name, source, name_offset, source_offset in modules(model, full_names=args.paths):
        if args.module and name != args.module and name.rsplit("/", 1)[-1] != args.module:
            continue
        if not args.module and not any(term in name.lower() for term in terms):
            continue
        print(f"Module #{index}: {name}; bytecode={len(source)} bytes; compressed Name PROP @0x{name_offset:x}, Source PROP @0x{source_offset:x}")
        if args.module:
            for offset, value in bytecode_strings(source):
                print(f"  bytecode-string +0x{offset:x}: {value!r}")
    print(f"\nEXE: {args.exe or 'ZIP:RobloxPlayerBeta.exe'}\nEXE SHA256: {hashlib.sha256(executable).hexdigest()}")
    for term in [b"rbxasset://models/UniversalApp/UniversalApp.rbxm", b"discovery-api/v2/home-page", b"HomePageSduiCollectionLayout", b"BuilderSans-Regular.otf", b"HomePageInteractive"]:
        offset = executable.find(term)
        print(f"  {term.decode()}: file offset {hex(offset) if offset >= 0 else 'not found'}")


if __name__ == "__main__":
    main()
