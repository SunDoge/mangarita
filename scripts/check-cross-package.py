"""Verify a cross-compiled release ZIP on a Linux runner."""
import hashlib
from pathlib import Path
import plistlib
import struct
import sys
from zipfile import ZipFile


def require(condition, message):
    if not condition:
        raise ValueError(message)


def check_pe(archive, name):
    with archive.open(name) as file:
        header = file.read(64)
        require(header.startswith(b"MZ"), name)
        file.seek(struct.unpack_from("<I", header, 60)[0])
        require(file.read(6) == b"PE\0\0\x64\x86", f"Expected x64 PE: {name}")


def check_mac(archive):
    base = "Mangarita.app/Contents/"
    info = plistlib.loads(archive.read(base + "Info.plist"))
    require(info["CFBundleExecutable"] == "mangarita", "Incorrect executable")
    require(archive.getinfo(base + "_CodeSignature/CodeResources").file_size, "Missing signature")
    binary = base + "MacOS/mangarita"
    require(archive.getinfo(binary).external_attr >> 16 & 0o111, "Not executable")
    for name in [binary, base + "Frameworks/libonnxruntime.dylib"]:
        with archive.open(name) as file:
            magic, cpu = struct.unpack("<II", file.read(8))
            require((magic, cpu) == (0xFEEDFACF, 0x0100000C), f"Expected arm64 Mach-O: {name}")


def check(path):
    with path.open("rb") as file:
        digest = hashlib.file_digest(file, "sha256").hexdigest()
    require(path.with_suffix(".zip.sha256").read_text().strip() == f"{digest}  {path.name}", "Bad checksum")
    with ZipFile(path) as archive:
        require(archive.testzip() is None, "Damaged ZIP")
        for name in archive.namelist():
            require(not name.lower().endswith((".onnx", ".ort", "vocab.json", "credentials.json")), name)
        if path.name.endswith("-windows-x64-portable.zip"):
            base = path.stem + "/"
            require(base + "portable.flag" in archive.namelist(), "Missing portable marker")
            check_pe(archive, base + "mangarita.exe")
            check_pe(archive, base + "models/onnxruntime.dll")
        elif path.name.endswith("-macos-arm64.zip"):
            check_mac(archive)
        else:
            raise ValueError(path)


if __name__ == "__main__":
    check(Path(sys.argv[1]))
