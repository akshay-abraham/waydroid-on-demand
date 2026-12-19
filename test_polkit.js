const assert = require('node:assert/strict');
const fs = require('node:fs');
const vm = require('node:vm');
const [path, user, uid] = process.argv.slice(2);
let check;
let session = '2';
let details = 'Active=yes\nRemote=no\n';
vm.runInNewContext(fs.readFileSync(path, 'utf8'), {polkit: {
    addRule: fn => { check = fn; }, Result: {YES: 'yes'},
    spawn: args => {
        assert.equal(args[0], '/usr/bin/loginctl');
        return args[1] === 'show-user' ? session : details;
    }
}});
function result(overrides = {}, subjectOverrides = {}) {
    const values = {unit: 'waydroid-container.service', verb: 'start', ...overrides};
    return check({id: 'org.freedesktop.systemd1.manage-units', lookup: key => values[key]},
                 {user, local: true, active: true, ...subjectOverrides});
}
assert.equal(result(), 'yes');
assert.equal(result({verb: 'stop'}), 'yes');
assert.equal(result({unit: 'sshd.service'}), undefined);
assert.equal(result({verb: 'restart'}), undefined);
assert.equal(result({}, {user: 'some-other-user'}), undefined);
assert.equal(result({}, {active: false}), undefined);
const daemon = {local: false, active: false, system_unit: `user@${uid}.service`};
assert.equal(result({}, daemon), 'yes');
details = 'Active=no\nRemote=no\n';
assert.equal(result({}, daemon), undefined);
details = 'Active=yes\nRemote=yes\n';
assert.equal(result({}, daemon), undefined);
details = 'Active=yes\nRemote=no\n';
session = '';
assert.equal(result({}, daemon), undefined);
session = '2\nmalicious';
assert.equal(result({}, daemon), undefined);
console.log('Polkit scope and active local desktop fallback passed.');
