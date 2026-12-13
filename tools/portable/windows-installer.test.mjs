import test from 'node:test';
import assert from 'node:assert/strict';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { execFileSync } from 'node:child_process';
import { fileURLToPath } from 'node:url';
import {
  generateInstallerScript,
  innoScript,
  nshNotificationClassKey,
  nshNotificationRegistryKeys,
} from './windows-installer.mjs';

test('NSH notification CLSID key matches the 128-bit FNV-1a UUID layout', () => {
  const classKey = nshNotificationClassKey('com.example.hopper');
  assert.equal(classKey.length, 38);
  assert.ok(classKey.startsWith('{') && classKey.endsWith('}'));
  assert.equal(classKey[15], '4');
  assert.ok(['8', '9', 'A', 'B'].includes(classKey[20]));
  assert.equal(classKey, nshNotificationClassKey('com.example.hopper'));
  assert.notEqual(classKey, nshNotificationClassKey('com.example.other'));

  const keys = nshNotificationRegistryKeys('org.precept.operator');
  assert.equal(keys[0], 'Software\\Classes\\AppUserModelId\\org.precept.operator');
  assert.ok(keys[1].startsWith('Software\\Classes\\CLSID\\{'));
  assert.equal(keys[1].length, 'Software\\Classes\\CLSID\\'.length + 38);
});

test('generated Inno Setup script enforces per-user install, managed cleanup and state retention', () => {
  const script = innoScript({
    version: '0.7.0',
    appId: 'org.precept.operator',
    sourceDir: 'C:\\build\\package\\Precept',
    iconFile: 'C:\\repo\\apps\\ui\\assets\\precept.ico',
    setupBaseName: 'precept-0.7.0-windows-x86_64-setup',
    vcMinVersion: '14.42.34433',
  });

  assert.ok(script.includes('AppId=org.precept.operator'));
  assert.ok(script.includes('DefaultDirName={autopf}\\Precept'));
  assert.ok(script.includes('PrivilegesRequired=lowest'));
  assert.ok(script.includes('CloseApplications=yes'));
  assert.ok(!script.includes('CloseApplications=force'));
  assert.ok(script.includes('ChangesEnvironment=yes'));
  assert.ok(script.includes('Name: "addtopath"'));
  assert.ok(script.includes('Name: "desktopicon"'));
  assert.ok(script.includes('AppUserModelID: "org.precept.operator"'));
  assert.ok(script.includes('[InstallDelete]'));
  assert.ok(script.includes('[UninstallDelete]'));
  assert.ok(script.includes('Type: dirifempty; Name: "{app}\\bin"'));
  assert.ok(script.includes('Type: dirifempty; Name: "{app}"'));
  assert.ok(!/filesandordirs/.test(script));
  assert.ok(!/DelTree\([^)]*precept/i.test(script));
  assert.ok(script.includes('HasVcRedistX64(14, 42, 34433)'));
  assert.ok(script.includes('AddDirToUserPath'));
  assert.ok(script.includes('RemoveDirFromUserPath'));
  assert.ok(script.includes('Software\\Classes\\AppUserModelId\\org.precept.operator'));
  assert.ok(script.includes(`Software\\Classes\\CLSID\\${nshNotificationClassKey('org.precept.operator')}`));
});

test('upgrade checks the exact native daemon before managed file replacement', () => {
  const script = innoScript({
    version: '0.8.0',
    sourceDir: 'C:\\build\\Precept',
    iconFile: 'C:\\repo\\precept.ico',
    setupBaseName: 'setup',
  });
  const prepare = script.slice(script.indexOf('function PrepareToInstall('));
  assert.match(prepare, /Target := ExpandConstant\('\{app\}\\bin\\preceptd\.exe'\)/);
  assert.match(prepare, /if not FileExists\(Target\) then Exit;\s+if DaemonReplaceable\(Target\) then Exit;/);
  assert.match(prepare, /if not RequestDaemonStop\(Target\) then begin\s+Result := '[^']+';\s+Exit;\s+end;\s+if not DaemonReplaceable\(Target\)/);

  const stop = script.slice(script.indexOf('function RequestDaemonStop('), script.indexOf('function PrepareToInstall('));
  const checks = [
    'if Pid = 0 then Continue',
    'SetupOpenProcess($101000, False, Pid)',
    'if not SetupImage(Process, 0, Image, Size) then Continue',
    'if Copy(Image, 1, Size) <> Target then Continue',
    'if not SetupAttach(Pid) then Exit',
    'if SetupConsoleMembers(First, 1) <> 2 then Exit',
    'if SetupWait(Process, 0) <> 258 then Exit',
    'if not SetupBreak(1, Pid) then Exit',
    'finally\n        SetupDetach()',
    'Result := SetupWait(Process, 10000) = 0',
    'finally\n      SetupClose(Process)',
  ];
  let cursor = 0;
  for (const check of checks) {
    const found = stop.indexOf(check, cursor);
    assert.ok(found >= cursor, check);
    cursor = found + check.length;
  }
  assert.doesNotMatch(script, /TerminateProcess|taskkill|SetupBreak\(1, 0\)|wsl\.exe/i);
});

test('innoScript rejects invalid versions, output names and unsafe paths', () => {
  const base = {
    version: '0.7.0',
    sourceDir: 'C:\\build\\Precept',
    iconFile: 'C:\\repo\\precept.ico',
    setupBaseName: 'precept-0.7.0-windows-x86_64-setup',
  };
  assert.throws(() => innoScript({ ...base, version: '0.7' }));
  assert.throws(() => innoScript({ ...base, setupBaseName: '../evil' }));
  assert.throws(() => innoScript({ ...base, sourceDir: 'C:\\bad\npath' }));
  assert.throws(() => innoScript({ ...base, vcMinVersion: 'bad' }));
});

test('generateInstallerScript reads manifest and writes precept.iss for a synthetic attempt', t => {
  const repo = fileURLToPath(new URL('../..', import.meta.url));
  const version = JSON.parse(
    fs.readFileSync(path.join(repo, 'apps/ui/nsh.json'), 'utf8'),
  ).version;
  const attempt = fs.mkdtempSync(path.join(os.tmpdir(), 'precept-win-installer-'));
  t.after(() => fs.rmSync(attempt, { recursive: true, force: true }));
  const runtimeDir = path.join(attempt, 'package', 'Precept', 'runtime');
  fs.mkdirSync(runtimeDir, { recursive: true });
  fs.writeFileSync(
    path.join(runtimeDir, 'manifest.json'),
    JSON.stringify({
      version,
      source_sha: 'a'.repeat(40),
      prerequisites: [{ minimum_version: '14.40.33810' }],
    }),
  );

  const result = generateInstallerScript(repo, attempt, version);
  assert.equal(result.setup_base_name, `precept-${version}-windows-x86_64-setup`);
  assert.equal(result.vc_min_version, '14.40.33810');
  assert.ok(fs.existsSync(result.iss));
  const iss = fs.readFileSync(result.iss, 'utf8');
  assert.ok(iss.includes(`OutputBaseFilename=precept-${version}-windows-x86_64-setup`));
  assert.ok(iss.includes('HasVcRedistX64(14, 40, 33810)'));

  // CLI mode matches library output.
  const cli = execFileSync(
    process.execPath,
    [fileURLToPath(new URL('./windows-installer.mjs', import.meta.url)), repo, attempt, version],
    { encoding: 'utf8' },
  );
  assert.equal(JSON.parse(cli).setup_base_name, result.setup_base_name);
});
