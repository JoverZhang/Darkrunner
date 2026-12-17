"""Prepare the two ignored originals explicitly or verify all four files offline."""
import argparse
import hashlib
from pathlib import Path
from urllib.request import urlopen

PACKAGE = Path(__file__).resolve().parents[1] / "acceptance"
UPSTREAM = ("https://raw.githubusercontent.com/labazhou2024/chatlog-keeper/"
            "014d9d18621c12e578af41170e229cdbcdf8a72c/examples/")
DIGESTS = {
    "verify.py": "71185aa778306043ee55f532c9a5a8714141f7238808fcf3f6aee6837930792f",
    "fixtures/LICENSE-chatlog-keeper.txt": "7fb726eee42c64147d3ba33736902ae9c814669fa33cd41a930ec9ea9cdbca8b",
    "fixtures/inbox.json": "498ecbfa5885e890d08eea64304851e0593b344011bd5ef94c42288e6c7e21c8",
    "fixtures/readback.ndjson": "64f6fa375f6f61f2647d98ad4f42bfa3f2e257ee05620c403cc93ef5c5a50552",
}


def verify(name, data):
    if hashlib.sha256(data).hexdigest() != DIGESTS[name]:
        raise SystemExit(f"Digest mismatch for {name}")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    source = parser.add_mutually_exclusive_group()
    source.add_argument("--download", action="store_true")
    source.add_argument("--from-dir", type=Path)
    args = parser.parse_args()
    if PACKAGE.is_symlink() or (PACKAGE / "fixtures").is_symlink():
        raise SystemExit("Unexpected directory link")
    for name in DIGESTS:
        path = PACKAGE / name
        if path.is_symlink():
            raise SystemExit(f"Unexpected link at {name}")
        if not path.exists() and path.suffix in {".json", ".ndjson"}:
            if args.from_dir:
                data = (args.from_dir / path.name).read_bytes()
            elif args.download:
                with urlopen(UPSTREAM + path.name, timeout=30) as response:
                    data = response.read(8192)
            else:
                raise SystemExit("Missing originals. Prepare with scripts/kit.py --from-dir DIR or --download")
            verify(name, data)
            with path.open("xb") as dest:
                dest.write(data)
        verify(name, path.read_bytes())
    print("Verified 4 offline inputs")


if __name__ == "__main__":
    main()
