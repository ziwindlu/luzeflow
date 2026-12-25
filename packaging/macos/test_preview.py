import hashlib
import json
import os
from pathlib import Path
import platform
import plistlib
import shutil
import subprocess
import sys
import tempfile
import unittest
from unittest.mock import patch

import gateway
import verge_resources as resources


class ResourceTests(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.fork = Path(temp.name)
        self.directory = self.fork / "src-tauri/resources"
        self.directory.mkdir(parents=True)
        scripts = self.fork / "scripts/macos"
        scripts.mkdir(parents=True)
        for name in resources.DNS_SCRIPTS:
            (scripts / name).write_bytes(b"#!/bin/bash\nexit 99\n")
        (self.directory / "geoip.dat").write_bytes(b"known data")
        digests = {"geoip.dat": hashlib.sha256(b"known data").hexdigest()}
        pinned = patch.object(resources, "GEODATA", digests)
        pinned.start()
        self.addCleanup(pinned.stop)

    def test_cached_data_is_reverified_and_dns_scripts_are_copied(self):
        with patch.object(subprocess, "run", side_effect=AssertionError("unexpected command")):
            resources.prepare(self.fork)
            resources.verify_bundle(self.fork, self.directory)
        (self.directory / "geoip.dat").write_bytes(b"changed data")
        with self.assertRaisesRegex(ValueError, "incorrect bundled geodata"):
            resources.verify_bundle(self.fork, self.directory)

    def test_corrupt_download_does_not_publish_or_erase_existing_files(self):
        destination = self.directory / "geoip.dat"
        destination.write_bytes(b"previous release")

        def truncated(args):
            Path(args[-2]).write_bytes(b"")
            return subprocess.CompletedProcess(args, 0)

        with patch.object(subprocess, "run", side_effect=truncated) as download:
            with self.assertRaisesRegex(ValueError, "expected SHA-256"):
                resources.prepare(self.fork)
            self.assertEqual(download.call_count, 2)
        self.assertEqual(destination.read_bytes(), b"previous release")
        self.assertEqual(list(self.directory.iterdir()), [destination])

    def test_macos_configuration_allowlists_sidecars_and_runtime_resources(self):
        config = resources.FORK / "src-tauri/tauri.macos.conf.json"
        bundle = json.loads(config.read_text())["bundle"]
        self.assertEqual(set(bundle["externalBin"]), {
            "sidecar/verge-mihomo", "sidecar/luzeflowd", "sidecar/luzeflow-helper",
        })
        self.assertEqual(set(bundle["resources"]), {f"resources/{name}" for name in (
            "Country.mmdb", "geoip.dat", "geosite.dat", *resources.DNS_SCRIPTS,
        )})
        self.assertEqual(gateway.PREVIEW, resources.FORK / "target/release/bundle/macos/Luzeflow.app")
        self.assertEqual(gateway.SIDECARS, config.parent / "sidecar")


@unittest.skipUnless(sys.platform == "darwin", "uses native Mach-O code signing")
class GatewayPreviewTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        base = tempfile.TemporaryDirectory()
        cls.addClassCleanup(base.cleanup)
        cls.tool = Path(base.name) / "fixture"
        subprocess.run(["/usr/bin/xcrun", "clang", "-x", "c", "-", "-o", cls.tool],
                       input=b"int main(void) { return 0; }", check=True)

    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.root = Path(temp.name).resolve()
        self.app = self.root / "Luzeflow.app"
        self.binaries = self.app / "Contents/MacOS"
        self.binaries.mkdir(parents=True)
        self.sidecars = self.root / "sidecar"
        self.sidecars.mkdir()
        self.work = self.root / "verify"
        self.work.mkdir()
        arch = {"arm64": "aarch64", "x86_64": "x86_64"}[platform.machine()]
        self.triple = f"{arch}-apple-darwin"
        paths = patch.multiple(gateway, PREVIEW=self.app, SIDECARS=self.sidecars)
        paths.start()
        self.addCleanup(paths.stop)
        self.gui = self.binaries / "fork-gui"
        shutil.copy(self.tool, self.gui)
        info = {"CFBundleName": "Luzeflow", "CFBundleIdentifier": gateway.APP_ID,
                "CFBundleExecutable": self.gui.name, "CFBundlePackageType": "APPL"}
        (self.app / "Contents/Info.plist").write_bytes(plistlib.dumps(info))
        for name, identifier in (("luzeflow-helper", gateway.LABEL),
                                 ("luzeflowd", "dev.luzeflow.daemon"), ("verge-mihomo", "kernel")):
            self.install_sidecar(name, identifier)
        self.sign(self.app)

    def sign(self, path, identifier=None):
        args = ["/usr/bin/codesign", "--force", "--sign", "-"]
        if identifier:
            args += ["--identifier", identifier]
        subprocess.run([*args, path], check=True, capture_output=True)

    def install_sidecar(self, name, identifier):
        reference = self.sidecars / f"{name}-{self.triple}"
        shutil.copy(self.tool, reference)
        self.sign(reference, identifier)
        shutil.copy(reference, self.binaries / name)

    def test_reads_dynamic_gui_and_pins_both_native_signatures(self):
        helper, pins = gateway.verified_preview(self.work, os.getuid())
        self.assertEqual(helper.read_bytes(), (self.binaries / "luzeflow-helper").read_bytes())
        daemon_hash = gateway.client_hash(self.binaries / "luzeflowd", "dev.luzeflow.daemon")
        gui_hash = gateway.client_hash(self.gui, gateway.APP_ID)
        self.assertNotEqual(daemon_hash, gui_hash)
        self.assertEqual(pins, f"{daemon_hash}\n{gui_hash}\n".encode("ascii"))

    def test_first_install_writes_verified_helper_pins_and_plist_to_staging(self):
        directory = self.root / "gateway"
        helper = directory / "luzeflow-helper"
        clients = directory / "clients"
        plist = self.root / "LaunchDaemon.plist"
        template = self.root / "template.plist"
        specification = plistlib.loads(gateway.TEMPLATE.read_bytes())
        specification["ProgramArguments"][0] = str(helper)
        template.write_bytes(plistlib.dumps(specification))
        uid = os.getuid()
        with patch.multiple(gateway, DIRECTORY=directory, HELPER=helper, CLIENTS=clients,
                            PLIST=plist, TEMPLATE=template), \
                patch.object(gateway, "inspect_install", return_value=(False, None, None)), \
                patch.object(os, "chown"), patch.object(gateway, "bootstrap") as bootstrap:
            gateway.manage("install", self.work, uid)
            bootstrap.assert_called_once_with(uid)
        self.assertEqual(helper.read_bytes(), (self.binaries / helper.name).read_bytes())
        self.assertEqual(clients.read_text().splitlines(), [
            gateway.client_hash(self.binaries / "luzeflowd", "dev.luzeflow.daemon"),
            gateway.client_hash(self.gui, gateway.APP_ID),
        ])
        self.assertEqual(clients.stat().st_mode & 0o777, 0o600)
        self.assertEqual(plistlib.loads(plist.read_bytes())["ProgramArguments"], [str(helper), str(uid)])

    def test_rejects_mismatched_signed_helper_before_install(self):
        self.sign(self.sidecars / f"luzeflow-helper-{self.triple}", "other.helper")
        with self.assertRaisesRegex(ValueError, "luzeflow-helper differs"):
            gateway.verified_preview(self.work, os.getuid())

    def test_rejects_wrong_daemon_identity_even_when_reference_matches(self):
        self.install_sidecar("luzeflowd", "other.daemon")
        self.sign(self.app)
        with self.assertRaises(subprocess.CalledProcessError):
            gateway.verified_preview(self.work, os.getuid())

    def test_rejects_unsealed_resource(self):
        directory = self.app / "Contents/Resources"
        directory.mkdir(exist_ok=True)
        (directory / "extra").write_bytes(b"added after signing")
        with self.assertRaises(subprocess.CalledProcessError):
            gateway.verified_preview(self.work, os.getuid())


if __name__ == "__main__":
    unittest.main()
