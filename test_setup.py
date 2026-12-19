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
import install


class SetupTests(unittest.TestCase):
    def test_portrait_size_uses_display_and_leaves_room_for_desktop(self):
        import json
        result = subprocess.CompletedProcess([], 0, json.dumps({'outputs': [
            {'enabled': True, 'connected': True, 'priority': 1, 'scale': 1,
             'size': {'width': 1366, 'height': 768}}]}))
        with patch.object(install.subprocess, 'run', return_value=result):
            self.assertEqual(install.portrait_size(), ('480', '704'))

    def test_portrait_size_has_fallback_when_desktop_tool_is_missing(self):
        with patch.object(install.subprocess, 'run', side_effect=FileNotFoundError):
            self.assertEqual(install.portrait_size(), ('480', '720'))

    def test_activation_file_is_written_before_session_bus_reload(self):
        with tempfile.TemporaryDirectory() as directory:
            destination = Path(directory) / 'new/services/local.WaydroidOnDemand.service'
            calls = []
            class Bus:
                def call_blocking(self, *args):
                    self_content = destination.read_text()
                    self_test.assertIn('Name=local.WaydroidOnDemand', self_content)
                    self_test.assertIn('Exec=/tmp/controller daemon', self_content)
                    calls.append(args)
            self_test = self
            install.install_activation(Bus(), Path('/tmp/controller'), destination)
            self.assertEqual(calls, [('org.freedesktop.DBus', '/org/freedesktop/DBus',
                                     'org.freedesktop.DBus', 'ReloadConfig', '', ())])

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
                    self.assertEqual(parsed['properties'][setup_system.KEY], 'false')
                    self.assertEqual(parsed['properties']['persist.waydroid.suspend'], 'false')
                    self.assertFalse(parsed.has_option('properties', 'persist.waydroid.width'))
                    setup_system.system_install('install', username, 'single-window', '480', '704')
                    portrait = configparser.ConfigParser()
                    portrait.read(cfg)
                    self.assertEqual(portrait['properties']['persist.waydroid.width'], '480')
                    self.assertEqual(portrait['properties']['persist.waydroid.height'], '704')
                    setup_system.system_install('install', username)
                    native = configparser.ConfigParser()
                    native.read(cfg)
                    self.assertFalse(native.has_option('properties', 'persist.waydroid.width'))
                    self.assertFalse(native.has_option('properties', 'persist.waydroid.height'))
                    setup_system.system_install('install', username, 'multi-window')
                    mode_check = configparser.ConfigParser()
                    mode_check.read(cfg)
                    self.assertEqual(mode_check['properties'][setup_system.KEY], 'true')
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
