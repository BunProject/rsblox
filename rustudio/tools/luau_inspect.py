#!/usr/bin/env python3
"""Read-only Luau v14 instruction/constant inspection for the pinned Windows UI.

Uses the unchanged vendored Luau wire format and opcode declarations. Original
opcodes are decoded separately from AUX words. This is a disassembler and a
strict straight-line data-table extractor, not recovered Lua source or an
implementation of Roblox services. Unknown data-producing calls/control flow
are rejected by --table rather than replaced with mock values.
"""
import argparse
from dataclasses import dataclass
from functools import cache
import hashlib
import json
from pathlib import Path
import re
import struct
import zipfile

from inspect_client import MODEL, modules

ROOT = Path(__file__).resolve().parents[1]
LUAU = ROOT / "upstream/vendor/luau0-src/luau/Common/include/Luau"


class Reader:
    def __init__(self, data):
        self.data = data
        self.pos = 10

    def take(self, size):
        end = self.pos + size
        if end > len(self.data):
            raise ValueError("Truncated bytecode")
        value = self.data[self.pos:end]
        self.pos = end
        return value

    def byte(self):
        return self.take(1)[0]

    def varint(self):
        value = 0
        for shift in range(0, 70, 7):
            byte = self.byte()
            value |= (byte & 127) << shift
            if byte < 128:
                return value
        raise ValueError("Invalid bytecode varint")

    def unpack(self, fmt):
        return struct.unpack(fmt, self.take(struct.calcsize(fmt)))


@dataclass
class Proto:
    name: str | None
    registers: int
    parameters: int
    upvalues: int
    code: tuple
    constants: list
    children: list


def parse(data):
    if data[8:10] != b"\x0e\x03":
        raise ValueError("Only pinned Luau v14/type-v3 bytecode is supported")
    reader = Reader(data)
    strings = [None] + [
        reader.take(reader.varint()).decode("utf8", errors="backslashreplace")
        for _ in range(reader.varint())
    ]
    while reader.byte():
        reader.varint()
    protos = []
    for _ in range(reader.varint()):
        size = reader.varint()
        end = reader.pos + size
        registers, parameters, upvalues, vararg, flags = reader.unpack("<BBBBB")
        reader.take(reader.varint())
        code = reader.unpack("<" + "I" * reader.varint())
        constants = []
        for _ in range(reader.varint()):
            tag = reader.byte()
            match tag:
                case 0:
                    value = None
                case 1:
                    value = bool(reader.byte())
                case 2:
                    value = reader.unpack("<d")[0]
                case 3:
                    value = strings[reader.varint()]
                case 4:
                    value = ("import", reader.unpack("<I")[0])
                case 5:
                    value = ("table-keys", [reader.varint() for _ in range(reader.varint())])
                case 6:
                    value = ("closure", reader.varint())
                case 7:
                    value = ("vector", reader.unpack("<ffff"))
                case 8:
                    value = ("table-values", [(reader.varint(), reader.unpack("<i")[0]) for _ in range(reader.varint())])
                case 9:
                    negative = reader.byte()
                    value = reader.varint() * (-1 if negative else 1)
                case 10:
                    name = reader.varint()
                    private_fields, private_methods = reader.byte(), reader.byte()
                    fields, methods = reader.varint(), reader.varint()
                    value = ("class", name, [reader.varint() for _ in range(fields + methods - private_fields - private_methods)])
                case 11:
                    value = ("vector-double", reader.unpack("<dddd"))
                case _:
                    raise ValueError(f"Unknown constant tag {tag}")
            constants.append(value)
        children = [reader.varint() for _ in range(reader.varint())]
        reader.varint()  # source line, not a bytecode address
        name = strings[reader.varint()]
        if reader.pos > end or end > len(data):
            raise ValueError("Invalid proto byte boundary")
        reader.pos = end  # line/debug/feedback data, per v14's sized-proto format
        protos.append(Proto(name, registers, parameters, upvalues, code, constants, children))
    main = reader.varint()
    if main >= len(protos):
        raise ValueError("Invalid main proto")
    return protos, main


@cache
def opcode_definitions():
    header = (LUAU / "Bytecode.h").read_text()
    names = re.findall(r"^    LOP_(\w+),?\s*$", header, re.MULTILINE)
    lengths = (LUAU / "BytecodeUtils.h").read_text().split("return 2;", 1)[0]
    auxiliary = set(re.findall(r"case LOP_(\w+):", lengths))
    return names[:-1], auxiliary


def instructions(proto):
    names, auxiliary = opcode_definitions()
    pc = 0
    while pc < len(proto.code):
        word = proto.code[pc]
        opcode = ((word & 255) * 203) & 255  # inverse of the client's x227 opcode encoding
        if opcode >= len(names):
            raise ValueError(f"Unknown opcode {opcode} at instruction {pc}")
        name = names[opcode]
        length = 1 + (name in auxiliary)
        aux = proto.code[pc + 1] if length == 2 else None
        a, b, c = (word >> 8) & 255, (word >> 16) & 255, word >> 24
        d = struct.unpack("<h", struct.pack("<H", word >> 16))[0]
        yield pc, name, a, b, c, d, aux
        pc += length


