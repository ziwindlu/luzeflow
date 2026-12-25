import filecmp
import hashlib
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile


# Digests from <asset>.sha256sum at this commit of MetaCubeX's release branch.
RELEASE = "f4c7558424a9d09d75542f3cb856ef2306a5c9f6"
SOURCE = f"https://raw.githubusercontent.com/MetaCubeX/meta-rules-dat/{RELEASE}"
RELEASE_ASSETS = "https://github.com/MetaCubeX/meta-rules-dat/releases/download/latest"
GEODATA = {
    "Country.mmdb": "507da9bf6396e9f88458bf8cd1d87bfba9bc34c10e50095ed82e46f493bb095a",
    "geoip.dat": "ac3e7bb90566c300e97c7f24028636391726958ee0d566410d7db27310517f68",
    "geosite.dat": "95ff63fe192d2254a53bf7791af55cce7bece1008c4a3b236bbea4c4fed11275",
}
DNS_SCRIPTS = ("set_dns.sh", "unset_dns.sh")
FORK = Path(__file__).resolve().parents[2] / "apps/verge"


def matches_digest(path, expected):
    if path.is_symlink() or not path.is_file() or path.stat().st_size == 0:
        return False
    digest = hashlib.sha256()
    with path.open("rb") as stream:
        for chunk in iter(lambda: stream.read(1024 * 1024), b""):
            digest.update(chunk)
    return digest.hexdigest() == expected


def fetch_geodata(path, digest):
    for source in (SOURCE, RELEASE_ASSETS):
        url = f"{source}/{path.name.lower()}"
        print(f"Fetching {path.name} from {url}", flush=True)
        result = subprocess.run([
            "/usr/bin/curl", "-q", "--fail", "--location", "--silent", "--show-error",
            "--proto", "=https", "--proto-redir", "=https", "--retry", "2",
            "--connect-timeout", "15", "--max-time", "300", "--output", path, url,
        ])
        if result.returncode == 0 and matches_digest(path, digest):
            return
    raise ValueError(f"could not obtain verified {path.name} (expected SHA-256 {digest})")


def prepare(fork):
    resources = fork / "src-tauri/resources"
    # The fork must already exist. Do not bootstrap its source tree here.
    resources.mkdir(exist_ok=True)
    with tempfile.TemporaryDirectory(dir=resources) as staging:
        work = Path(staging)
        for name, digest in GEODATA.items():
            if matches_digest(resources / name, digest):
                continue
            fetch_geodata(work / name, digest)
        for name in DNS_SCRIPTS:
            source = fork / "scripts/macos" / name
            if source.is_symlink() or not source.is_file() or not source.stat().st_size:
                raise ValueError(f"missing DNS script in the fork: {source}")
            shutil.copyfile(source, work / name)
        for path in work.iterdir():
            path.chmod(0o644)
            path.replace(resources / path.name)


def verify_bundle(fork, resources):
    if {path.name for path in resources.iterdir()} != set(GEODATA).union(DNS_SCRIPTS):
        raise ValueError(f"unexpected or missing macOS resources in {resources}")
    for name, digest in GEODATA.items():
        if not matches_digest(resources / name, digest):
            raise ValueError(f"incorrect bundled geodata: {name}")
    for name in DNS_SCRIPTS:
        bundled = resources / name
        if bundled.is_symlink() or not bundled.is_file() or not bundled.stat().st_size \
                or not filecmp.cmp(fork / "scripts/macos" / name, bundled, shallow=False):
            raise ValueError(f"incorrect bundled DNS script: {name}")


if __name__ == "__main__":
    try:
        if os.geteuid() == 0:
            raise ValueError("prepare the preview as your desktop user")
        if sys.argv[1:] == ["prepare"]:
            prepare(FORK)
        elif len(sys.argv) == 3 and sys.argv[1] == "verify-bundle":
            verify_bundle(FORK, Path(sys.argv[2]))
        else:
            raise ValueError("use make preview-app")
    except (OSError, ValueError, subprocess.SubprocessError) as error:
        sys.exit(f"error: {error}")
