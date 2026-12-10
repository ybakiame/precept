#!/usr/bin/env node
// Synchronize the product version before running the release gates.
import { readFileSync, writeFileSync } from 'node:fs';
import { fileURLToPath } from 'node:url';

process.chdir(fileURLToPath(new URL('../', import.meta.url)));

const [version, ...extra] = process.argv.slice(2);
if (!/^(0|[1-9]\d*)\.(0|[1-9]\d*)\.(0|[1-9]\d*)$/.test(version ?? '') || extra.length) {
  console.error('Usage: node tools/prepare-release.mjs <version>');
  process.exit(1);
}

try {
  const changelog = readFileSync('CHANGELOG.md', 'utf8');
  if (!changelog.split(/\r?\n/).includes(`## ${version}`)) {
    throw new Error(`CHANGELOG.md needs a ## ${version} section`);
  }

  const workspaceVersion = /(^\[workspace\.package\][^\[]*?^version = ")\d+\.\d+\.\d+(")/m;
  const appVersion = /(^\s*"version": ")\d+\.\d+\.\d+(")/m;
  // Update only local Precept packages. Registry packages have a source entry.
  const lockVersion = /(^name = "(?!precept-native-acceptance")precept(?:d|-[^"]+)?"\r?\nversion = ")\d+\.\d+\.\d+("(?!\r?\nsource = ))/gm;
  const files = [
    ['Cargo.toml', workspaceVersion],
    ['apps/Cargo.toml', workspaceVersion],
    ['apps/ui/nsh.json', appVersion],
    ['Cargo.lock', lockVersion],
    ['apps/Cargo.lock', lockVersion],
    ['tools/native-acceptance/Cargo.lock', lockVersion],
  ];
  const updates = files.map(([path, field]) => {
    const before = readFileSync(path, 'utf8');
    if (before.search(field) === -1) {
      throw new Error(`Could not find the product version in ${path}`);
    }
    const after = before.replace(field, (_match, prefix, suffix) => `${prefix}${version}${suffix}`);
    return { path, before, after };
  });

  for (const { path, before, after } of updates) {
    if (before !== after) {
      writeFileSync(path, after);
      console.log(path);
    }
  }
  console.log(`Precept version metadata is set to ${version}`);
} catch (error) {
  console.error(`prepare-release: ${error.message}`);
  process.exitCode = 1;
}