def import_name(proto, identifier):
    count = identifier >> 30
    indices = [(identifier >> shift) & 1023 for shift in (20, 10, 0)]
    return ".".join(proto.constants[index] for index in indices[:count])


def constant(proto, index):
    value = proto.constants[index]
    if not isinstance(value, tuple):
        return value
    match value[0]:
        case "import":
            return import_name(proto, value[1])
        case "table-keys":
            return {constant(proto, key): 0 for key in value[1]}
        case "table-values":
            return {constant(proto, key): constant(proto, item) if item >= 0 else 0 for key, item in value[1]}
        case _:
            return value


def describe(proto, instruction):
    pc, op, a, b, c, d, aux = instruction
    match op:
        case "LOADNIL":
            return f"R{a} = nil"
        case "LOADB":
            return f"R{a} = {bool(b)}; skip {c}"
        case "LOADN":
            return f"R{a} = {d}"
        case "LOADK" | "DUPTABLE" | "DUPCLOSURE":
            return f"R{a} = {constant(proto, d & 65535)!r} (K{d & 65535})"
        case "LOADKX":
            return f"R{a} = {constant(proto, aux)!r} (K{aux})"
        case "MOVE":
            return f"R{a} = R{b}"
        case "GETUPVAL":
            return f"R{a} = U{b}"
        case "SETUPVAL":
            return f"U{b} = R{a}"
        case "GETIMPORT":
            return f"R{a} = {import_name(proto, aux)}"
        case "GETGLOBAL":
            return f"R{a} = global[{proto.constants[aux]!r}]"
        case "GETTABLEKS" | "GETUDATAKS":
            key = aux & 65535 if op == "GETUDATAKS" else aux
            return f"R{a} = R{b}[{proto.constants[key]!r}]"
        case "SETTABLEKS" | "SETUDATAKS":
            key = aux & 65535 if op == "SETUDATAKS" else aux
            return f"R{b}[{proto.constants[key]!r}] = R{a}"
        case "GETTABLE":
            return f"R{a} = R{b}[R{c}]"
        case "SETTABLE":
            return f"R{b}[R{c}] = R{a}"
        case "GETTABLEN":
            return f"R{a} = R{b}[{c + 1}]"
        case "SETTABLEN":
            return f"R{b}[{c + 1}] = R{a}"
        case "NEWTABLE":
            return f"R{a} = {{}} (array capacity {aux})"
        case "SETLIST":
            values = f"R{b}..top" if c == 0 else ", ".join(f"R{register}" for register in range(b, b + c - 1))
            return f"R{a}[{aux}:] = {values}"
        case "NAMECALL" | "NAMECALLUDATA":
            key = aux & 65535 if op == "NAMECALLUDATA" else aux
            return f"R{a}, R{a + 1} = R{b}:{proto.constants[key]}"
        case "CALL" | "CALLFB":
            arguments = f"R{a + 1}..top" if b == 0 else ", ".join(f"R{register}" for register in range(a + 1, a + b))
            results = "all" if c == 0 else str(c - 1)
            return f"R{a}({arguments}); returns={results}"
        case "NEWCLOSURE":
            return f"R{a} = function proto#{proto.children[d]}"
        case "CAPTURE":
            return f"capture type={a} source={b}"
        case "RETURN":
            if b == 0:
                return f"return R{a}..top"
            return "return " + ", ".join(f"R{register}" for register in range(a, a + b - 1))
        case "JUMP" | "JUMPBACK":
            return f"goto {pc + 1 + d}"
        case "JUMPIF" | "JUMPIFNOT":
            return f"{op} R{a} -> {pc + 1 + d}"
        case "JUMPXEQKS" | "JUMPXEQKN":
            return f"{op} R{a}, {constant(proto, aux & 0xffffff)!r}, NOT={bool(aux >> 31)} -> {pc + 1 + d}"
        case "ADDK" | "SUBK" | "MULK" | "DIVK" | "MODK" | "POWK" | "IDIVK" | "ANDK" | "ORK":
            return f"R{a} = {op}(R{b}, {constant(proto, c)!r})"
        case _:
            return f"{op} A={a} B={b} C={c} D={d} AUX={aux}"


class Reference(str):
    """An unresolved global/enum name, never an executable host function."""


