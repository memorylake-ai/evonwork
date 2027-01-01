// Materialize only the locked installation graph. Profile resolution stays live.
import assert from 'node:assert/strict';
import { readFile, realpath, writeFile } from 'node:fs/promises';
import { relative, resolve } from 'node:path';
import { pathToFileURL } from 'node:url';

const modules = await realpath(resolve(process.argv[2], 'node/node_modules'));
const boot = resolve(modules, '@deepseek-ai/dsh-app-boot/lib/index.js');
const anchor = resolve(modules, '@deepseek-ai/dsh/package.json');
const { createRuntimeResolution } = await import(pathToFileURL(boot));
async function entries(installAnchor) {
  return (await createRuntimeResolution({ installAnchor })).entries;
}
const marker =
  'function collectInstallationScopePackages(installAnchor, skippedBundles) {';
const source = await readFile(boot, 'utf8');
const guard =
  'if (!skippedBundles.size && installAnchor === fileURLToPath(new URL("../../dsh/package.json", import.meta.url))) {';
assert.equal(source.split(marker).length, 2);
if (process.argv[3] === '--verify') {
  assert.ok(source.includes(guard));
  // A noncanonical spelling takes the original scan path, which canonicalizes
  // the anchor. Compare order, directories, versions and declaring packages.
  const scan = await entries(
    anchor.replace('/dsh/package.json', '/dsh/./package.json'),
  );
  // The root entry preserves the caller's directory spelling.
  const [root, ...dependencies] = scan;
  assert.deepEqual(await entries(anchor), [
    { ...root, packageDir: resolve(root.packageDir) },
    ...dependencies,
  ]);
} else {
  assert.equal(process.argv[3], '--build');
  assert.ok(!source.includes(guard));
  function local(path) {
    assert.ok(
      path.startsWith(modules + '/'),
      'External package in Work installation',
    );
    return relative(modules, path);
  }
  const rows = (await entries(anchor)).map(
    ({ name, version, scope, packageDir, declarer }) => {
      assert.equal(scope, 'installation');
      assert.equal(typeof version, 'string');
      return [name, version, local(packageDir), local(declarer)];
    },
  );
  assert.ok(rows.length);
  for (const [, , dir, parent] of rows) {
    local(await realpath(resolve(modules, dir, 'package.json')));
    local(await realpath(resolve(modules, parent)));
  }
  const index = `${marker}
  ${guard}
    const base = fileURLToPath(new URL("../../../", import.meta.url));
    const packageDirs = new Map(), versions = new Map(), declarers = new Map();
    for (const [name, version, dir, parent] of ${JSON.stringify(rows)}) {
      packageDirs.set(name, join(base, dir));
      declarers.set(name, join(base, parent));
      versions.set(name, version);
    }
    return {packageNames: new Set(packageDirs.keys()), packageDirs, declarers, versions};
  }`;
  await writeFile(
    boot,
    source.replace(marker, () => index),
  );
}
