// Developer-only Linux x86_64 portable recipe. No install, activation or publish.
//
// Archive: one top-level Precept/ directory inside a .tar.gz
//   Precept/bin/                    target-specific product executables (0755)
//   Precept/lib/systemd/user/       preceptd.service user unit (0644)
//   Precept/share/                  desktop entry, icon and AppStream metainfo (GNU Desktop only)
//   Precept/runtime/manifest.json   provenance, ELF facts, declared runtime packages, file hashes
//   Precept/notices/                NOTICE.txt, dependency ledger, license texts
//   Precept/README.txt, Precept/LICENSE.txt (Apache-2.0)
// OS-owned libraries (glibc, loader, GTK, Mesa, fonts, D-Bus) are never
// bundled: they are declared user-distro runtime dependencies.
import fs from 'node:fs';
import path from 'node:path';
import os from 'node:os';
import { spawnSync } from 'node:child_process';
import { fileURLToPath } from 'node:url';
import { apacheLicenseSha256, builderPathScan, cargoEnvironment, digest, freshDirectory, inventory, normalClosure,
  pin, PolicyError, regular, removeOwnedProduct, verifyInventory } from './windows-package.mjs';
import { ElfError, elfInfo, minimumVersions } from './elf.mjs';
import { noticeLedger, NoticeError } from './notices.mjs';

export const binaries = ['preceptd', 'precept', 'precept-mcp', 'precept-hook', 'precept-bridge', 'precept-desktop'];
export const target = 'x86_64-unknown-linux-musl';
export const gnuTarget = 'x86_64-unknown-linux-gnu';
const need = (ok, message) => { if (!ok) throw new PolicyError(message); };
export const binariesForTarget = targetPlatform => binaries.filter(binary => targetPlatform !== target || binary !== 'precept-desktop');
export function packageManagerFor(osRelease) {
  const ids = `${osRelease.ID ?? ''} ${osRelease.ID_LIKE ?? ''}`.split(/\s+/);
  if (ids.includes('arch')) return 'pacman';
  if (ids.includes('debian') || ids.includes('ubuntu')) return 'dpkg';
  throw new PolicyError('Unsupported GNU package ownership database');
}
export const removable = /^Precept\/(bin\/(preceptd|precept|precept-(mcp|hook|bridge|desktop))|lib\/systemd\/user\/preceptd\.service|share\/(applications\/org\.precept\.operator\.desktop|icons\/hicolor\/256x256\/apps\/org\.precept\.operator\.png|metainfo\/org\.precept\.operator\.metainfo\.xml)|runtime\/manifest\.json|notices\/(NOTICE\.txt|dependency-notices\.json|[a-f0-9]{64}\.txt)|README\.txt|LICENSE\.txt)$/;
export const linuxDirectories = [
  'Precept/bin',
  'Precept/lib/systemd/user',
  'Precept/lib/systemd',
  'Precept/lib',
  'Precept/share/applications',
  'Precept/share/icons/hicolor/256x256/apps',
  'Precept/share/icons/hicolor/256x256',
  'Precept/share/icons/hicolor',
  'Precept/share/icons',
  'Precept/share/metainfo',
  'Precept/share',
  'Precept/runtime',
  'Precept/notices',
  'Precept',
];

export function extractIcoPng256(icoBytes) {
  need(Buffer.isBuffer(icoBytes) && icoBytes.length >= 22, 'Invalid ICO header');
  need(icoBytes.readUInt16LE(0) === 0 && icoBytes.readUInt16LE(2) === 1, 'Expected ICO image');
  const count = icoBytes.readUInt16LE(4);
  need(count > 0 && 6 + count * 16 <= icoBytes.length, 'Truncated ICO directory');
  for (let i = 0; i < count; i++) {
    const at = 6 + i * 16;
    const width = icoBytes[at];
    const height = icoBytes[at + 1];
    if (width !== 0 || height !== 0) continue;
    const size = icoBytes.readUInt32LE(at + 8);
    const offset = icoBytes.readUInt32LE(at + 12);
    need(size >= 24 && offset + size <= icoBytes.length, 'Truncated 256x256 ICO entry');
    const png = icoBytes.subarray(offset, offset + size);
    const sig = Buffer.from([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a]);
    need(png.subarray(0, 8).equals(sig) && png.subarray(12, 16).toString('ascii') === 'IHDR', 'Expected PNG entry in ICO');
    need(png.readUInt32BE(16) === 256 && png.readUInt32BE(20) === 256, 'Expected 256x256 PNG');
    return Buffer.from(png);
  }
  throw new PolicyError('Missing 256x256 PNG entry in ICO');
}

