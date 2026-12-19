#!/usr/bin/python3
"""Install or remove Waydroid On Demand for the current KDE desktop user."""
import argparse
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


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--uninstall', action='store_true')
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
    print('Setup will close Android apps, enable separate app windows, and disable Android at boot.', flush=True)
    run(['sudo', '-v'])
    run(['/usr/bin/waydroid', 'session', 'stop'], check=False)
    run(['sudo', '/usr/bin/systemctl', 'stop', 'waydroid-container.service'])
    run(['sudo', '/usr/bin/python3', SOURCE / 'setup_system.py', 'install', username])
    run(['sudo', '/usr/bin/waydroid', 'upgrade', '-o'])
    run(['sudo', '/usr/bin/systemctl', 'disable', 'waydroid-container.service'])
    TARGET.mkdir(parents=True, exist_ok=True)
    for filename in FILES:
        if SOURCE != TARGET:
            shutil.copy2(SOURCE / filename, TARGET / filename)
    shutil.copy2(BINARY, TARGET / 'waydroid-on-demand')
    (TARGET / 'waydroid-on-demand').chmod(0o755)
    ACTIVATION.parent.mkdir(parents=True, exist_ok=True)
    # D-Bus service Exec uses shell-style quoting; there is no shell evaluation.
    import shlex
    ACTIVATION.write_text('[D-BUS Service]\nName=local.WaydroidOnDemand\n'
                          f'Exec={shlex.quote(str(TARGET / "waydroid-on-demand"))} daemon\n')
    run([TARGET / 'waydroid-on-demand', 'refresh'])
    if shutil.which('kbuildsycoca6'):
        run(['kbuildsycoca6', '--noincremental'], check=False)
    print('\nInstalled. Open Economist (on demand) from your application menu.')
    print('After installing Audible, add its shortcut with:')
    print(f'"{TARGET / "waydroid-on-demand"}" refresh')


if __name__ == '__main__':
    try:
        main()
    except (subprocess.CalledProcessError, OSError) as exc:
        print(f'Setup stopped: {exc}', file=sys.stderr)
        print('Fix the error and rerun. The setup is designed to be rerun safely.', file=sys.stderr)
        sys.exit(1)
