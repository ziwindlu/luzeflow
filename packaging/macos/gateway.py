import fcntl
import filecmp
import os
import platform
import plistlib
import pwd
import re
import shutil
import stat
import subprocess
import sys
import tempfile
import time
from pathlib import Path


LABEL = "dev.luzeflow.gateway"
SERVICE = f"system/{LABEL}"
APP_ID = "dev.luzeflow.desktop"
FORK = Path(__file__).resolve().parents[2] / "apps/verge"
SIDECARS = FORK / "src-tauri/sidecar"
PREVIEW = FORK / "target/release/bundle/macos/Luzeflow.app"
TEMPLATE = Path(__file__).with_name(f"{LABEL}.plist")
DIRECTORY = Path("/Library/Application Support/Luzeflow Gateway")
HELPER = DIRECTORY / "luzeflow-helper"
CLIENTS = DIRECTORY / "clients"
JOURNAL = DIRECTORY / "gateway.json"
LOCK = DIRECTORY / "gateway.lock"
LEASES = DIRECTORY / "leases"
PLIST = Path("/Library/LaunchDaemons") / TEMPLATE.name
SOCKET = Path("/var/run/dev.luzeflow.gateway.sock")
ENV = {"PATH": "/usr/bin:/bin:/usr/sbin:/sbin", "LC_ALL": "C"}
CDHASH = r"[0-9a-fA-F]{40}"


def positive_uid(text):
    if not isinstance(text, str) or not re.fullmatch(r"[1-9][0-9]{0,9}", text):
        raise ValueError("expected a positive decimal desktop UID")
    uid = int(text)
    if uid >= 2**32 - 1:
        raise ValueError("desktop UID is out of range")
    return uid


def desktop_uid():
    uid = positive_uid(os.environ.get("SUDO_UID"))
    user = os.environ.get("SUDO_USER", "")
    if not user or pwd.getpwuid(uid).pw_name != user or Path("/dev/console").stat().st_uid != uid:
        raise ValueError("run sudo make gateway-install from the logged-in desktop account")
    return uid


def stage_entry(source, target, uid):
    info = source.lstat()
    if info.st_uid != uid or info.st_mode & 0o022:
        raise ValueError(f"unexpected owner or write permissions in preview: {source}")
    if stat.S_ISDIR(info.st_mode):
        target.mkdir(0o700)
        for entry in source.iterdir():
            stage_entry(entry, target / entry.name, uid)
    elif stat.S_ISREG(info.st_mode):
        flags = os.O_RDONLY | os.O_NOFOLLOW | os.O_NONBLOCK
        with os.fdopen(os.open(source, flags), "rb") as src, target.open("xb") as dst:
            if not os.path.samestat(info, os.fstat(src.fileno())):
                raise ValueError(f"preview changed while staging {source}")
            shutil.copyfileobj(src, dst)
            os.fchmod(dst.fileno(), 0o555 if info.st_mode & 0o111 else 0o444)
    else:
        raise ValueError(f"unexpected file type in preview: {source}")


def verify_signature(path, identifier=None):
    args = ["/usr/bin/codesign", "--verify", "--strict", "--all-architectures"]
    if identifier:
        args.extend(["-R", f'=identifier "{identifier}"'])
    subprocess.run([*args, path], check=True, env=ENV)


def client_hash(candidate, identifier):
    verify_signature(candidate, identifier)
    details = subprocess.check_output(
        ["/usr/bin/codesign", "-d", "--verbose=4", candidate],
        stderr=subprocess.STDOUT, text=True, env=ENV,
    )
    hashes = re.findall(r"^CDHash=(.*)$", details, re.MULTILINE)
    if len(hashes) != 1 or not re.fullmatch(CDHASH, hashes[0]):
        raise ValueError(f"missing or invalid CDHash for {candidate.name}")
    return hashes[0].lower()


def verified_preview(work, uid):
    app = work / PREVIEW.name
    if PREVIEW.resolve(strict=True) != PREVIEW:
        raise ValueError("unexpected symlink in preview path")
    stage_entry(PREVIEW, app, uid)
    verify_signature(app, APP_ID)
    contents = app / "Contents"
    info = plistlib.loads((contents / "Info.plist").read_bytes())
    if info.get("CFBundleIdentifier") != APP_ID or info.get("CFBundleName") != "Luzeflow":
        raise ValueError("unexpected preview bundle identity")
    executable = info.get("CFBundleExecutable")
    if not isinstance(executable, str) or not executable or Path(executable).name != executable \
            or executable.casefold() in {"..", "luzeflow-helper", "luzeflowd", "clash-meta",
                                         "verge-mihomo", "verge-mihomo-alpha"}:
        raise ValueError("invalid GUI CFBundleExecutable")
    binaries = contents / "MacOS"
    helper = binaries / HELPER.name
    daemon = binaries / "luzeflowd"
    kernel = binaries / "verge-mihomo"
    gui = binaries / executable
    if (binaries / "verge-mihomo-alpha").exists():
        raise ValueError("unexpected Alpha kernel in the preview")
    arch = platform.machine()
    triple = {"arm64": "aarch64", "x86_64": "x86_64"}[arch] + "-apple-darwin"
    for binary in (helper, daemon, kernel):
        reference = SIDECARS / f"{binary.name}-{triple}"
        if reference.resolve(strict=True) != reference or not reference.is_file() \
                or reference.stat().st_uid != uid or reference.stat().st_mode & 0o022 \
                or not filecmp.cmp(binary, reference, shallow=False):
            raise ValueError(f"{binary.name} differs from the local build; run make preview-app")
    for binary in (gui, daemon, helper, kernel):
        if not binary.stat().st_mode & 0o111:
            raise ValueError(f"missing execute permission: {binary.name}")
        subprocess.run(["/usr/bin/lipo", binary, "-verify_arch", arch], check=True, env=ENV)
    verify_signature(helper, LABEL)
    verify_signature(kernel)
    clients = f"{client_hash(daemon, 'dev.luzeflow.daemon')}\n{client_hash(gui, APP_ID)}\n"
    return helper, clients.encode("ascii")


