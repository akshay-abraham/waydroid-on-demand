#!/usr/bin/python3
"""On-demand KDE/Waydroid integration. No root daemon or shell commands."""
import argparse
import configparser
import json
import logging
from logging.handlers import RotatingFileHandler
import os
from pathlib import Path
import re
import subprocess
import sys
import threading
import time

import dbus
import dbus.service
from dbus.mainloop.glib import DBusGMainLoop
from gi.repository import GLib
from policy import Policy

NAME = 'local.WaydroidOnDemand'
SCRIPT_NAME = 'waydroid-on-demand'
ROOT = Path(__file__).resolve().parent
DATA = Path(os.environ.get('XDG_DATA_HOME', Path.home() / '.local/share'))
STATE = Path(os.environ.get('XDG_STATE_HOME', Path.home() / '.local/state')) / SCRIPT_NAME
SERVICE = 'waydroid-container.service'
WAYDROID = '/usr/bin/waydroid'


def run(argv, timeout=30, env=None):
    result = subprocess.run(argv, capture_output=True, text=True, timeout=timeout, env=env)
    if result.returncode:
        raise RuntimeError((result.stderr or result.stdout or str(argv)).strip())
    return result.stdout.strip()


def notify(message):
    logging.warning(message)
    try:
        subprocess.Popen(['/usr/bin/notify-send', 'Android apps', message],
                         stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    except OSError:
        pass


def applications():
    for path in (DATA / 'applications').glob('waydroid.*.desktop'):
        package = path.name[len('waydroid.'):-len('.desktop')]
        if re.fullmatch(r'[A-Za-z0-9_]+(?:\.[A-Za-z0-9_]+)+', package):
            parser = configparser.ConfigParser(interpolation=None, strict=False)
            parser.optionxform = str
            try:
                parser.read(path)
                yield package, parser['Desktop Entry']
            except (configparser.Error, KeyError):
                continue


def refresh():
    """Separate names prevent Waydroid from overwriting our Exec commands."""
    count = 0
    for package, entry in applications():
        title = entry.get('Name', package)
        if package != 'com.economist.lamarr' and 'audible' not in title.lower():
            continue
        desktop = DATA / 'applications' / f'on-demand.{package}.desktop'
        # Exec quoting follows desktop-entry syntax, not shell syntax.
        path = str(ROOT / 'controller.py')
        escaped = path.replace('\\', '\\\\').replace('"', '\\"').replace('`', '\\`').replace('$', '\\$').replace('%', '%%')
        desktop.write_text('[Desktop Entry]\nType=Application\n'
                           f'Name={title} (on demand)\n'
                           f'Exec=/usr/bin/python3 "{escaped}" launch {package}\n'
                           f'Icon={entry.get("Icon", "waydroid")}\n'
                           'Terminal=false\nCategories=Utility;\n'
                           f'StartupWMClass=waydroid.{package}\n')
        print(f'Added {title} (on demand)')
        count += 1
    if not count:
        print('No installed Economist or Audible launcher found.')


class Controller(dbus.service.Object):
    def __init__(self, bus, loop):
        self.bus = bus
        self.loop = loop
        self.name = dbus.service.BusName(NAME, bus=bus, do_not_queue=True)
        super().__init__(bus, '/Controller')
        self.policy = Policy()
        self.busy = False
        self.stopping = False
        self.queue = []
        self.awaiting = None
        self.launches = []
        self.active = False
        self.created = time.monotonic()
        self.scripting = dbus.Interface(bus.get_object('org.kde.KWin', '/Scripting'),
                                        'org.kde.kwin.Scripting')
        self.scripting.unloadScript(SCRIPT_NAME)
        number = int(self.scripting.loadScript(str(ROOT / 'windows.js'), SCRIPT_NAME))
        if number < 0:
            raise RuntimeError('KDE could not load the Android window monitor.')
        script = dbus.Interface(bus.get_object('org.kde.KWin', f'/Scripting/Script{number}'),
                                'org.kde.kwin.Script')
        # Asynchronous: the script calls Snapshot back into this main loop.
        script.run(reply_handler=lambda: None, error_handler=self.monitor_error)
        GLib.timeout_add_seconds(2, self.tick)
        bus.add_signal_receiver(self.owner_changed, signal_name='NameOwnerChanged',
                                dbus_interface='org.freedesktop.DBus', arg0='org.kde.KWin')

    def monitor_error(self, error):
        notify(f'Window monitoring failed; automatic shutdown is disabled. {error}')
        self.policy.last_snapshot = None

    def owner_changed(self, name, old, new):
        if old:
            self.policy.last_snapshot = None
            notify('KDE restarted. Android was left running; reopen an on-demand launcher to reconnect.')
            self.finish()

    @dbus.service.method(NAME, in_signature='s', out_signature='', sender_keyword='sender')
    def Snapshot(self, payload, sender=None):
        # Only the actual compositor can provide the shutdown decision's input.
        if sender != self.bus.get_name_owner('org.kde.KWin'):
            raise dbus.exceptions.DBusException('Window snapshots must come from KDE.')
        rows = json.loads(str(payload))
        if not isinstance(rows, list) or any(not isinstance(row, list) or len(row) != 4 for row in rows):
            raise ValueError('Invalid window snapshot')
        self.policy.snapshot(rows, time.monotonic())
        if self.awaiting and self.awaiting not in self.policy.pending:
            self.awaiting = None
            self.dispatch()

    @dbus.service.method(NAME, in_signature='sa{ss}', out_signature='')
    def Launch(self, package, environment):
        package = str(package)
        if package not in {p for p, _ in applications()}:
            raise dbus.exceptions.DBusException('No installed Waydroid launcher for that package.')
        if self.stopping:
            raise dbus.exceptions.DBusException('Android is stopping; try again in a few seconds.')
        if package == self.awaiting or any(p == package for p, _ in self.queue):
            return
        env = os.environ.copy()
        for key in ('WAYLAND_DISPLAY', 'DISPLAY', 'XDG_CURRENT_DESKTOP'):
            if key in environment:
                env[key] = str(environment[key])
        self.policy.launch(package, time.monotonic())
        self.queue.append((package, env))
        self.active = True
        self.dispatch()

    @dbus.service.method(NAME, in_signature='', out_signature='s')
    def Status(self):
        return json.dumps({'windows': len(self.policy.windows),
                           'pending': list(self.policy.pending), 'busy': self.busy,
                           'monitor_healthy': self.policy.last_snapshot is not None and
                           time.monotonic() - self.policy.last_snapshot < 12})

    @dbus.service.method(NAME, in_signature='', out_signature='')
    def Quit(self):
        # Used by uninstall: do not terminate the user's Android apps.
        if self.busy or self.stopping:
            raise dbus.exceptions.DBusException('An operation is in progress; retry shortly.')
        self.finish()

    def dispatch(self):
        if self.busy or self.awaiting or not self.queue:
            return
        if self.policy.last_snapshot is None or time.monotonic() - self.policy.last_snapshot >= 12:
            return
        package, env = self.queue.pop(0)
        self.busy = True
        self.awaiting = package
        self.policy.launch(package, time.monotonic())
        threading.Thread(target=self.start_app, args=(package, env), daemon=True).start()

    def start_app(self, package, env):
        error = None
        try:
            run(['/usr/bin/systemctl', '--no-ask-password', 'start', SERVICE], timeout=90)
            # Waydroid launches after Android is unlocked and reuses an existing
            # session. This process can stay alive for the life of the session.
            process = subprocess.Popen([WAYDROID, 'app', 'launch', package], env=env,
                                       stdout=subprocess.PIPE, stderr=subprocess.STDOUT,
                                       text=True, start_new_session=True)
            threading.Thread(target=self.read_output, args=(process,), daemon=True).start()
            self.launches.append(process)
            time.sleep(1)
            if process.poll() not in (None, 0):
                raise RuntimeError('Waydroid could not launch the app. See controller.log.')
        except Exception as exc:
            error = str(exc)
        GLib.idle_add(self.started, package, error)

    @staticmethod
    def read_output(process):
        with process.stdout:
            for line in process.stdout:
                logging.info('Waydroid: %s', line.rstrip())
        process.wait()

    def started(self, package, error):
        self.busy = False
        if error:
            self.policy.pending.pop(package, None)
            self.awaiting = None
            notify(f'Could not open {package}: {error}')
        self.dispatch()
        return False

    def tick(self):
        self.dispatch()
        self.launches = [p for p in self.launches if p.poll() is None]
        should_stop, expired = self.policy.tick(time.monotonic(), self.busy or bool(self.queue))
        for package in expired:
            if self.awaiting == package:
                self.awaiting = None
            notify(f'No window appeared for {package} within three minutes. Check the Android logs.')
        if self.active and should_stop and not self.stopping:
            self.stopping = True
            threading.Thread(target=self.stop_android, daemon=True).start()
        if not self.active and time.monotonic() - self.created > 30:
            self.finish()
        # Never shut down based on missing monitor input, including at startup.
        if self.active and self.queue and time.monotonic() - self.created > 30 and self.policy.last_snapshot is None:
            notify('KDE window monitoring did not start. Android was not started.')
            self.finish()
        return True

    def stop_android(self):
        try:
            logging.info('Last Android window closed; stopping Android.')
            run([WAYDROID, 'session', 'stop'], timeout=30)
            run(['/usr/bin/systemctl', '--no-ask-password', 'stop', SERVICE], timeout=60)
        except Exception as exc:
            notify(f'Could not fully stop Android: {exc}')
        GLib.idle_add(self.finish)

    def finish(self):
        try:
            self.scripting.unloadScript(SCRIPT_NAME)
        except dbus.DBusException:
            pass
        self.loop.quit()
        return False


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('action', choices=['daemon', 'launch', 'refresh', 'status', 'quit'])
    parser.add_argument('package', nargs='?')
    args = parser.parse_args()
    if args.action == 'refresh':
        refresh()
        return
    STATE.mkdir(parents=True, exist_ok=True)
    handler = RotatingFileHandler(STATE / 'controller.log', maxBytes=500000, backupCount=1)
    logging.basicConfig(level=logging.INFO, handlers=[handler], format='%(asctime)s %(message)s')
    DBusGMainLoop(set_as_default=True)
    bus = dbus.SessionBus()
    if args.action == 'daemon':
        loop = GLib.MainLoop()
        controller = Controller(bus, loop)
        loop.run()
        return
    if args.action in ('status', 'quit') and not bus.name_has_owner(NAME):
        print('On-demand helper is stopped.')
        return
    interface = dbus.Interface(bus.get_object(NAME, '/Controller'), NAME)
    if args.action == 'launch':
        if not args.package:
            parser.error('launch requires an Android package name')
        environment = {k: os.environ[k] for k in ('WAYLAND_DISPLAY', 'DISPLAY', 'XDG_CURRENT_DESKTOP') if k in os.environ}
        for attempt in range(15):
            try:
                interface = dbus.Interface(bus.get_object(NAME, '/Controller'), NAME)
                interface.Launch(args.package, environment, timeout=30)
                break
            except dbus.DBusException as exc:
                if 'Android is stopping' not in str(exc) or attempt == 14:
                    raise
                time.sleep(1)
    elif args.action == 'status':
        print(interface.Status())
    else:
        interface.Quit()


if __name__ == '__main__':
    try:
        main()
    except Exception as exc:
        notify(str(exc))
        print(str(exc), file=sys.stderr)
        sys.exit(1)
