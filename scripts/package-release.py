#!/usr/bin/env python3
"""Package a compiled Mangarita executable with ONNX Runtime, without model weights."""

import argparse
import hashlib
from pathlib import Path
import re
import shutil
import struct
import subprocess
import sys
import tempfile
from zipfile import ZipFile


ROOT = Path(__file__).resolve().parent.parent
RUNTIMES = {
    "windows": ("onnxruntime.dll", "onnxruntime_providers_shared.dll"),
    "linux": ("libonnxruntime.so", "libonnxruntime_providers_shared.so"),
}


def copy_entry(archive, name, destination):
    with archive.open(name) as source, destination.open("wb") as output:
        shutil.copyfileobj(source, output)


def copy_runtime(source, destination, platform):
    library, providers = RUNTIMES[platform]
    licenses = {
        "LICENSE": "ONNXRuntime-LICENSE.txt",
        "ThirdPartyNotices.txt": "ONNXRuntime-ThirdPartyNotices.txt",
    }
    if source.suffix == ".whl":
        with ZipFile(source) as archive:
            capi = "onnxruntime/capi/"
            entries = archive.namelist()
            entry = next(
                (name for name in entries if name.startswith(capi + library + ".")),
                capi + library,
            )
            copy_entry(archive, entry, destination / library)
            if capi + providers in entries:
                copy_entry(archive, capi + providers, destination / providers)
            for original, output in licenses.items():
                copy_entry(archive, "onnxruntime/" + original, destination / output)
    else:
        shutil.copyfile(source, destination / library)
        if (source.parent / providers).is_file():
            shutil.copyfile(source.parent / providers, destination / providers)
        for original, output in licenses.items():
            shutil.copyfile(source.parent / original, destination / output)
    if platform == "windows":
        check_windows_runtime(destination / library)


def check_windows_runtime(path):
    data = path.read_bytes()
    if len(data) < 64 or data[:2] != b"MZ":
        raise ValueError("Expected an ONNX Runtime Windows x64 DLL")
    pe, = struct.unpack_from("<I", data, 0x3C)
    if len(data) < pe + 24 or data[pe:pe + 6] != b"PE\0\0\x64\x86":
        raise ValueError("Expected an ONNX Runtime Windows x64 DLL")
    flags, = struct.unpack_from("<H", data, pe + 22)
    if not flags & 0x2000:
        raise ValueError("Expected an ONNX Runtime Windows x64 DLL")
    key = "VS_VERSION_INFO\0".encode("utf-16le")
    fixed_version = key + b"\0\0" + struct.pack("<II", 0xFEEF04BD, 0x00010000)
    position = data.find(fixed_version)
    if position == -1:
        raise ValueError("ONNX Runtime DLL has no fixed file version")
    major_minor, patch_build = struct.unpack_from("<II", data, position + len(fixed_version))
    version = major_minor >> 16, major_minor & 0xFFFF, patch_build >> 16
    if version < (1, 32, 0):
        raise ValueError(f"ONNX Runtime {version} is too old. Use 1.32.0 or newer (C API 32).")


def smoke_test(executable, library, working_directory):
    subprocess.run([executable, "--help"], cwd=working_directory, check=True, timeout=30)
    # A child process releases the DLL before the staging directory is removed on Windows.
    probe = """
import ctypes, sys
ort = ctypes.CDLL(sys.argv[1])
ort.OrtGetApiBase.restype = ctypes.POINTER(ctypes.c_void_p)
get_api = ctypes.CFUNCTYPE(ctypes.c_void_p, ctypes.c_uint32)(ort.OrtGetApiBase()[0])
if not get_api(32):
    raise RuntimeError("ONNX Runtime C API 32 unavailable")
"""
    subprocess.run([sys.executable, "-c", probe, library], cwd=working_directory, check=True, timeout=30)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("platform", choices=RUNTIMES)
    parser.add_argument("version")
    parser.add_argument("--executable", type=Path, required=True)
    parser.add_argument("--runtime", type=Path, required=True, help="ONNX Runtime wheel or library")
    parser.add_argument("--dist", type=Path, default=ROOT / "dist")
    parser.add_argument("--smoke", action="store_true", help="Check packaged executable and ONNX Runtime on this host")
    args = parser.parse_args()
    if not re.fullmatch(r"\d+\.\d+\.\d+(?:-[0-9A-Za-z.-]+)?", args.version):
        parser.error("Expected a version such as 0.1.0 or 0.1.0-rc1")

    windows = args.platform == "windows"
    package = f"Mangarita-{args.version}-{args.platform}-x64" + ("-portable" if windows else "")
    args.dist.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory() as temporary:
        work = Path(temporary)
        stage = work / package
        models = stage / "models"
        models.mkdir(parents=True)
        executable = stage / ("mangarita.exe" if windows else "mangarita")
        shutil.copy2(args.executable, executable)
        shutil.copyfile(ROOT / "LICENSE", stage / "LICENSE")
        shutil.copyfile(ROOT / "NOTICE", stage / "NOTICE")
        packaging = ROOT / "packaging" / args.platform
        shutil.copyfile(packaging / "README.txt", stage / "README.txt")
        if windows:
            shutil.copyfile(packaging / "portable.flag", stage / "portable.flag")
        copy_runtime(args.runtime, models, args.platform)
        if args.smoke:
            smoke_test(executable, models / RUNTIMES[args.platform][0], work)
        archive = Path(shutil.make_archive(
            str(args.dist.resolve() / package), "zip" if windows else "gztar", work, package
        ))

    with archive.open("rb") as contents:
        digest = hashlib.file_digest(contents, "sha256").hexdigest()
    checksum = f"{digest}  {archive.name}\n"
    archive.with_name(archive.name + ".sha256").write_text(checksum, encoding="ascii", newline="\n")
    print(f"Created {archive}\n{checksum}", end="")


if __name__ == "__main__":
    main()