def data_table(proto, arguments=()):
    registers = [None] * proto.registers
    if len(arguments) != proto.parameters:
        raise ValueError(f"Function requires {proto.parameters} explicit data arguments")
    registers[:proto.parameters] = arguments
    for instruction in instructions(proto):
        pc, op, a, b, c, d, aux = instruction
        match op:
            case "PREPVARARGS" | "NOP" | "FASTCALL" | "FASTCALL1" | "FASTCALL2" | "FASTCALL2K" | "FASTCALL3":
                continue
            case "LOADNIL":
                registers[a] = None
            case "LOADB" if c == 0:
                registers[a] = bool(b)
            case "LOADN":
                registers[a] = d
            case "LOADK" | "DUPTABLE":
                registers[a] = constant(proto, d & 65535)
            case "LOADKX":
                registers[a] = constant(proto, aux)
            case "MOVE":
                registers[a] = registers[b]
            case "MUL":
                registers[a] = registers[b] * registers[c]
            case "NEWTABLE":
                registers[a] = {}
            case "GETIMPORT":
                registers[a] = Reference(import_name(proto, aux))
            case "GETGLOBAL":
                registers[a] = Reference(proto.constants[aux])
            case "GETTABLEKS" | "GETUDATAKS":
                key = aux & 65535 if op == "GETUDATAKS" else aux
                source = registers[b]
                if isinstance(source, dict):
                    registers[a] = source.get(proto.constants[key])
                    continue
                if isinstance(source, Reference):
                    registers[a] = Reference(f"{source}.{proto.constants[key]}")
                    continue
                raise ValueError(f"Not a data-only lookup at {pc}: {source!r}")
            case "SETTABLEKS" | "SETUDATAKS":
                key = aux & 65535 if op == "SETUDATAKS" else aux
                registers[b][proto.constants[key]] = registers[a]
            case "SETTABLE":
                registers[b][registers[c]] = registers[a]
            case "SETTABLEN":
                registers[b][c + 1] = registers[a]
            case "SETLIST" if c > 0:
                for index in range(c - 1):
                    registers[a][aux + index] = registers[b + index]
            case "CALL" | "CALLFB" if b > 0 and c == 2:
                name = registers[a]
                values = registers[a + 1:a + b]
                if not isinstance(name, Reference):
                    raise ValueError(f"Not a data-only constructor at {pc}: {name!r}")
                match name:
                    case "Color3.fromRGB":
                        registers[a] = {"Color3": [value / 255 for value in values]}
                    case "Color3.new":
                        registers[a] = {"Color3": values or [0, 0, 0]}
                    case "Vector2.new" | "Vector3.new" | "UDim.new" | "UDim2.new" | "UDim2.fromOffset" | "UDim2.fromScale" | "Font.new":
                        registers[a] = {str(name): values}
                    case _:
                        raise ValueError(f"Not a data-only constructor at {pc}: {name}")
            case "RETURN" if b == 2:
                return registers[a]
            case _:
                raise ValueError(f"Not a straight-line data table: instruction {pc} {op}")
    raise ValueError("No data-table return")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("archive", type=Path)
    parser.add_argument("--module", help="Exact module name")
    parser.add_argument("--module-id", type=int, help="Exact module index, disambiguating duplicate names")
    parser.add_argument("--proto", type=int, help="Only one function prototype")
    parser.add_argument("--function", help="Exact function/factory name, preserving case")
    parser.add_argument("--refers-proto", type=int, help="Find functions containing this child/closure prototype")
    parser.add_argument("--contains", help="Regex filtering function name/constants")
    parser.add_argument("--constants", action="store_true")
    parser.add_argument("--table", action="store_true", help="Extract a data-only main/selected function as JSON")
    parser.add_argument("--scale", type=float, help="Explicit numeric argument for a selected token-generator function")
    parser.add_argument("--list-functions", action="store_true")
    args = parser.parse_args()
    if args.module is None and args.module_id is None:
        parser.error("select --module or --module-id")
    if args.table and (args.function is not None or args.refers_proto is not None):
        parser.error("--table selects a numeric --proto, not --function/--refers-proto")
    with zipfile.ZipFile(args.archive) as archive:
        model = archive.read(MODEL)
    for index, name, source, _, _ in modules(model, full_names=True):
        if args.module is not None and name.rsplit("/", 1)[-1] != args.module:
            continue
        if args.module_id is not None and index != args.module_id:
            continue
        protos, entry = parse(source)
        if args.table:
            selected = entry if args.proto is None else args.proto
            print(json.dumps(data_table(protos[selected], () if args.scale is None else (args.scale,)), indent=2, ensure_ascii=False))
            continue
        print(f"Module #{index} {name}; SHA256={hashlib.sha256(source).hexdigest()}; main={entry}")
        for number, proto in enumerate(protos):
            if args.proto is not None and number != args.proto:
                continue
            if args.function is not None and proto.name != args.function:
                continue
            if args.refers_proto is not None and args.refers_proto not in proto.children and ("closure", args.refers_proto) not in proto.constants:
                continue
            if args.contains and not re.search(args.contains, repr((proto.name, proto.constants)), re.IGNORECASE):
                continue
            print(f"\nFunction #{number} {proto.name!r}: parameters={proto.parameters}, upvalues={proto.upvalues}, registers={proto.registers}, words={len(proto.code)}")
            if args.list_functions:
                continue
            if args.constants:
                for i, value in enumerate(proto.constants):
                    print(f"  K{i} = {value!r}")
            for instruction in instructions(proto):
                print(f"  {instruction[0]:05d} {describe(proto, instruction)}")


if __name__ == "__main__":
    main()