def protected(path, directory=False):
    info = path.lstat()
    expected_type = stat.S_ISDIR if directory else stat.S_ISREG
    if not expected_type(info.st_mode) or info.st_uid != 0 or info.st_mode & 0o022 \
            or (not directory and info.st_nlink != 1):
        raise ValueError(f"unsafe owner, permissions or file type: {path}")
    acl = subprocess.check_output(["/bin/ls", "-lde", path], text=True, env=ENV)
    if re.search(r"^\s*\d+: .* allow .*\b(write\w*|add_\w+|append|delete\w*|chown)\b", acl, re.M):
        raise ValueError(f"unexpected writable ACL: {path}")
    return info


def daemon_plist(uid):
    config = plistlib.loads(TEMPLATE.read_bytes())
    if config["Label"] != LABEL or config["ProgramArguments"] != [str(HELPER), "__DESKTOP_UID__"]:
        raise ValueError("invalid gateway launchd template")
    config["ProgramArguments"][1] = str(uid)
    return config


def job_state():
    result = subprocess.run(
        ["/bin/launchctl", "print", SERVICE], stdout=subprocess.PIPE,
        stderr=subprocess.STDOUT, text=True, env=ENV,
    )
    if result.returncode == 113:
        return None
    result.check_returncode()
    fields = result.stdout.splitlines()
    if f"\tpath = {PLIST}" not in fields or f"\tprogram = {HELPER}" not in fields:
        raise ValueError(f"another launchd job owns {SERVICE}")
    return next((line.strip()[8:] for line in fields if line.startswith("\tstate = ")), "loaded")


def socket_matches(uid):
    if not os.path.lexists(SOCKET):
        return False
    info = SOCKET.lstat()
    return stat.S_ISSOCK(info.st_mode) and info.st_uid == uid and stat.S_IMODE(info.st_mode) == 0o600


def inspect_install():
    installed = os.path.lexists(DIRECTORY)
    uid = None
    if os.path.lexists(PLIST):
        protected(PLIST)
        config = plistlib.loads(PLIST.read_bytes())
        uid = positive_uid(config["ProgramArguments"][1])
        if not installed or config != daemon_plist(uid):
            raise ValueError(f"refusing to replace an unrecognized {PLIST}")
    if installed:
        protected(DIRECTORY, directory=True)
        for path in DIRECTORY.iterdir():
            if path not in (HELPER, CLIENTS, LOCK, JOURNAL, LEASES, DIRECTORY / "resident.json"):
                raise ValueError(f"unexpected file in gateway directory: {path}")
            protected(path, directory=path == LEASES)
        protected(HELPER)
        verify_signature(HELPER, LABEL)
        if CLIENTS.exists() and (stat.S_IMODE(CLIENTS.stat().st_mode) != 0o600 or
                not re.fullmatch(f"({CDHASH}\n){{2}}", CLIENTS.read_text("ascii"))):
            raise ValueError(f"unrecognized client pins: {CLIENTS}")
    state = job_state()
    if state is not None and uid is None:
        raise ValueError(f"loaded job has no managed plist: {SERVICE}")
    if os.path.lexists(SOCKET) and not socket_matches(uid):
        raise ValueError(f"gateway socket path is occupied: {SOCKET}")
    return installed, uid, state


def wait_until(condition, message):
    deadline = time.monotonic() + 65
    while not condition():
        if time.monotonic() >= deadline:
            raise RuntimeError(message)
        time.sleep(0.25)


def recover(uid):
    if job_state() is not None:
        subprocess.run(["/bin/launchctl", "bootout", SERVICE], check=True, env=ENV)
        wait_until(lambda: job_state() is None, f"timed out unloading {SERVICE}")
    if os.path.lexists(LOCK):
        protected(LOCK)
        subprocess.run(["/usr/bin/lockf", "-kn", "-t", "65", LOCK, "/usr/bin/true"], check=True, env=ENV)
    subprocess.run([HELPER, "--recover"], check=True, env=ENV)
    if os.path.lexists(JOURNAL):
        raise RuntimeError(f"recovery incomplete; retained {JOURNAL}")
    if os.path.lexists(SOCKET):
        if not socket_matches(uid):
            raise ValueError(f"refusing to unlink unrecognized socket: {SOCKET}")
        SOCKET.unlink()


