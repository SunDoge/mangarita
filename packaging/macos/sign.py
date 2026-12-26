"""Ad-hoc sign a private copy of the Anvix bundle, then preserve Unix modes in the ZIP."""
from pathlib import Path
import plistlib
import shutil
import subprocess
import sys
import tarfile
import tempfile
from zipfile import ZipFile, ZIP_DEFLATED


def sign(marker, output, signer_archive=None):
    with tempfile.TemporaryDirectory() as directory:
        work = Path(directory)
        app = work / "Mangarita.app"
        shutil.copytree(marker.parent / app.name, app)
        info = app / "Contents/Info.plist"
        metadata = plistlib.loads(info.read_bytes())
        metadata.update(LSMinimumSystemVersion="14.0", NSHighResolutionCapable=True)
        info.write_bytes(plistlib.dumps(metadata))
        signer = "rcodesign"
        if signer_archive:
            signer = work / "rcodesign"
            with tarfile.open(signer_archive) as archive:
                member = next(m for m in archive if m.isfile() and Path(m.name).name == "rcodesign")
                with archive.extractfile(member) as src, signer.open("wb") as dst:
                    shutil.copyfileobj(src, dst)
            signer.chmod(0o755)
        subprocess.run([signer, "sign", app], check=True)
        if not (app / "Contents/_CodeSignature/CodeResources").is_file():
            raise RuntimeError("Missing signed resource manifest")
        with ZipFile(output, "w", ZIP_DEFLATED) as archive:
            for file in sorted(app.rglob("*")):
                if file.is_file():
                    archive.write(file, file.relative_to(work))


if __name__ == "__main__":
    sign(*map(Path, sys.argv[1:]))
