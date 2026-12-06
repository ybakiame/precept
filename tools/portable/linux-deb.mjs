// Builds a Debian (.deb) package from an assembled Linux GNU Desktop attempt
// created by tools/portable/linux-package.mjs.
//
// Layout inside the .deb:
//   usr/bin/{preceptd,precept,precept-mcp,precept-hook,precept-bridge,precept-desktop}
//   usr/lib/systemd/user/preceptd.service
//   usr/share/applications/org.precept.operator.desktop  (Exec=/usr/bin/precept-desktop)
//   usr/share/icons/hicolor/256x256/apps/org.precept.operator.png
//   usr/share/metainfo/org.precept.operator.metainfo.xml
//   usr/share/doc/precept/{README.txt,copyright,dependency-notices.json,notices/*.txt}
//
// No maintainer scripts (postinst/prerm/postrm): never touches user home
// directories (~/.config/precept, ~/.local/state/precept).
import crypto from 'node:crypto';
import fs from 'node:fs';
import path from 'node:path';
import { spawnSync } from 'node:child_process';
import { fileURLToPath } from 'node:url';
import { binaries, desktopEntry, gnuTarget } from './linux-package.mjs';
import { digest, PolicyError, regular } from './windows-package.mjs';

function need(ok, message) {
  if (!ok) throw new PolicyError(message);
}

export function debDepends(manifest) {
  const packages = manifest?.runtime?.packages;
  need(Array.isArray(packages) && packages.length > 0, 'Missing runtime package dependencies in manifest');
  const names = new Set();
  for (const entry of packages) {
    const name = entry?.name;
    need(typeof name === 'string' && /^[a-z0-9][a-z0-9+.-]+$/.test(name), `Invalid Debian package name: ${name}`);
    names.add(name);
  }
  return [...names].sort();
}

export function debControl({ version, arch = 'amd64', installedSizeKib, depends }) {
  need(/^\d+\.\d+\.\d+$/.test(version ?? ''), 'Invalid Debian package version');
  need(arch === 'amd64' || arch === 'arm64', `Unsupported Debian architecture: ${arch}`);
  need(Number.isInteger(installedSizeKib) && installedSizeKib > 0, 'Invalid Installed-Size');
  need(Array.isArray(depends) && depends.length > 0, 'Missing Depends');
  return [
    'Package: precept',
    `Version: ${version}`,
    `Architecture: ${arch}`,
    'Maintainer: Precept <https://github.com/ybakiame/precept>',
    `Installed-Size: ${installedSizeKib}`,
    `Depends: ${depends.join(', ')}`,
    'Recommends: git',
    'Section: devel',
    'Priority: optional',
    'Homepage: https://github.com/ybakiame/precept',
    'Description: Local-first developer context and policy layer for coding agents',
    ' Precept combines repository rules, confirmed personal preferences and',
    ' agents\' work sessions with the Precept daemon, CLI, MCP server, hooks,',
    ' WSL2 bridge and GTK 4 operator Desktop.',
    '',
  ].join('\n');
}

function copyFileExact(src, dest, mode) {
  regular(src);
  fs.mkdirSync(path.dirname(dest), { recursive: true, mode: 0o755 });
  fs.copyFileSync(src, dest, fs.constants.COPYFILE_EXCL);
  fs.chmodSync(dest, mode);
}

function walkStage(root) {
  const entries = [];
  function walk(rel) {
    const dir = rel ? path.join(root, rel) : root;
    for (const name of fs.readdirSync(dir).sort()) {
      if (!rel && name === 'DEBIAN') continue;
      const next = rel ? `${rel}/${name}` : name;
      const full = path.join(root, next);
      const stat = fs.lstatSync(full);
      need(!stat.isSymbolicLink(), `Unexpected symlink in .deb stage: ${next}`);
      if (stat.isDirectory()) {
        fs.chmodSync(full, 0o755);
        walk(next);
      } else {
        entries.push({ file: next, size: stat.size, md5: crypto.createHash('md5').update(fs.readFileSync(full)).digest('hex') });
      }
    }
  }
  walk('');
  return entries;
}