def bootstrap(uid):
    subprocess.run(["/bin/launchctl", "bootstrap", "system", PLIST], check=True, env=ENV)
    wait_until(lambda: job_state() == "running" and socket_matches(uid), "gateway helper did not become ready")


def publish_plist(data):
    with tempfile.NamedTemporaryFile(dir=PLIST.parent, prefix=f".{LABEL}.", delete=False) as output:
        path = Path(output.name)
    try:
        path.write_bytes(data)
        os.chown(path, 0, 0)
        path.chmod(0o644)
        path.replace(PLIST)
    finally:
        path.unlink(missing_ok=True)


def remove_install(work):
    if os.path.lexists(JOURNAL):
        raise RuntimeError(f"recovery incomplete; retained {JOURNAL}")
    if os.path.lexists(LEASES):
        for parent, directories, files in os.walk(LEASES):
            directory = Path(parent)
            protected(directory, directory=True)
            if directory.is_mount():
                raise ValueError(f"unexpected mounted lease directory: {directory}")
            for name in directories:
                protected(directory / name, directory=True)
            for name in files:
                protected(directory / name)
        shutil.rmtree(LEASES)
    (DIRECTORY / "resident.json").unlink(missing_ok=True)
    LOCK.unlink(missing_ok=True)
    if set(DIRECTORY.iterdir()) - {HELPER, CLIENTS}:
        raise ValueError(f"unexpected files in {DIRECTORY}")
    PLIST.unlink(missing_ok=True)
    DIRECTORY.rename(work / "removed")


def manage(action, work, uid):
    installed, previous_uid, state = inspect_install()
    if action == "uninstall":
        if installed:
            recover(previous_uid)
            remove_install(work)
        return

    helper, pins = verified_preview(work, uid)
    if state == "running" and previous_uid == uid and socket_matches(uid) and CLIENTS.exists() \
            and CLIENTS.read_bytes() == pins and filecmp.cmp(helper, HELPER, shallow=False):
        return
    new = work / "new"
    new.mkdir(0o700)
    helper.rename(new / HELPER.name)
    (new / CLIENTS.name).write_bytes(pins)
    (new / CLIENTS.name).chmod(0o600)
    for path in (new, new / HELPER.name, new / CLIENTS.name):
        os.chown(path, 0, 0)
    config = plistlib.dumps(daemon_plist(uid))
    previous_plist = PLIST.read_bytes() if previous_uid is not None else None
    if installed:
        for path in (HELPER, CLIENTS):
            if path.exists():
                shutil.copy(path, work / path.name)
                os.chown(work / path.name, 0, 0)
        recover(previous_uid)
    else:
        new.rename(DIRECTORY)

    starting = False
    try:
        if installed:
            for path in (HELPER, CLIENTS):
                (new / path.name).replace(path)
        publish_plist(config)
        starting = True
        bootstrap(uid)
    except (OSError, ValueError, RuntimeError, subprocess.SubprocessError):
        if starting:
            recover(uid)
        if installed:
            for path in (HELPER, CLIENTS):
                backup = work / path.name
                if backup.exists():
                    backup.replace(path)
                else:
                    path.unlink(missing_ok=True)
            if previous_plist is None:
                PLIST.unlink(missing_ok=True)
            else:
                publish_plist(previous_plist)
            if state is not None:
                bootstrap(previous_uid)
        else:
            remove_install(work)
        raise


def main():
    if sys.platform != "darwin" or sys.argv[1:] not in (["verify-preview"], ["install"], ["uninstall"]):
        raise ValueError("use the macOS preview-app, gateway-install or gateway-uninstall Make target")
    action = sys.argv[1]
    os.umask(0o077)
    if action == "verify-preview":
        with tempfile.TemporaryDirectory() as work:
            verified_preview(Path(work), os.getuid())
        print("Verified preview helper and both gateway clients.")
        return
    if os.geteuid() != 0:
        raise ValueError(f"use sudo make gateway-{action}")
    uid = desktop_uid() if action == "install" else None
    for directory in (DIRECTORY.parent.parent, DIRECTORY.parent, PLIST.parent):
        protected(directory, directory=True)
    descriptor = os.open(DIRECTORY.parent, os.O_DIRECTORY | os.O_NOFOLLOW)
    try:
        fcntl.flock(descriptor, fcntl.LOCK_EX | fcntl.LOCK_NB)
        with tempfile.TemporaryDirectory(dir=DIRECTORY.parent, prefix=f".{LABEL}.") as work:
            manage(action, Path(work), uid)
    finally:
        os.close(descriptor)
    print(f"Gateway helper {action} complete.")


if __name__ == "__main__":
    try:
        main()
    except (OSError, ValueError, KeyError, IndexError, TypeError, RuntimeError,
            plistlib.InvalidFileException, subprocess.SubprocessError) as error:
        sys.exit(f"error: {error}")
