"""NF-10. Check the actual NSIS download and its bundled app before upload."""
import json
from pathlib import Path
import subprocess
import sys
import tempfile

import pefile

PRODUCT = "Post Them all"
PUBLISHER = "Faran Works LLC"


def check_exe(path, version, *, application=False):
    expected = {"ProductName": PRODUCT, "ProductVersion": version, "FileVersion": version}
    if application:
        expected["CompanyName"] = PUBLISHER

    with pefile.PE(str(path), fast_load=True) as binary:
        binary.parse_data_directories(
            directories=[pefile.DIRECTORY_ENTRY["IMAGE_DIRECTORY_ENTRY_RESOURCE"]]
        )
        tables = [
            table
            for group in getattr(binary, "FileInfo", [])
            for block in group
            for table in getattr(block, "StringTable", [])
        ]
        if not tables:
            raise ValueError(f"{path.name} has no Windows version information")
        if application and binary.FILE_HEADER.Machine != 0x8664:
            raise ValueError("Expected an x64 application")
        for table in tables:
            for field, value in expected.items():
                actual = table.entries.get(field.encode(), b"").decode()
                if actual != value:
                    raise ValueError(f"{path.name} {field} expected {value!r}, got {actual!r}")
    print(f"Verified {path.name} ({PRODUCT} {version})")


def main():
    root = Path(__file__).resolve().parents[1]
    version = json.loads((root / "package.json").read_text(encoding="utf-8"))["version"]
    config = json.loads((root / "src-tauri/tauri.conf.json").read_text(encoding="utf-8"))
    if config["version"] != version or config["productName"] != PRODUCT:
        raise ValueError("Tauri product or version differs from the release")
    directory = root / "src-tauri/target/release/bundle/nsis"
    installer = Path(sys.argv[1]) if len(sys.argv) == 2 else directory / f"{PRODUCT}_{version}_x64-setup.exe"
    check_exe(installer, version)
    with tempfile.TemporaryDirectory() as folder:
        subprocess.run(
            ["7z", "x", "-y", f"-o{folder}", str(installer),
             "post-them-all.exe", "LICENSE.txt", "TextParser-Licenses.txt"],
            check=True, stdout=subprocess.DEVNULL,
        )
        check_exe(Path(folder) / "post-them-all.exe", version, application=True)
        for name, source in (("LICENSE.txt", "LICENSE"),
                             ("TextParser-Licenses.txt", "Resources/TextParser-Licenses.txt")):
            if (Path(folder) / name).read_bytes() != (root / source).read_bytes():
                raise ValueError(f"Incorrect packaged notice {name}")


if __name__ == "__main__":
    main()
