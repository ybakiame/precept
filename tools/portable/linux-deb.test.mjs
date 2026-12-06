import test from 'node:test';
import assert from 'node:assert/strict';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { spawnSync } from 'node:child_process';
import { binaries } from './linux-package.mjs';
import { buildDeb, debControl, debDepends, stageDebTree } from './linux-deb.mjs';

test('debDepends extracts sorted Debian package names and rejects unsafe entries', () => {
  const deps = debDepends({
    runtime: {
      packages: [
        { name: 'libgtk-4-1' },
        { name: 'libc6' },
        { name: 'libgtk-4-1' },
        { name: 'libwayland-client0' },
      ],
    },
  });
  assert.deepEqual(deps, ['libc6', 'libgtk-4-1', 'libwayland-client0']);
  assert.throws(() => debDepends({ runtime: { packages: [] } }));
  assert.throws(() => debDepends({ runtime: { packages: [{ name: 'bad pkg!' }] } }));
});

test('debControl formats valid Debian control metadata', () => {
  const control = debControl({
    version: '0.7.0',
    arch: 'amd64',
    installedSizeKib: 12345,
    depends: ['libc6', 'libgtk-4-1'],
  });
  assert.ok(control.includes('Package: precept\n'));
  assert.ok(control.includes('Version: 0.7.0\n'));
  assert.ok(control.includes('Architecture: amd64\n'));
  assert.ok(control.includes('Depends: libc6, libgtk-4-1\n'));
  assert.ok(control.includes('Installed-Size: 12345\n'));
  assert.throws(() => debControl({ version: '0.7', installedSizeKib: 1, depends: ['libc6'] }));
});

test('stageDebTree lays out system paths, md5sums and zero maintainer scripts', t => {
  const attempt = fs.mkdtempSync(path.join(os.tmpdir(), 'precept-deb-stage-'));
  t.after(() => fs.rmSync(attempt, { recursive: true, force: true }));
  const precept = path.join(attempt, 'package', 'Precept');
  for (const d of [
    'bin',
    'lib/systemd/user',
    'share/applications',
    'share/icons/hicolor/256x256/apps',
    'share/metainfo',
    'runtime',
    'notices',
  ]) {
    fs.mkdirSync(path.join(precept, d), { recursive: true });
  }
  for (const bin of binaries) {
    fs.writeFileSync(path.join(precept, 'bin', bin), `bin-${bin}`, { mode: 0o755 });
  }
  fs.writeFileSync(path.join(precept, 'lib/systemd/user/preceptd.service'), '[Unit]\n');
  fs.writeFileSync(path.join(precept, 'share/applications/org.precept.operator.desktop'), '[Desktop Entry]\n');
  fs.writeFileSync(path.join(precept, 'share/icons/hicolor/256x256/apps/org.precept.operator.png'), 'png');
  fs.writeFileSync(path.join(precept, 'share/metainfo/org.precept.operator.metainfo.xml'), '<component/>\n');
  fs.writeFileSync(path.join(precept, 'README.txt'), 'readme\n');
  fs.writeFileSync(path.join(precept, 'LICENSE.txt'), 'license\n');
  fs.writeFileSync(path.join(precept, 'notices/NOTICE.txt'), 'notice\n');
  fs.writeFileSync(path.join(precept, 'notices/dependency-notices.json'), '{}\n');
  fs.writeFileSync(path.join(precept, 'notices', `${'a'.repeat(64)}.txt`), 'dep-license\n');
  fs.writeFileSync(
    path.join(precept, 'runtime/manifest.json'),
    JSON.stringify({
      version: '0.7.0',
      target: 'x86_64-unknown-linux-gnu',
      runtime: { packages: [{ name: 'libc6' }, { name: 'libgtk-4-1' }] },
    }),
  );

  const stage = path.join(attempt, 'stage');
  const summary = stageDebTree(precept, stage, { version: '0.7.0', depends: ['libc6', 'libgtk-4-1'] });
  assert.ok(summary.files >= 13);

  for (const bin of binaries) {
    const mode = fs.statSync(path.join(stage, 'usr/bin', bin)).mode & 0o777;
    assert.equal(mode, 0o755, `usr/bin/${bin} executable`);
  }
  const desktop = fs.readFileSync(path.join(stage, 'usr/share/applications/org.precept.operator.desktop'), 'utf8');
  assert.ok(desktop.includes('Exec=/usr/bin/precept-desktop'));
  assert.ok(fs.existsSync(path.join(stage, 'usr/lib/systemd/user/preceptd.service')));
  assert.ok(fs.existsSync(path.join(stage, 'usr/share/doc/precept/copyright')));
  assert.deepEqual(fs.readdirSync(path.join(stage, 'DEBIAN')).sort(), ['control', 'md5sums']);

  const md5sums = fs.readFileSync(path.join(stage, 'DEBIAN/md5sums'), 'utf8');
  assert.ok(md5sums.includes('usr/bin/precept-desktop\n'));
  assert.ok(!md5sums.includes('DEBIAN/'));

  const hasDpkgDeb = spawnSync('dpkg-deb', ['--version'], { encoding: 'utf8' }).status === 0;
  if (hasDpkgDeb) {
    const out = path.join(attempt, 'out');
    const result = buildDeb(attempt, out);
    assert.equal(result.package, 'precept_0.7.0_amd64.deb');
    assert.ok(fs.existsSync(path.join(out, result.package)));
  }
});
