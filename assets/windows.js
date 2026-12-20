// Loaded only while the on-demand controller is running. Minimized windows
// remain in windowList(), and therefore keep Android alive.
function report() {
    var rows = workspace.windowList().map(function (w) {
        return [String(w.internalId), String(w.resourceClass),
                String(w.resourceName), String(w.desktopFileName)];
    });
    callDBus('local.WaydroidOnDemand', '/Controller',
             'local.WaydroidOnDemand', 'Snapshot', JSON.stringify(rows));
}
function added(w) {
    w.windowClassChanged.connect(report);
    w.desktopFileNameChanged.connect(report);
    report();
}
workspace.windowAdded.connect(added);
workspace.windowRemoved.connect(report);
workspace.windowList().forEach(function(w) {
    w.windowClassChanged.connect(report);
    w.desktopFileNameChanged.connect(report);
});
// Heartbeat also corrects snapshots taken during a window-removal signal.
var heartbeat = new QTimer();
heartbeat.interval = 3000;
heartbeat.timeout.connect(report);
heartbeat.start();
report();