export function desktopEntry({ exec = 'precept-desktop' } = {}) {
  need(typeof exec === 'string' && exec.length > 0 && !/[\r\n\0]/.test(exec), 'Invalid Exec');
  return [
    '[Desktop Entry]',
    'Type=Application',
    'Name=Precept',
    'Comment=Local-first context and policy layer for coding agents',
    `Exec=${exec}`,
    'Icon=org.precept.operator',
    'Terminal=false',
    'Categories=Development;Utility;',
    'StartupWMClass=org.precept.operator',
    '',
  ].join('\n');
}

function escapeXml(value) {
  return String(value)
    .replaceAll('&', '&amp;')
    .replaceAll('<', '&lt;')
    .replaceAll('>', '&gt;')
    .replaceAll('"', '&quot;');
}

export function metainfoXml({ version, date }) {
  need(/^\d+\.\d+\.\d+$/.test(version ?? ''), 'Invalid metainfo version');
  need(/^\d{4}-\d{2}-\d{2}$/.test(date ?? ''), 'Invalid metainfo date');
  const v = escapeXml(version);
  const d = escapeXml(date);
  return [
    '<?xml version="1.0" encoding="UTF-8"?>',
    '<component type="desktop-application">',
    '  <id>org.precept.operator</id>',
    '  <metadata_license>CC0-1.0</metadata_license>',
    '  <project_license>Apache-2.0</project_license>',
    '  <name>Precept</name>',
    '  <summary>Local-first context and policy layer for coding agents</summary>',
    '  <developer id="org.precept">',
    '    <name>Precept</name>',
    '  </developer>',
    '  <description>',
    '    <p>Precept combines current repository rules, confirmed personal preferences and agents&apos; work sessions while keeping facts, claims and verification distinct.</p>',
    '  </description>',
    '  <launchable type="desktop-id">org.precept.operator.desktop</launchable>',
    '  <url type="homepage">https://github.com/ybakiame/precept</url>',
    '  <categories>',
    '    <category>Development</category>',
    '    <category>Utility</category>',
    '  </categories>',
    '  <content_rating type="oars-1.1"/>',
    '  <releases>',
    `    <release version="${v}" date="${d}"/>`,
    '  </releases>',
    '</component>',
    '',
  ].join('\n');
}

/// Static musl binaries are self-contained. Dynamic builds still use the system
/// loader and declare their libraries, but never an RPATH/RUNPATH.
export function checkElf(name, info) {
  need(info.rpath.length === 0, `${name}: RPATH/RUNPATH refused`);
  need(info.needed.length === 0 || info.interpreter === '/lib64/ld-linux-x86-64.so.2', `${name}: unexpected ELF interpreter`);
  need(info.needed.length === 0 || info.needed.includes('libc.so.6'), `${name}: unsupported C library`);
  return info;
}

/// `tar -tvz` listing lines: only Precept/ paths, no traversal, absolute paths, links or
/// devices; executables 0755 under Precept/bin, everything else 0644 files / 0755 dirs.
export function checkTarListing(lines) {
  const entries = [];
  for (const line of lines.filter(Boolean)) {
    const m = /^([-d])([rwx-]{9})\s+\S+\s+\d+\s+\S+\s+\S+\s+(\S+)$/.exec(line);
    need(m, 'Unexpected archive entry type or listing');
    const [, kind, perms, name] = m;
    need(/^Precept(\/[A-Za-z0-9][A-Za-z0-9._-]*)*\/?$/.test(name) && !name.split('/').includes('..'), 'Unsafe archive path');
    const file = name.replace(/\/$/, '');
    const expected = kind === 'd' || file.startsWith('Precept/bin/') ? 'rwxr-xr-x' : 'rw-r--r--';
    need(perms === expected, `Unexpected mode for ${file}`);
    entries.push({ file, directory: kind === 'd' });
  }
  return entries;
}