export function stageDebTree(preceptDir, stageRoot, { version, depends }) {
  const resolvedPrecept = path.resolve(preceptDir);
  const resolvedStage = path.resolve(stageRoot);
  need(!fs.existsSync(resolvedStage), 'Refusing to overwrite existing .deb stage directory');
  fs.mkdirSync(resolvedStage, { mode: 0o755 });

  for (const bin of binaries) {
    copyFileExact(path.join(resolvedPrecept, 'bin', bin), path.join(resolvedStage, 'usr', 'bin', bin), 0o755);
  }
  copyFileExact(
    path.join(resolvedPrecept, 'lib', 'systemd', 'user', 'preceptd.service'),
    path.join(resolvedStage, 'usr', 'lib', 'systemd', 'user', 'preceptd.service'),
    0o644,
  );
  // Desktop entry in a system package uses /usr/bin/precept-desktop.
  regular(path.join(resolvedPrecept, 'share', 'applications', 'org.precept.operator.desktop'));
  const appsDir = path.join(resolvedStage, 'usr', 'share', 'applications');
  fs.mkdirSync(appsDir, { recursive: true, mode: 0o755 });
  fs.writeFileSync(
    path.join(appsDir, 'org.precept.operator.desktop'),
    desktopEntry({ exec: '/usr/bin/precept-desktop' }),
    { flag: 'wx', mode: 0o644 },
  );
  copyFileExact(
    path.join(resolvedPrecept, 'share', 'icons', 'hicolor', '256x256', 'apps', 'org.precept.operator.png'),
    path.join(resolvedStage, 'usr', 'share', 'icons', 'hicolor', '256x256', 'apps', 'org.precept.operator.png'),
    0o644,
  );
  copyFileExact(
    path.join(resolvedPrecept, 'share', 'metainfo', 'org.precept.operator.metainfo.xml'),
    path.join(resolvedStage, 'usr', 'share', 'metainfo', 'org.precept.operator.metainfo.xml'),
    0o644,
  );

  const docDir = path.join(resolvedStage, 'usr', 'share', 'doc', 'precept');
  copyFileExact(path.join(resolvedPrecept, 'README.txt'), path.join(docDir, 'README.txt'), 0o644);
  const license = fs.readFileSync(path.join(resolvedPrecept, 'LICENSE.txt'), 'utf8');
  const notice = fs.readFileSync(path.join(resolvedPrecept, 'notices', 'NOTICE.txt'), 'utf8');
  fs.writeFileSync(path.join(docDir, 'copyright'), `${notice}\n${license}`, { flag: 'wx', mode: 0o644 });
  copyFileExact(
    path.join(resolvedPrecept, 'notices', 'dependency-notices.json'),
    path.join(docDir, 'dependency-notices.json'),
    0o644,
  );
  const noticesDir = path.join(resolvedPrecept, 'notices');
  for (const name of fs.readdirSync(noticesDir).sort()) {
    if (/^[a-f0-9]{64}\.txt$/.test(name)) {
      copyFileExact(path.join(noticesDir, name), path.join(docDir, 'notices', name), 0o644);
    }
  }

  const staged = walkStage(resolvedStage);
  const installedSizeKib = staged.reduce((sum, entry) => sum + Math.max(1, Math.ceil(entry.size / 1024)), 0);
  const debianDir = path.join(resolvedStage, 'DEBIAN');
  fs.mkdirSync(debianDir, { mode: 0o755 });
  fs.writeFileSync(
    path.join(debianDir, 'control'),
    debControl({ version, arch: 'amd64', installedSizeKib, depends }),
    { flag: 'wx', mode: 0o644 },
  );
  const md5sums = staged.map(entry => `${entry.md5}  ${entry.file}\n`).join('');
  fs.writeFileSync(path.join(debianDir, 'md5sums'), md5sums, { flag: 'wx', mode: 0o644 });
  return { files: staged.length, installedSizeKib };
}

export function buildDeb(attemptDir, outDir) {
  const resolvedAttempt = path.resolve(attemptDir);
  const resolvedOut = path.resolve(outDir);
  const preceptDir = path.join(resolvedAttempt, 'package', 'Precept');
  const manifestPath = path.join(preceptDir, 'runtime', 'manifest.json');
  regular(manifestPath);
  const manifest = JSON.parse(fs.readFileSync(manifestPath, 'utf8'));
  need(manifest.target === gnuTarget, 'Debian package requires a GNU Desktop build');
  const version = manifest.version;
  need(/^\d+\.\d+\.\d+$/.test(version ?? ''), 'Invalid manifest version');
  const depends = debDepends(manifest);

  fs.mkdirSync(resolvedOut, { recursive: true, mode: 0o755 });
  const stageRoot = path.join(resolvedAttempt, 'deb-stage');
  fs.rmSync(stageRoot, { recursive: true, force: true });
  const staged = stageDebTree(preceptDir, stageRoot, { version, depends });

  const debName = `precept_${version}_amd64.deb`;
  const debPath = path.join(resolvedOut, debName);
  const build = spawnSync('dpkg-deb', ['--root-owner-group', '--build', stageRoot, debPath], {
    encoding: 'utf8',
  });
  need(!build.error && build.status === 0, `dpkg-deb --build failed: ${build.stderr?.trim() || build.error?.code}`);
  const info = spawnSync('dpkg-deb', ['--info', debPath], { encoding: 'utf8' });
  need(!info.error && info.status === 0, 'dpkg-deb --info failed');
  const contents = spawnSync('dpkg-deb', ['--contents', debPath], { encoding: 'utf8' });
  need(!contents.error && contents.status === 0, 'dpkg-deb --contents failed');

  regular(debPath);
  const result = {
    package: debName,
    sha256: digest(fs.readFileSync(debPath)),
    bytes: fs.statSync(debPath).size,
    version,
    depends,
    staged_files: staged.files,
  };
  fs.writeFileSync(path.join(resolvedAttempt, 'deb-result.json'), JSON.stringify(result, null, 2) + '\n', 'utf8');
  return result;
}

if (process.argv[1] && path.resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  try {
    need(process.argv.length === 4, 'Usage: node linux-deb.mjs ATTEMPT_DIR OUT_DIR');
    console.log(JSON.stringify(buildDeb(process.argv[2], process.argv[3])));
  } catch (error) {
    const detail = error instanceof PolicyError ? error.message : (error.code ?? error.name);
    console.error(`DEB_PACKAGING_REFUSED: ${detail}`);
    process.exitCode = 1;
  }
}
