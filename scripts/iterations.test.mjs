import assert from 'node:assert/strict';
import test from 'node:test';
import { checkChanges, summaries, validate } from './iterations.mjs';

const old = '20270102T040000Z-prior.md';
const name = '20270102T043000Z-switch.md';
const path = 'docs/iterations/' + name;
const note = [
  '# Switching profiles', '## Prior result', 'Followed the [previous task](' + old + ').',
  '## First principles', 'Supported — Only one worker can be resident.',
  '## Occam', 'Supported — Keep the listener.', '## Pareto', 'Partial — Frequency unknown.',
  '## Decision rule', 'Restore the old worker after cancellation.',
  '## Results', '1/1 fixture restored.', '## Failures and limits', 'No full weights.',
  '## Decision', 'Keep for development.', '## Next test', 'Reject a stale approval.',
  '## Evidence', '[Fixture](../../desktop/core/src/engine/tests.rs)',
].join('\n');

test('each principle needs a separate assessment and reasoning', () => {
  assert.equal(validate(name, note, old).Results, '1/1 fixture restored.');
  for (const heading of ['First principles', 'Occam', 'Pareto']) {
    assert.throws(() => validate(name, note.replace('## ' + heading, ''), old));
  }
  assert.throws(() => validate(name, note.replace('Partial — Frequency unknown.', 'Supported'), old));
});

test('require continuity, a decision, evidence, failures and a falsifiable next check', () => {
  for (const field of [old, 'Keep for development.', 'No full weights.', 'Reject a stale approval.',
    '1/1 fixture restored.', '[Fixture](../../desktop/core/src/engine/tests.rs)']) {
    assert.throws(() => validate(name, note.replace(field, 'TBD'), old));
  }
});

test('application changes must add a record and cannot rewrite prior records', () => {
  const edit = 'desktop/core/src/engine/mod.rs';
  assert.throws(() => checkChanges([edit], []));
  assert.throws(() => checkChanges(['docs/iterations/' + old, path], [path]));
  checkChanges([edit, path], [path]);
  checkChanges(['docs/development.md'], []);
});

test('keep failed, ignored and filtered counts across runs without pooling', () => {
  const text = 'test result: FAILED. 21 passed; 1 failed; 0 ignored; 0 measured; 0 filtered out;\n' +
    'test result: ok. 5 passed; 0 failed; 1 ignored; 0 measured; 2 filtered out;';
  assert.match(summaries(text), /21 pass, 1 fail.* \/ 5 pass, 0 fail, 1 ignored, 0 measured, 2 filtered/);
  assert.equal(summaries('incomplete'), 'No test totals');
});

test('missing or inconsistent WebKit results are not passes', () => {
  const tap = '# tests 3\n# pass 2\n# fail 0\n# cancelled 0\n# skipped 1\n# todo 0\n';
  assert.match(summaries(tap), /2\/3 pass.*1 skipped/);
  validate(name, note + '\n' + summaries(tap), old);
  assert.equal(summaries(tap + tap), [summaries(tap), summaries(tap)].join(' / '));
  assert.throws(() => summaries(tap.replace('pass 2', 'pass 3')));
  assert.throws(() => summaries('# tests 3'));
});
