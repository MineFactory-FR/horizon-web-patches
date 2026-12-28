#!/usr/bin/env python3
"""Fail-closed WebAssembly binary validator for Horizon WebGPU builds.

Verifies that `__wbindgen_externrefs` is exported as a WebAssembly Table (kind=1)
whose element type is `externref` (0x6f), NOT `funcref` (0x70).
Older binaryen versions (e.g. Debian Bookworm's binaryen 108) corrupt multi-table
reference-types exports to index 0 (`funcref`), crashing browsers at startup with:
  WebAssembly.Table.set(): Argument 1 is invalid for table: function-typed object ...
"""
from __future__ import annotations

import pathlib
import sys


def read_uleb128(buf: bytes, offset: int) -> tuple[int, int]:
    result = 0
    shift = 0
    while True:
        byte = buf[offset]
        offset += 1
        result |= (byte & 0x7F) << shift
        if (byte & 0x80) == 0:
            return result, offset
        shift += 7


def validate_wasm(path: pathlib.Path) -> None:
    data = path.read_bytes()
    if data[:4] != b"\x00asm":
        raise SystemExit(f"FAIL: {path} is not a valid WebAssembly binary")

    offset = 8
    tables: list[int] = []
    externref_table_idx: int | None = None

    while offset < len(data):
        sec_id = data[offset]
        offset += 1
        sec_size, offset = read_uleb128(data, offset)
        sec_end = offset + sec_size

        if sec_id == 4:  # Table section
            count, j = read_uleb128(data, offset)
            for _ in range(count):
                reftype = data[j]
                j += 1
                flags = data[j]
                j += 1
                _, j = read_uleb128(data, j)  # min
                if flags & 1:
                    _, j = read_uleb128(data, j)  # max
                tables.append(reftype)
        elif sec_id == 7:  # Export section
            count, j = read_uleb128(data, offset)
            for _ in range(count):
                name_len, j = read_uleb128(data, j)
                name = data[j : j + name_len].decode("utf-8", "replace")
                j += name_len
                kind = data[j]
                j += 1
                idx, j = read_uleb128(data, j)
                if name == "__wbindgen_externrefs" and kind == 1:
                    externref_table_idx = idx

        offset = sec_end

    if externref_table_idx is None:
        raise SystemExit(
            f"FAIL: {path} missing table export __wbindgen_externrefs (tables={[hex(t) for t in tables]})"
        )
    if externref_table_idx >= len(tables) or tables[externref_table_idx] != 0x6F:
        got = hex(tables[externref_table_idx]) if externref_table_idx < len(tables) else "out-of-range"
        raise SystemExit(
            f"FAIL: CORRUPTED WASM {path}: __wbindgen_externrefs exports table[{externref_table_idx}] "
            f"type={got} (expected 0x6f externref; tables={[hex(t) for t in tables]})"
        )

    print(
        f"WASM_TABLE_INTEGRITY_PASS: {path.name} __wbindgen_externrefs -> "
        f"table[{externref_table_idx}] (externref 0x6f, total tables={len(tables)})"
    )


if __name__ == "__main__":
    if len(sys.argv) != 2:
        raise SystemExit("Usage: check_wasm_tables.py <path/to/module.wasm>")
    validate_wasm(pathlib.Path(sys.argv[1]))
