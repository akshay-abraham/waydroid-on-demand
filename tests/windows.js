// Run with node. The mock exposes only documented KDE scripting primitives.
const assert = require('node:assert/strict');
const fs = require('node:fs');
const vm = require('node:vm');
function signal() {
    const listeners = [];
    return {connect: fn => listeners.push(fn), emit: (...args) => listeners.forEach(fn => fn(...args))};
}
function window(id, app, minimized = false) {
    return {internalId: id, resourceClass: app, resourceName: '', desktopFileName: app,
            minimized, windowClassChanged: signal(), desktopFileNameChanged: signal()};
}
let windows = [window('1', 'waydroid.com.economist.lamarr')];
const reports = [];
const workspace = {windowList: () => windows, windowAdded: signal(), windowRemoved: signal()};
const context = vm.createContext({workspace,
    QTimer: function() { this.timeout = signal(); this.start = () => {}; },
    callDBus: (service, path, iface, method, payload) => {
        assert.equal(service, 'local.WaydroidOnDemand');
        assert.equal(method, 'Snapshot');
        reports.push(JSON.parse(payload));
    }
});
vm.runInContext(fs.readFileSync(require('node:path').join(__dirname, '../assets/windows.js'), 'utf8'), context);
assert.equal(reports.at(-1).length, 1);
const audible = window('2', 'waydroid.com.audible.application', true);
windows.push(audible);
workspace.windowAdded.emit(audible);
assert.equal(reports.at(-1).length, 2, 'minimized windows must remain counted');
windows = windows.slice(1);
workspace.windowRemoved.emit();
assert.equal(reports.at(-1)[0][0], '2');
windows = [];
context.heartbeat.timeout.emit();
assert.equal(reports.at(-1).length, 0);
audible.desktopFileNameChanged.emit();
assert.equal(reports.at(-1).length, 0);
console.log('KDE listener mock: startup, add, minimize, close, and heartbeat passed.');
