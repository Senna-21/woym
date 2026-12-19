"""Check that an ELF64 eBPF object has a `license` section holding exactly b"Dual MIT/GPL\\0"."""
import struct
import sys

EXPECTED = b"Dual MIT/GPL\0"


def section_bytes(data, name):
    if data[:4] != b"\x7fELF" or data[4] != 2 or data[5] != 1:
        raise SystemExit("not an ELF64 little-endian object")
    shoff, = struct.unpack_from("<Q", data, 0x28)
    shentsize, shnum, shstrndx = struct.unpack_from("<HHH", data, 0x3A)
    headers = [struct.unpack_from("<IIQQQQ", data, shoff + i * shentsize) for i in range(shnum)]
    strtab_offset = headers[shstrndx][4]
    for sh_name, _, _, _, offset, size in headers:
        end = data.index(b"\0", strtab_offset + sh_name)
        if data[strtab_offset + sh_name:end] == name:
            return data[offset:offset + size]
    return None


def main():
    if len(sys.argv) != 2:
        raise SystemExit("usage: bpf_license.py OBJECT")
    with open(sys.argv[1], "rb") as file:
        data = file.read()
    found = section_bytes(data, b"license")
    if found is None:
        raise SystemExit(f"{sys.argv[1]}: no 'license' section")
    if found != EXPECTED:
        raise SystemExit(f"{sys.argv[1]}: license section is {found!r}, expected {EXPECTED!r}")
    print(f"{sys.argv[1]}: license section OK ({EXPECTED[:-1].decode()})")


if __name__ == "__main__":
    main()
