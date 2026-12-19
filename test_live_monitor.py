"""Observe KDE briefly without starting Android or installing anything."""
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import time

import dbus

binary = Path(sys.argv[1] if len(sys.argv) > 1 else 'rust/app/target/release/waydroid-on-demand').resolve()
bus = dbus.SessionBus()
if bus.name_has_owner('local.WaydroidOnDemand'):
    raise SystemExit('Another controller is running; stop it before the isolated monitor test.')
shutil.copy2(Path(__file__).with_name('windows.js'), binary.with_name('windows.js'))
process = subprocess.Popen([str(binary), 'daemon'])
try:
    deadline = time.monotonic() + 15
    while time.monotonic() < deadline:
        if process.poll() is not None:
            raise RuntimeError('The controller exited before the monitor became ready.')
        output = subprocess.check_output([str(binary), 'status'], text=True).strip()
        if output.startswith('{'):
            status = json.loads(output)
            if status.get('monitor_healthy'):
                break
        time.sleep(0.2)
    else:
        raise RuntimeError('No healthy live KDE snapshot within 15 seconds.')
    def cpu_ticks():
        fields = Path(f'/proc/{process.pid}/stat').read_text().split()
        return int(fields[13]) + int(fields[14])
    initial_cpu = cpu_ticks()
    start = time.monotonic()
    time.sleep(6)
    cpu_seconds = (cpu_ticks() - initial_cpu) / os.sysconf('SC_CLK_TCK')
    elapsed = time.monotonic() - start
    memory = next(line for line in Path(f'/proc/{process.pid}/status').read_text().splitlines() if line.startswith('VmRSS:'))
    final = json.loads(subprocess.check_output([str(binary), 'status'], text=True))
    if not final.get('monitor_healthy'):
        raise RuntimeError('The KDE monitor became unhealthy during observation.')
    print(json.dumps({'live_kde_monitor': final, 'memory': memory,
                      'cpu_percent_of_one_core': round(cpu_seconds / elapsed * 100, 3),
                      'sample_seconds': round(elapsed, 2)}, indent=2), flush=True)
finally:
    if process.poll() is None:
        subprocess.run([str(binary), 'quit'], check=False)
        try:
            process.wait(timeout=5)
        except subprocess.TimeoutExpired:
            process.terminate()
            process.wait(timeout=5)
    scripting = dbus.Interface(bus.get_object('org.kde.KWin', '/Scripting'), 'org.kde.kwin.Scripting')
    if scripting.isScriptLoaded('waydroid-on-demand'):
        scripting.unloadScript('waydroid-on-demand')
        raise RuntimeError('Controller exited without unloading the listener.')
print('Controller exited and KDE listener unloaded. Android was not started.')
