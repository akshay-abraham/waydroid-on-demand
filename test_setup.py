"""Installer tests confined to a temporary directory; no sudo or live changes."""
import configparser
import os
from pathlib import Path
import pwd
import shutil
import subprocess
import tempfile
import unittest
from unittest.mock import patch

import setup_system


class SetupTests(unittest.TestCase):
    def test_install_and_remove_preserve_graphics_houdini_and_previous_window_setting(self):
        for previous in (None, 'false', 'true'):
            with self.subTest(previous=previous), tempfile.TemporaryDirectory() as directory:
                root = Path(directory)
                cfg = root / 'waydroid.cfg'
                backup = root / 'before.cfg'
                rule = root / 'rules.js'
                original = '[waydroid]\narch=x86_64\n[properties]\nro.hardware.egl=swiftshader\nro.dalvik.vm.native.bridge=libhoudini.so\npersist.waydroid.suspend=true\n'
                if previous is not None:
                    original += f'persist.waydroid.multi_windows={previous}\n'
                cfg.write_text(original)
                username = pwd.getpwuid(os.getuid()).pw_name
                with patch.multiple(setup_system, CFG=cfg, BACKUP=backup, RULE=rule), patch('os.geteuid', return_value=0):
                    setup_system.system_install('install', username)
                    first_backup = backup.read_text()
                    setup_system.system_install('install', username)
                    self.assertEqual(backup.read_text(), first_backup)
                    parsed = configparser.ConfigParser()
                    parsed.read(cfg)
                    self.assertEqual(parsed['properties']['ro.hardware.egl'], 'swiftshader')
                    self.assertEqual(parsed['properties']['ro.dalvik.vm.native.bridge'], 'libhoudini.so')
                    self.assertEqual(parsed['properties'][setup_system.KEY], 'true')
                    self.assertEqual(parsed['properties']['persist.waydroid.suspend'], 'false')
                    self.assertIn('subject.local && subject.active', rule.read_text())
                    if shutil.which('node'):
                        subprocess.run(['node', str(Path(__file__).with_name('test_polkit.js')),
                                        str(rule), username, str(os.getuid())], check=True,
                                       capture_output=True, text=True)
                    setup_system.system_install('remove', username)
                    restored = configparser.ConfigParser()
                    restored.read(cfg)
                    self.assertEqual(restored.get('properties', setup_system.KEY, fallback=None), previous)
                    self.assertEqual(restored['properties']['ro.hardware.egl'], 'swiftshader')
                    self.assertEqual(restored['properties']['persist.waydroid.suspend'], 'true')
                    self.assertFalse(rule.exists())


if __name__ == '__main__':
    unittest.main()
