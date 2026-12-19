#!/usr/bin/python3
"""Select the Intel GPU for Waydroid, or restore the previous graphics settings."""
import argparse
import configparser
import os
from pathlib import Path
import shutil
import subprocess

CFG = Path('/var/lib/waydroid/waydroid.cfg')
BACKUP = Path('/var/lib/waydroid/waydroid.cfg.before-intel-selection')
DRM = Path('/sys/class/drm')
DEV = Path('/dev/dri')
GPU_KEYS = ('ro.hardware.gralloc', 'ro.hardware.egl', 'ro.hardware.vulkan',
            'gralloc.gbm.device', 'debug.hwui.renderer')


def intel_node():
    candidates = []
    for node in sorted(DRM.glob('renderD*')):
        device = node / 'device'
        try:
            if (device / 'vendor').read_text().strip() != '0x8086':
                continue
            if (device / 'driver').resolve().name not in ('i915', 'xe'):
                continue
            primary = (device / 'boot_vga').exists() and (device / 'boot_vga').read_text().strip() == '1'
            target = DEV / node.name
            if target.exists():
                candidates.append((not primary, str(target)))
        except OSError:
            continue
    if not candidates:
        raise SystemExit('No supported Intel DRM render node was found.')
    return min(candidates)[1]


def apply_graphics(action):
    if os.geteuid() != 0:
        raise SystemExit('The configuration step requires sudo.')
    cfg = configparser.ConfigParser(interpolation=None)
    cfg.read(CFG)
    if not cfg.has_section('waydroid'):
        raise SystemExit('Waydroid must be initialized first.')
    if not cfg.has_section('properties'):
        cfg.add_section('properties')
    if action == 'intel':
        node = intel_node()
        if not BACKUP.exists():
            shutil.copy2(CFG, BACKUP)
        cfg['waydroid']['drm_device'] = node
        for key in GPU_KEYS:
            cfg.remove_option('properties', key)
        print(f'Selected Intel GPU {node}; removed conflicting graphics overrides.', flush=True)
    elif action == 'restore':
        if not BACKUP.exists():
            raise SystemExit('No saved graphics configuration exists.')
        old = configparser.ConfigParser(interpolation=None)
        old.read(BACKUP)
        for section, key in [('waydroid', 'drm_device'), *[('properties', key) for key in GPU_KEYS]]:
            previous = old.get(section, key, fallback=None)
            if previous is None:
                cfg.remove_option(section, key)
            else:
                cfg[section][key] = previous
        print('Restored the previous graphics selection.', flush=True)
    else:
        raise SystemExit('Expected intel or restore')
    temporary = CFG.with_suffix('.graphics-new')
    with temporary.open('w') as output:
        cfg.write(output)
    shutil.copystat(CFG, temporary)
    temporary.replace(CFG)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('action', choices=['intel', 'restore'])
    parser.add_argument('--apply', action='store_true', help=argparse.SUPPRESS)
    args = parser.parse_args()
    if args.apply:
        apply_graphics(args.action)
        return
    if os.geteuid() == 0:
        parser.error('Run as your desktop user; the tool requests sudo for configuration.')
    if args.action == 'intel':
        print(f'Intel render node: {intel_node()}', flush=True)
    elif not BACKUP.exists():
        parser.error('No saved graphics configuration exists.')
    subprocess.run(['sudo', '-v'], check=True)
    subprocess.run(['/usr/bin/waydroid', 'session', 'stop'], check=False)
    subprocess.run(['sudo', '/usr/bin/systemctl', 'stop', 'waydroid-container.service'], check=True)
    subprocess.run(['sudo', '/usr/bin/python3', str(Path(__file__).resolve()), args.action, '--apply'], check=True)
    subprocess.run(['sudo', '/usr/bin/waydroid', 'upgrade', '-o'], check=True)
    print('Graphics configuration applied. Android is stopped. Open Economist (on demand) when ready.')


if __name__ == '__main__':
    main()
