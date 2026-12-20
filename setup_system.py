#!/usr/bin/python3
"""Installer-only administrative operations; no resident privileged helper."""
import configparser
import json
import os
from pathlib import Path
import pwd
import shutil
import sys

CFG = Path('/var/lib/waydroid/waydroid.cfg')
BACKUP = Path('/var/lib/waydroid/waydroid.cfg.before-on-demand')
RULE = Path('/etc/polkit-1/rules.d/49-waydroid-on-demand.rules')
SLEEP_BINARY = Path('/usr/local/libexec/waydroid-on-demand-sleep')
SLEEP_UNIT = Path('/etc/systemd/system/waydroid-on-demand-sleep.service')
SLEEP_DROPIN = Path('/etc/systemd/system/waydroid-container.service.d/50-on-demand-sleep.conf')
SLEEP_SOURCE = Path(__file__).resolve().parent / 'systemd'
KEY = 'persist.waydroid.multi_windows'
SETTINGS = {KEY: 'false', 'persist.waydroid.suspend': 'false'}
DISPLAY_KEYS = ('persist.waydroid.width', 'persist.waydroid.height')
MANAGED_KEYS = (*SETTINGS, *DISPLAY_KEYS)


def system_sleep_install(action, binary=None):
    if os.geteuid() != 0:
        raise SystemExit('Run this installer step with sudo.')
    if action == 'sleep-install':
        source = Path(binary)
        if not source.is_file():
            raise SystemExit('Build the Rust executable before installing the sleep guard.')
        # Root-owned copy: a system service must never execute the user's writable binary.
        SLEEP_BINARY.parent.mkdir(parents=True, exist_ok=True)
        temporary = SLEEP_BINARY.with_suffix('.new')
        temporary.unlink(missing_ok=True)
        with source.open('rb') as src, temporary.open('xb') as dst:
            shutil.copyfileobj(src, dst)
        temporary.chmod(0o755)
        temporary.replace(SLEEP_BINARY)
        for source_name, destination in (
                ('waydroid-on-demand-sleep.service', SLEEP_UNIT),
                ('50-on-demand-sleep.conf', SLEEP_DROPIN)):
            destination.parent.mkdir(parents=True, exist_ok=True)
            destination.write_text((SLEEP_SOURCE / source_name).read_text())
            destination.chmod(0o644)
    elif action == 'sleep-remove':
        for path in (SLEEP_UNIT, SLEEP_DROPIN, SLEEP_BINARY):
            path.unlink(missing_ok=True)
    else:
        raise SystemExit('Expected sleep-install or sleep-remove')


def system_install(action, username, mode='single-window', width='native', height='native'):
    if os.geteuid() != 0:
        raise SystemExit('Run this installer step with sudo.')
    user = pwd.getpwnam(username)
    if not user.pw_uid:
        raise SystemExit('A regular desktop user is required.')
    cfg = configparser.ConfigParser(interpolation=None)
    cfg.read(CFG)
    if not cfg.has_section('waydroid'):
        raise SystemExit('Waydroid must be initialized first.')
    if not cfg.has_section('properties'):
        cfg.add_section('properties')
    if action == 'install':
        if mode not in ('single-window', 'multi-window'):
            raise SystemExit('Expected single-window or multi-window')
        native_size = width == height == 'native'
        if not native_size and not (160 <= int(width) <= 9999 and 160 <= int(height) <= 9999):
            raise SystemExit('Android display dimensions are outside supported bounds.')
        if not BACKUP.exists():
            shutil.copy2(CFG, BACKUP)
        cfg['properties'].update(SETTINGS)
        cfg['properties'][KEY] = 'true' if mode == 'multi-window' else 'false'
        if native_size:
            previous = configparser.ConfigParser(interpolation=None)
            previous.read(BACKUP)
            for key in DISPLAY_KEYS:
                old = previous.get('properties', key, fallback=None)
                if old is None:
                    cfg.remove_option('properties', key)
                else:
                    cfg['properties'][key] = old
        else:
            cfg['properties']['persist.waydroid.width'] = str(int(width))
            cfg['properties']['persist.waydroid.height'] = str(int(height))
        RULE.write_text('''// Installed by Waydroid On Demand. No other service or action is allowed.
function waydroidDesktopUser(subject) {
    if (subject.user !== USERNAME) return false;
    if (subject.local && subject.active) return true;
    // D-Bus activation can place a desktop helper in user@UID.service rather
    // than a login session. Require an active, non-remote display session.
    if (subject.system_unit !== USER_UNIT) return false;
    try {
        var session = polkit.spawn(["/usr/bin/loginctl", "show-user", USER_ID,
                                    "--property=Display", "--value"]).trim();
        if (!/^[A-Za-z0-9_-]+$/.test(session)) return false;
        var details = polkit.spawn(["/usr/bin/loginctl", "show-session", session,
                                    "--property=Active", "--property=Remote"]);
        return /^Active=yes$/m.test(details) && /^Remote=no$/m.test(details);
    } catch (error) { return false; }
}
polkit.addRule(function(action, subject) {
    if (action.id === "org.freedesktop.systemd1.manage-units" &&
        action.lookup("unit") === "waydroid-container.service" &&
        (action.lookup("verb") === "start" || action.lookup("verb") === "stop") &&
        waydroidDesktopUser(subject)) {
        return polkit.Result.YES;
    }
});
'''.replace('USERNAME', json.dumps(username))
   .replace('USER_UNIT', json.dumps(f'user@{user.pw_uid}.service'))
   .replace('USER_ID', json.dumps(str(user.pw_uid))))
        RULE.chmod(0o644)
    elif action == 'remove':
        if BACKUP.exists():
            previous = configparser.ConfigParser(interpolation=None)
            previous.read(BACKUP)
            for key in MANAGED_KEYS:
                old = previous.get('properties', key, fallback=None)
                if old is None:
                    cfg.remove_option('properties', key)
                else:
                    cfg['properties'][key] = old
        RULE.unlink(missing_ok=True)
    else:
        raise SystemExit('Expected install or remove')
    # Only the lifecycle options change; graphics and ARM settings survive.
    temporary = CFG.with_suffix('.on-demand-new')
    with temporary.open('w') as output:
        cfg.write(output)
    shutil.copystat(CFG, temporary)
    temporary.replace(CFG)
    if action == 'remove':
        BACKUP.unlink(missing_ok=True)


if __name__ == '__main__':
    if sys.argv[1:2] in (['sleep-install'], ['sleep-remove']):
        system_sleep_install(*sys.argv[1:])
    else:
        system_install(*sys.argv[1:])
