// Exercise the staged skill provider in the same mode as the web profile.
import assert from 'node:assert/strict';
import { readFile } from 'node:fs/promises';
import { resolve } from 'node:path';
import { pathToFileURL } from 'node:url';

const upstream = resolve(process.argv[2], 'node/node_modules/@deepseek-ai');
const profile = await readFile(
  resolve(upstream, 'dsh-web-app/cordis.patch.yml'),
  'utf8',
);
assert.match(
  profile,
  /pythonEnvironment: .*name === 'desktop' .*\? 'workspace-dependencies' : 'user'/,
);
const { apply } = await import(
  pathToFileURL(resolve(upstream, 'dsh-skill-office/lib/index.js'))
);
let provider;
apply(
  {
    skills: {
      registerProvider(factory) {
        provider = factory({
          invalidate: () => assert.fail('Invalid Office catalog'),
        });
      },
    },
    logger: { warn: (message) => assert.fail(message) },
  },
  { pythonEnvironment: 'user' },
);

const { complete, candidates } = await provider.list({});
assert.ok(complete);
assert.deepEqual(
  candidates.map(({ name }) => name),
  ['office', 'office-docx', 'office-pptx', 'office-xlsx'],
);
for (const skill of candidates) {
  if (skill.name === 'office') continue;
  const { content } = await provider.get(skill, {});
  assert.match(content, /python3 -IB/);
  assert.doesNotMatch(
    content,
    /pip install|load_workspace_dependencies|Use .*\bpandas\b/i,
  );
  if (skill.name === 'office-xlsx')
    assert.match(content, /Use `openpyxl` unless/);
}