function run(program, args, options = {}) {
  const r = spawnSync(program, args, { encoding: 'utf8', maxBuffer: 256 * 1024 * 1024, ...options });
  need(!r.error && r.status === 0, `Developer command failed: ${path.basename(program)} status=${r.status}`);
  return r.stdout.trim();
}
function cargoHome() { return process.env.CARGO_HOME || path.join(os.homedir(), '.cargo'); }

export function libraryResolutions(output) {
  const resolved = {};
  for (const line of output.split('\n')) {
    // "libX.so.N => /path (0x..)", or the loader itself as "/lib64/ld-linux-x86-64.so.2 (0x..)".
    const arrow = /^\s*(\S+) => (\/\S+) \(0x/.exec(line);
    const bare = /^\s*(\/\S+) \(0x/.exec(line);
    if (arrow) resolved[path.basename(arrow[1])] = arrow[2];
    else if (bare) resolved[path.basename(bare[1])] = bare[1];
  }
  return resolved;
}

/// Direct DT_NEEDED name -> resolved path on the builder (ldd) -> owning package.
function packagesFor(file, needed, manager) {
  if (needed.length === 0) return [];
  const resolved = libraryResolutions(run('ldd', [file]));
  return needed.map(lib => {
    const where = resolved[lib];
    need(where, `${lib} not resolvable on the builder`);
    const real = fs.realpathSync(where);
    const candidates = [real, where];
    if (manager === 'dpkg' && where.startsWith('/usr/lib/')) {
      candidates.push(where.slice(4));
    }
    const owner = candidates.map(p => {
      if (manager === 'pacman') {
        const result = spawnSync('pacman', ['-Qo', p], { encoding: 'utf8' });
        return result.status === 0 ? / is owned by (\S+) \S+$/.exec(result.stdout.trim())?.[1] : null;
      }
      const result = spawnSync('dpkg', ['-S', p], { encoding: 'utf8' });
      return result.status === 0 ? result.stdout.split(':')[0].trim() : null;
    }).find(Boolean);
    need(owner, `${lib}: no owning package`);
    return { library: lib, package: owner };
  });
}
function packageVersion(manager, name) {
  if (manager === 'pacman') return run('pacman', ['-Q', name]).split(/\s+/)[1];
  return run('dpkg-query', ['-W', '-f=${Version}', name]);
}

export function build(repo, parent, name, cargoProgram, targetPlatform = target) {
  need([target, gnuTarget].includes(targetPlatform), 'Unsupported Linux target');
  const resolvedTarget = targetPlatform;
  const shippingBinaries = binariesForTarget(resolvedTarget);
  need(process.platform === 'linux' && process.arch === 'x64', 'Native Linux x86_64 builder required');
  need(!run('git', ['status', '--porcelain', '--untracked-files=all'], { cwd: repo }), 'Clean committed source required');
  const sha = run('git', ['rev-parse', 'HEAD'], { cwd: repo }), tree = run('git', ['rev-parse', 'HEAD^{tree}'], { cwd: repo });
  const commitTime = run('git', ['show', '-s', '--format=%ct', 'HEAD'], { cwd: repo });
  const commitDate = run('git', ['show', '-s', '--format=%cs', 'HEAD'], { cwd: repo });
  const license = fs.readFileSync(path.join(repo, 'LICENSE'));
  need(digest(license) === apacheLicenseSha256, 'LICENSE is not the verbatim Apache-2.0 text');
  const notice = fs.readFileSync(path.join(repo, 'NOTICE'));
  need(fs.readFileSync(path.join(repo, 'apps/ui/Cargo.toml'), 'utf8').includes(pin), 'NSH pin mismatch');
  const report = freshDirectory(parent, name);
  fs.chmodSync(report, 0o700);
  const packageRoot = freshDirectory(report, 'package');
  const precept = freshDirectory(packageRoot, 'Precept');
  const bin = freshDirectory(precept, 'bin'), runtime = freshDirectory(precept, 'runtime'), notices = freshDirectory(precept, 'notices');
  const targetDir = path.join(report, 'build-target');
  const rustupHome = process.env.RUSTUP_HOME || path.join(os.homedir(), '.rustup');
  const remaps = [[repo, '/precept/source'], [cargoHome(), '/cargo'], [rustupHome, '/rustup'], [report, '/precept/build']];
  const env = cargoEnvironment(process.env, remaps.map(([from, to]) => `--remap-path-prefix=${from}=${to}`));
  const osRelease = Object.fromEntries(fs.readFileSync('/etc/os-release', 'utf8').split('\n')
    .map(l => l.split('=')).filter(p => p.length === 2).map(([k, v]) => [k, v.replace(/^"|"$/g, '')]));
  const packageManager = resolvedTarget === gnuTarget ? packageManagerFor(osRelease) : null;
  const version = fs.readFileSync(path.join(repo, 'Cargo.toml'), 'utf8')
    .match(/\[workspace\.package\][\s\S]*?version = "([^"]+)"/)?.[1];
  need(version, 'Product version missing');
  const layout = resolvedTarget === gnuTarget ? 'Precept/{bin,lib,share,runtime,notices}' : 'Precept/{bin,lib,runtime,notices}';
  const manifest = { format: 1, platform: 'linux', layout, version, prototype: false, public_distribution: true,
    source_sha: sha, source_tree: tree, target: resolvedTarget, profile: 'release', nsh_revision: pin, license: 'Apache-2.0',
    builder: { distribution: `${osRelease.NAME} ${osRelease.VERSION}`, kernel: os.release(), node: process.version,
      glibc: run('ldd', ['--version']).split('\n')[0], cargo: run(cargoProgram, ['--version'], { env }),
      rustc: run('rustc', ['-Vv'], { env }) },
    rustflags: ['checkout', 'cargo-home', 'rustup-home', 'build-output'].map((k, i) => `--remap-path-prefix=<${k}>=${remaps[i][1]}`),
    locks: {}, build_commands: [], binaries: [], runtime: {}, files: [],
    limitations: ['Unsigned; no reproducible-binary claim',
      `Built on ${osRelease.NAME}; runtime dependencies come from this builder; no cross-distro claim`,
      'Third-party notices reviewed against a permissive-license policy; the ledger is not a linker-derived SBOM'] };
  for (const file of ['Cargo.lock', 'apps/Cargo.lock']) manifest.locks[file] = digest(fs.readFileSync(path.join(repo, file)));
  const workspaces = [
    ['core', 'Cargo.toml', ['preceptd', 'precept', 'precept-mcp'], []],
    ['operator', 'apps/Cargo.toml',
      resolvedTarget === gnuTarget ? ['precept-ui', 'precept-ui-client'] : ['precept-ui-client'],
      resolvedTarget === gnuTarget ? ['--features', 'precept-ui/native'] : []]];
  for (const [label, manifestFile, packages, features] of workspaces) {
    const args = ['build', '--manifest-path', manifestFile, '--release', '--locked', '--target', resolvedTarget,
      '--target-dir', targetDir, '--message-format=json', ...packages.flatMap(p => ['-p', p]), '--bins', ...features];
    manifest.build_commands.push({ workspace: label, args: args.map(a => a === targetDir ? '<owned-build-target>' : a) });
    const r = spawnSync(cargoProgram, args, { cwd: repo, env, encoding: 'utf8', maxBuffer: 256 * 1024 * 1024 });
    fs.writeFileSync(path.join(report, `${label}-build.log`), (r.stdout ?? '') + (r.stderr ?? ''), { flag: 'wx' });
    need(!r.error && r.status === 0, `Cargo build failed (${label}); inspect the private build log`);
    for (const artifact of r.stdout.split('\n').filter(Boolean).map(l => JSON.parse(l))
      .filter(i => i.reason === 'compiler-artifact' && i.executable && i.target.kind.includes('bin'))) {
      const file = path.basename(artifact.executable);
      if (!shippingBinaries.includes(file)) continue;
      need(path.resolve(artifact.executable).startsWith(path.resolve(targetDir) + path.sep), 'Unexpected Cargo output location');
      const bytes = fs.readFileSync(artifact.executable);
      const leaked = builderPathScan(bytes, { checkout: repo, user_home: os.homedir(), cargo_home: cargoHome(), build_output: report });
      need(!Object.values(leaked).some(Boolean), `Builder path bytes in ${file}`);
      const out = path.join(bin, file);
      fs.writeFileSync(out, bytes, { flag: 'wx', mode: 0o755 });
      fs.chmodSync(out, 0o755);
      regular(out);
      const elf = checkElf(file, elfInfo(bytes));
      manifest.binaries.push({ file: `bin/${file}`, sha256: digest(bytes), size: bytes.length, interpreter: elf.interpreter,
        needed: elf.needed, versions: minimumVersions([elf]), packages: packagesFor(out, elf.needed, packageManager), builder_path_bytes: false });
    }
  }
  need(JSON.stringify(manifest.binaries.map(b => path.basename(b.file)).sort()) === JSON.stringify([...shippingBinaries].sort()), 'Shipping binary set mismatch');
  // Declared runtime dependency: owning packages of direct DT_NEEDED libraries.
  const byPackage = {};
  for (const b of manifest.binaries) for (const p of b.packages) (byPackage[p.package] ??= new Set()).add(b.file);
  manifest.runtime = {
    minimum_symbol_versions: minimumVersions(manifest.binaries.map(b => ({ versions: Object.fromEntries(Object.entries(b.versions).map(([k, v]) => [k, [v]])) }))),
    packages: Object.keys(byPackage).sort().map(name => ({ name, builder_version: packageVersion(packageManager, name), needed_by: [...byPackage[name]].sort() })),
    note: 'Direct DT_NEEDED owners on the builder. Dynamic GTK/GIO modules, fonts and GPU/display integration are observed separately at runtime.'
  };
  // Notices: reviewed ledger for the shipped packages' normal-dependency closure.
  const noticeEntries = [];
  for (const [label, manifestFile, packages, features] of workspaces) {
    const metadata = JSON.parse(run(cargoProgram, ['metadata', '--format-version', '1', '--locked', '--filter-platform', resolvedTarget,
      '--manifest-path', manifestFile, ...features], { cwd: repo, env }));
    const closure = normalClosure(metadata, packages);
    for (const [linkage, list] of [['linked', closure.linked], ['compile-time-proc-macro', closure.compileTime]])
      for (const pkg of list) noticeEntries.push({ workspace: label, linkage, pkg });
  }
  const ledger = noticeLedger(noticeEntries, notices, repo, (file, bytes) => fs.writeFileSync(file, bytes, { flag: 'wx', mode: 0o644 }));
  fs.writeFileSync(path.join(notices, 'dependency-notices.json'), JSON.stringify(ledger, null, 2) + '\n', { flag: 'wx', mode: 0o644 });
  fs.writeFileSync(path.join(notices, 'NOTICE.txt'), notice, { flag: 'wx', mode: 0o644 });
  const packageLine = manifest.runtime.packages.map(p => p.name).join(' ');
  const policy = resolvedTarget === gnuTarget ? 'daemon, CLI and GTK4 Desktop' : 'static musl daemon, CLI and MCP tools';
  const guiLayout = resolvedTarget === gnuTarget
    ? '  bin/precept-desktop native Desktop (GTK4)\n  share/              desktop entry, 256x256 icon and AppStream metainfo\n'
    : '';
  const installCommand = packageManager === 'pacman' ? 'sudo pacman -S' : 'sudo apt-get install';
  const requirements = resolvedTarget === gnuTarget
    ? `Runtime dependencies (not included): glibc plus these ${osRelease.NAME} packages:\n  ${installCommand} ${packageLine}`
    : 'Runtime dependencies: an x86_64 Linux kernel. No additional distribution packages are required.';
  const guiDetails = resolvedTarget === gnuTarget
    ? [
        '  ./bin/precept-desktop --runtime-dir <state>/runtime --endpoint <state>/runtime/control.sock --operator',
        '',
        'Launcher integration (for portable Desktop installation in ~/.local/opt/Precept):',
        '  mkdir -p ~/.local/bin ~/.local/share/applications ~/.local/share/icons/hicolor/256x256/apps',
        '  ln -sf ~/.local/opt/Precept/bin/precept-desktop ~/.local/bin/precept-desktop',
        '  ln -sf ~/.local/opt/Precept/bin/precept ~/.local/bin/precept',
        '  cp share/applications/org.precept.operator.desktop ~/.local/share/applications/',
        '  cp share/icons/hicolor/256x256/apps/org.precept.operator.png ~/.local/share/icons/hicolor/256x256/apps/',
        '',
      ].join('\n')
    : '';
  const readme = fs.readFileSync(path.join(repo, 'tools/portable/README-linux.txt'), 'utf8')
    .replace('{{PACKAGE_POLICY}}', policy)
    .replace('{{GUI_LAYOUT}}', guiLayout)
    .replace('{{RUNTIME_REQUIREMENTS}}', requirements)
    .replace('{{GUI_DETAILS}}', guiDetails);
  fs.writeFileSync(path.join(precept, 'README.txt'), readme, { flag: 'wx', mode: 0o644 });
  fs.writeFileSync(path.join(precept, 'LICENSE.txt'), license, { flag: 'wx', mode: 0o644 });
  const unitDir = path.join(precept, 'lib', 'systemd', 'user');
  fs.mkdirSync(unitDir, { recursive: true, mode: 0o755 });
  fs.copyFileSync(path.join(repo, 'tools/dogfood/preceptd.service'), path.join(unitDir, 'preceptd.service'));
  fs.chmodSync(path.join(unitDir, 'preceptd.service'), 0o644);
  if (resolvedTarget === gnuTarget) {
    const appsDir = path.join(precept, 'share', 'applications');
    const iconsDir = path.join(precept, 'share', 'icons', 'hicolor', '256x256', 'apps');
    const metaDir = path.join(precept, 'share', 'metainfo');
    for (const dir of [appsDir, iconsDir, metaDir]) {
      fs.mkdirSync(dir, { recursive: true, mode: 0o755 });
    }
    fs.writeFileSync(path.join(appsDir, 'org.precept.operator.desktop'), desktopEntry({ exec: 'precept-desktop' }), { flag: 'wx', mode: 0o644 });
    const iconPng = extractIcoPng256(fs.readFileSync(path.join(repo, 'apps/ui/assets/precept.ico')));
    fs.writeFileSync(path.join(iconsDir, 'org.precept.operator.png'), iconPng, { flag: 'wx', mode: 0o644 });
    fs.writeFileSync(path.join(metaDir, 'org.precept.operator.metainfo.xml'), metainfoXml({ version, date: commitDate }), { flag: 'wx', mode: 0o644 });
  }
  manifest.notices = { linked_packages: ledger.packages.filter(p => p.linkage === 'linked').length,
    compile_time_packages: ledger.packages.filter(p => p.linkage !== 'linked').length, ...ledger.summary };
  manifest.files = inventory(precept);
  fs.writeFileSync(path.join(runtime, 'manifest.json'), JSON.stringify(manifest, null, 2) + '\n', { flag: 'wx', mode: 0o644 });
  const textArtifacts = ['runtime/manifest.json', 'notices/dependency-notices.json', 'notices/NOTICE.txt', 'README.txt', 'LICENSE.txt'];
  if (resolvedTarget === gnuTarget) {
    textArtifacts.push('share/applications/org.precept.operator.desktop', 'share/metainfo/org.precept.operator.metainfo.xml');
  }
  for (const file of textArtifacts) {
    const scan = builderPathScan(fs.readFileSync(path.join(precept, file)), { checkout: repo, user_home: os.homedir(), report });
    need(!Object.values(scan).some(Boolean), 'Private build path in archive metadata');
  }
  const chmodDirs = ['bin', 'lib', 'lib/systemd', 'lib/systemd/user', 'runtime', 'notices'];
  if (resolvedTarget === gnuTarget) {
    chmodDirs.push(
      'share',
      'share/applications',
      'share/icons',
      'share/icons/hicolor',
      'share/icons/hicolor/256x256',
      'share/icons/hicolor/256x256/apps',
      'share/metainfo',
    );
  }
  fs.chmodSync(precept, 0o755);
  for (const rel of chmodDirs) fs.chmodSync(path.join(precept, rel), 0o755);
  need(run('git', ['rev-parse', 'HEAD'], { cwd: repo }) === sha && !run('git', ['status', '--porcelain'], { cwd: repo }), 'Source changed during build');
  // tar.gz: sorted names, numeric root owner, commit time, no links (verified below).
  const archive = path.join(
    report,
    resolvedTarget === gnuTarget ? `precept-${version}-linux-x86_64.tar.gz` : `precept-${version}-linux-x86_64-musl.tar.gz`,
  );
  run('tar', ['--sort=name', '--owner=0', '--group=0', '--numeric-owner', `--mtime=@${commitTime}`,
    '-C', packageRoot, '-czf', archive, 'Precept']);
  const entries = checkTarListing(run('tar', ['-tvzf', archive, '--numeric-owner']).split('\n'));
  const extracted = path.join(report, 'extracted');
  need(!fs.existsSync(extracted), 'Extraction collision refused');
  fs.mkdirSync(extracted, { mode: 0o700 });
  run('tar', ['-xzf', archive, '-C', extracted, '--no-same-owner']);
  const files = inventory(packageRoot);
  verifyInventory(extracted, files);
  for (const b of shippingBinaries) need((fs.statSync(path.join(extracted, 'Precept/bin', b)).mode & 0o777) === 0o755, `${b} not executable after extraction`);
  fs.writeFileSync(path.join(report, 'archive-inventory.json'), JSON.stringify(files, null, 2) + '\n', { flag: 'wx' });
  const result = { archive: path.basename(archive), archive_sha256: digest(fs.readFileSync(archive)),
    archive_bytes: fs.statSync(archive).size, archive_entries: entries.length, extract_inventory: 'PASS', source_sha: sha };
  fs.writeFileSync(path.join(report, 'package-result.json'), JSON.stringify(result, null, 2) + '\n', { flag: 'wx' });
  return result;
}

if (process.argv[1] && path.resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  try {
    if (process.argv[2] === '--verify' || process.argv[2] === '--remove-owned-product') {
      need(process.argv.length === 5, 'Inventory command arguments required');
      const files = JSON.parse(fs.readFileSync(process.argv[4], 'utf8'));
      if (process.argv[2] === '--verify') { verifyInventory(process.argv[3], files); console.log('PASS: extracted inventory matches'); }
      else console.log(JSON.stringify({ result: 'PASS', ...removeOwnedProduct(process.argv[3], files, removable, binaries, linuxDirectories) }));
      process.exit(0);
    }
    need([6, 7].includes(process.argv.length), 'Usage: node linux-package.mjs REPO EXISTING_PARENT NEW_NAME CARGO [TARGET]');
    console.log(JSON.stringify(build(...process.argv.slice(2))));
  } catch (error) {
    const detail = error instanceof PolicyError || error instanceof ElfError || error instanceof NoticeError ? error.message : (error.code ?? error.name);
    console.error(`PACKAGING_REFUSED: ${detail}; no install, cleanup or source fallback performed`);
    process.exitCode = 1;
  }
}
