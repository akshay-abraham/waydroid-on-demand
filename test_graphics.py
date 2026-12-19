"""GPU configuration tests use temporary files, never live devices."""
import configparser
import os
from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch

import graphics


class GraphicsTests(unittest.TestCase):
    def test_intel_selection_ignores_lower_numbered_nouveau_and_restores_exact_gpu_values(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            drm, dev = root / 'drm', root / 'dev'
            dev.mkdir()
            for name, vendor, driver in [('renderD128', '0x10de', 'nouveau'), ('renderD129', '0x8086', 'i915')]:
                device = drm / name / 'device'
                device.mkdir(parents=True)
                (device / 'vendor').write_text(vendor)
                (device / 'driver').symlink_to(root / driver)
                (dev / name).touch()
            cfg, backup = root / 'waydroid.cfg', root / 'backup.cfg'
            cfg.write_text('[waydroid]\narch=x86_64\n[properties]\nro.hardware.egl=swiftshader\nro.hardware.gralloc=default\nro.dalvik.vm.native.bridge=libhoudini.so\npersist.waydroid.multi_windows=false\n')
            with patch.multiple(graphics, CFG=cfg, BACKUP=backup, DRM=drm, DEV=dev), patch('os.geteuid', return_value=0):
                self.assertEqual(graphics.intel_node(), str(dev / 'renderD129'))
                graphics.apply_graphics('intel')
                first = backup.read_bytes()
                graphics.apply_graphics('intel')
                self.assertEqual(backup.read_bytes(), first)
                selected = configparser.ConfigParser()
                selected.read(cfg)
                self.assertEqual(selected['waydroid']['drm_device'], str(dev / 'renderD129'))
                self.assertFalse(selected.has_option('properties', 'ro.hardware.egl'))
                self.assertFalse(selected.has_option('properties', 'ro.hardware.gralloc'))
                self.assertEqual(selected['properties']['ro.dalvik.vm.native.bridge'], 'libhoudini.so')
                self.assertEqual(selected['properties']['persist.waydroid.multi_windows'], 'false')
                graphics.apply_graphics('restore')
                restored = configparser.ConfigParser()
                restored.read(cfg)
                self.assertFalse(restored.has_option('waydroid', 'drm_device'))
                self.assertEqual(restored['properties']['ro.hardware.egl'], 'swiftshader')
                self.assertEqual(restored['properties']['ro.hardware.gralloc'], 'default')

    def test_missing_intel_does_not_modify_config(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            cfg = root / 'waydroid.cfg'
            cfg.write_text('[waydroid]\narch=x86_64\n')
            original = cfg.read_bytes()
            with patch.multiple(graphics, CFG=cfg, BACKUP=root / 'backup', DRM=root / 'missing'), patch('os.geteuid', return_value=0):
                with self.assertRaises(SystemExit):
                    graphics.apply_graphics('intel')
            self.assertEqual(cfg.read_bytes(), original)


if __name__ == '__main__':
    unittest.main()
