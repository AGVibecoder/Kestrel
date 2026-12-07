"""Writes a Windows version resource (the Details tab in Explorer) into an existing, unsigned exe."""
import ctypes
import re
import struct
from ctypes import wintypes

LANG, CODEPAGE = 0x0409, 1200
RT_VERSION = 16


def numeric_version(tag: str) -> str:
    """'v1.1' -> '1.1.0.0'"""
    parts = [int(n) for n in re.findall(r"\d+", tag)][:4]
    if not parts or max(parts) > 65535:
        raise ValueError(f"version needs a number, like v1.1: {tag!r}")
    return ".".join(str(n) for n in parts + [0] * (4 - len(parts)))


def _pad(data: bytes) -> bytes:
    return data + b"\0" * (-len(data) % 4)


def _node(key: str, value: bytes = b"", text: bool = False, children=()) -> bytes:
    body = _pad(b"\0" * 6 + (key + "\0").encode("utf-16-le")) + value
    for child in children:
        body = _pad(body) + child
    value_len = len(value) // 2 if text else len(value)
    return struct.pack("<HHH", len(body), value_len, int(text)) + body[6:]


def version_resource(numeric: str, strings: dict) -> bytes:
    a, b, c, d = (int(n) for n in numeric.split("."))
    high, low = a << 16 | b, c << 16 | d
    # VS_FIXEDFILEINFO: signature, struct version, file and product version, mask, flags, Windows, app.
    fixed = struct.pack("<13I", 0xFEEF04BD, 0x10000, high, low, high, low, 0x3F, 0, 0x40004, 1, 0, 0, 0)
    table = _node(f"{LANG:04x}{CODEPAGE:04x}", text=True, children=[
        _node(k, (v + "\0").encode("utf-16-le"), text=True) for k, v in strings.items()])
    return _node("VS_VERSION_INFO", fixed, children=[
        _node("StringFileInfo", text=True, children=[table]),
        _node("VarFileInfo", text=True, children=[_node("Translation", struct.pack("<HH", LANG, CODEPAGE))])])


def stamp(exe: str, numeric: str, strings: dict) -> None:
    k32 = ctypes.WinDLL("kernel32", use_last_error=True)
    k32.BeginUpdateResourceW.argtypes = [wintypes.LPCWSTR, wintypes.BOOL]
    k32.BeginUpdateResourceW.restype = wintypes.HANDLE
    k32.UpdateResourceW.argtypes = [wintypes.HANDLE, ctypes.c_void_p, ctypes.c_void_p, wintypes.WORD,
                                    ctypes.c_char_p, wintypes.DWORD]
    k32.EndUpdateResourceW.argtypes = [wintypes.HANDLE, wintypes.BOOL]
    data = version_resource(numeric, strings)
    handle = k32.BeginUpdateResourceW(exe, False)
    if not handle:
        raise ctypes.WinError(ctypes.get_last_error())
    if not k32.UpdateResourceW(handle, RT_VERSION, 1, LANG, data, len(data)):
        error = ctypes.get_last_error()
        k32.EndUpdateResourceW(handle, True)
        raise ctypes.WinError(error)
    if not k32.EndUpdateResourceW(handle, False):
        raise ctypes.WinError(ctypes.get_last_error())
