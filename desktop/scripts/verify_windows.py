"""Verify the NSIS payload without installing it. Requires Python 3.10+ and 7-Zip."""
import argparse
import hashlib
import json
from pathlib import Path
import subprocess
import zipfile


def digest(data):
    return hashlib.sha256(data).hexdigest()


def verified_payload(setup, release, cli, seven_zip):
    # Request each binary on stdout, never extract installer paths to disk.
    # A separately built CLI must come from this same Cargo build.
    payload = {}
    for name in ("chm-desktop.exe", "chm-sidecar.exe"):
        expected = (release / name).read_bytes()
        if not expected.startswith(b"MZ"):
            raise ValueError(f"Invalid Windows binary: {name}")
        if name == "chm-sidecar.exe" and cli.read_bytes() != expected:
            raise ValueError("Packaged sidecar differs from the CLI build")
        result = subprocess.run(
            [seven_zip, "e", "-tnsis", "-so", "-y", "--", str(setup.resolve()), name],
            stdin=subprocess.DEVNULL,
            stdout=subprocess.PIPE,
            check=True,
            timeout=90,
        )
        # Tauri 2.13 writes its NSIS discriminator into the bundled copy and
        # restores the unmarked executable for portable use. Compare every
        # byte, allowing only this one precise, documented substitution.
        bundled = expected
        if name == "chm-desktop.exe":
            marker = b"__TAURI_BUNDLE_TYPE_VAR_UNK"
            if expected.count(marker) != 1:
                raise ValueError("Unexpected Tauri bundle marker")
            bundled = expected.replace(marker, b"__TAURI_BUNDLE_TYPE_VAR_NSS")
        if result.stdout != bundled:
            raise ValueError(f"Missing or mismatched NSIS payload: {name}")
        payload[name] = expected
    return payload


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("setup", type=Path, help="Tauri NSIS installer")
    parser.add_argument("--release", type=Path, required=True, help="Tauri release directory")
    parser.add_argument("--cli", type=Path, required=True, help="Cargo release chm.exe")
    parser.add_argument("--seven-zip", default="7z", help="7z/7zz executable with NSIS support")
    parser.add_argument("--portable", type=Path, help="Also write a new portable ZIP")
    args = parser.parse_args()
    files = verified_payload(args.setup, args.release, args.cli, args.seven_zip)
    hashes = {}
    hashes[args.setup.name] = digest(args.setup.read_bytes())
    if args.portable:
        with zipfile.ZipFile(args.portable, "x", zipfile.ZIP_DEFLATED) as package:
            for name, data in files.items():
                package.writestr(name, data)
        with zipfile.ZipFile(args.portable) as package:
            if {name: package.read(name) for name in package.namelist()} != files:
                raise ValueError("Portable ZIP verification failed")
        hashes[args.portable.name] = digest(args.portable.read_bytes())
    print(json.dumps({"verified": True, "sha256": hashes,
                      "release_sha256": {name: digest(data) for name, data in files.items()}},
                     indent=2))


if __name__ == "__main__":
    main()
