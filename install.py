#!/usr/bin/python3
"""Install or remove Waydroid On Demand for the current KDE desktop user."""
import argparse
import json
import os
from pathlib import Path
import pwd
import shutil
import subprocess
import sys

SOURCE = Path(__file__).resolve().parent
DATA = Path(os.environ.get('XDG_DATA_HOME', Path.home() / '.local/share'))
TARGET = DATA / 'waydroid-on-demand'
ACTIVATION = DATA / 'dbus-1/services/local.WaydroidOnDemand.service'
FILES = ('windows.js', 'setup_system.py')
BINARY = SOURCE / 'rust/app/target/release/waydroid-on-demand'


def run(argv, check=True):
    return subprocess.run([str(a) for a in argv], check=check)


def install_activation(bus, binary, destination=ACTIVATION):
    import shlex
    destination.parent.mkdir(parents=True, exist_ok=True)
    destination.write_text('[D-BUS Service]\nName=local.WaydroidOnDemand\n'
                           f'Exec={shlex.quote(str(binary))} daemon\n')
    # A session bus may not watch a service directory created during this login.
    # Explicit reload makes the newly installed name activatable immediately.
    bus.call_blocking('org.freedesktop.DBus', '/org/freedesktop/DBus',
                      'org.freedesktop.DBus', 'ReloadConfig', '', ())


def portrait_size():
    try:
        result = subprocess.run(['kscreen-doctor', '-j'], check=True, capture_output=True,
                                text=True, timeout=5)
        outputs = [output for output in json.loads(result.stdout)['outputs']
                   if output.get('enabled') and output.get('connected')]
        screen = min(outputs, key=lambda output: output.get('priority', 999) or 999)
        scale = float(screen.get('scale', 1))
        width = min(480, int(screen['size']['width'] / scale) - 32)
        height = int(screen['size']['height'] / scale) - 64
        if width < 160 or height < 160 or width > 9999 or height > 9999:
            raise ValueError('Unsupported display geometry')
        return str(width), str(height)
    except (OSError, subprocess.SubprocessError, KeyError, ValueError, TypeError, ZeroDivisionError):
        return '480', '720'


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--uninstall', action='store_true')
    parser.add_argument('--multi-window', action='store_true',
                        help='Enable separate Android windows (may trigger Waydroid display crashes)')
    parser.add_argument('--portrait', action='store_true',
                        help='Override Android display dimensions; leave off when diagnosing graphics crashes')
    args = parser.parse_args()
    if os.geteuid() == 0:
        parser.error('Run as your regular user. The script requests sudo for specific steps.')
    if os.environ.get('XDG_SESSION_TYPE') != 'wayland' or 'KDE' not in os.environ.get('XDG_CURRENT_DESKTOP', ''):
        parser.error('This integration requires a KDE Plasma Wayland desktop.')
    # Dependencies already provided with Fedora's Waydroid package.
    import dbus
    from gi.repository import GLib
    username = pwd.getpwuid(os.getuid()).pw_name
    if args.uninstall:
        if TARGET.exists():
            run([TARGET / 'waydroid-on-demand', 'quit'])
        run(['/usr/bin/waydroid', 'session', 'stop'], check=False)
        run(['sudo', '/usr/bin/systemctl', 'stop', 'waydroid-container.service'])
        run(['sudo', '/usr/bin/systemctl', 'disable', '--now', 'waydroid-on-demand-sleep.service'], check=False)
        run(['sudo', '/usr/bin/python3', SOURCE / 'setup_system.py', 'sleep-remove'])
        run(['sudo', '/usr/bin/systemctl', 'daemon-reload'])
        run(['sudo', '/usr/bin/python3', SOURCE / 'setup_system.py', 'remove', username])
        run(['sudo', '/usr/bin/waydroid', 'upgrade', '-o'])
        ACTIVATION.unlink(missing_ok=True)
        for path in (DATA / 'applications').glob('on-demand.*.desktop'):
            # Remove only this integration's generated shortcuts.
            if str(TARGET / 'waydroid-on-demand') in path.read_text():
                path.unlink()
        if TARGET != SOURCE and TARGET.exists():
            shutil.rmtree(TARGET)
        print('Removed integration. Android apps and their data were preserved; Android is stopped.')
        return
    bus = dbus.SessionBus()
    if not bus.name_has_owner('org.kde.KWin'):
        parser.error('KDE window manager is not available on this session bus.')
    print('Building/checking the Rust executable before changing the desktop...', flush=True)
    run(['cargo', 'build', '--locked', '--release', '--manifest-path', SOURCE / 'rust/app/Cargo.toml'])
    if bus.name_has_owner('local.WaydroidOnDemand'):
        run([TARGET / 'waydroid-on-demand', 'quit'])
    mode = 'multi-window' if args.multi_window else 'single-window'
    width, height = portrait_size() if args.portrait else ('native', 'native')
    dimensions = f'{width}×{height}' if args.portrait else 'the original display dimensions'
    print(f'Setup will close Android apps, use {mode} mode with {dimensions}, disable Android at boot, and stop Android before laptop sleep.', flush=True)
    run(['sudo', '-v'])
    run(['/usr/bin/waydroid', 'session', 'stop'], check=False)
    run(['sudo', '/usr/bin/systemctl', 'stop', 'waydroid-container.service'])
    run(['sudo', '/usr/bin/python3', SOURCE / 'setup_system.py', 'install', username, mode, width, height])
    run(['sudo', '/usr/bin/waydroid', 'upgrade', '-o'])
    run(['sudo', '/usr/bin/systemctl', 'disable', 'waydroid-container.service'])
    run(['sudo', '/usr/bin/python3', SOURCE / 'setup_system.py', 'sleep-install', BINARY])
    run(['sudo', '/usr/bin/systemctl', 'daemon-reload'])
    run(['sudo', '/usr/bin/systemctl', 'enable', 'waydroid-on-demand-sleep.service'])
    TARGET.mkdir(parents=True, exist_ok=True)
    for filename in FILES:
        if SOURCE != TARGET:
            shutil.copy2(SOURCE / filename, TARGET / filename)
    shutil.copy2(BINARY, TARGET / 'waydroid-on-demand')
    (TARGET / 'waydroid-on-demand').chmod(0o755)
    install_activation(bus, TARGET / 'waydroid-on-demand')
    run([TARGET / 'waydroid-on-demand', 'refresh'])
    if shutil.which('kbuildsycoca6'):
        run(['kbuildsycoca6', '--noincremental'], check=False)
    print('\nInstalled. Open Economist (on demand) from your application menu.')


if __name__ == '__main__':
    try:
        main()
    except (subprocess.CalledProcessError, OSError) as exc:
        print(f'Setup stopped: {exc}', file=sys.stderr)
        print('Fix the error and rerun. The setup is designed to be rerun safely.', file=sys.stderr)
        sys.exit(1)
