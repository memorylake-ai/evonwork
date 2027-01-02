// Offline development tooling. Never ship local logs or execute commands from a record.
import { createHash } from 'node:crypto';
import { execFileSync } from 'node:child_process';
import { readdirSync, readFileSync } from 'node:fs';
import { join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

const root = fileURLToPath(new URL('../', import.meta.url));
const journal = join(root, 'docs/iterations');
const prefix = 'docs/iterations/';
const record = /^\d{8}T\d{6}Z-[a-z0-9-]+\.md$/;
const sections = [
  'Prior result', 'First principles', 'Occam', 'Pareto', 'Decision rule',
  'Results', 'Failures and limits', 'Decision', 'Next test', 'Evidence',
];

function requireThat(condition, reason) {
  if (!condition) throw Error(reason);
}

export function validate(name, text, previous) {
  requireThat(record.test(name), 'Use a UTC timestamp and a short slug');
  const parts = text.trim().split(/^## (.+)\n/gm);
  requireThat(/^# \S/.test(parts[0]) && parts.length === 1 + 2 * sections.length,
    'Use the iteration template');
  const fields = {};
  for (const [i, section] of sections.entries()) {
    const value = parts[2 * i + 2].trim();
    requireThat(parts[2 * i + 1] === section && value && !/^(TODO|TBD)\b|^[-…]+$/im.test(value),
      `Complete the ${section} section`);
    if (['First principles', 'Occam', 'Pareto'].includes(section)) {
      requireThat(/^(Supported|Partial|Violated) [—-] \S/.test(value), 'Assess ' + section + ' and explain why');
    }
    fields[section] = value;
  }
  if (previous) requireThat(fields['Prior result'].includes(`(${previous})`),
    `Link to ${previous} and state what happened to its next test`);
  requireThat(/^(Keep|Revise|Revert|Blocked)\b/.test(fields.Decision), 'Record a decision');
  requireThat(/\d|unmeasured/i.test(fields.Results), 'State measured results or explain why unmeasured');
  requireThat(/\b(?:[0-9a-f]{40}|[0-9a-f]{64})\b|\]\([^)]+\)/.test(fields.Evidence), 'Link evidence or give its digest');
  if (fields.Evidence.includes('| Local log | SHA-256 |')) {
    requireThat(/^Source `[a-f0-9]{40}`\n/.test(fields.Evidence), 'Missing archive identity');
  }
  return fields;
}

// Keep every attempt separate. An ignored test run later is not a second sample.
export function summaries(text) {
  const rows = [];
  for (const m of text.matchAll(/^test result: (ok|FAILED)\. (\d+) passed; (\d+) failed; (\d+) ignored; (\d+) measured; (\d+) filtered out;/gm)) {
    rows.push(`${m[2]} pass, ${m[3]} fail, ${m[4]} ignored, ${m[5]} measured, ${m[6]} filtered`);
  }
  for (const run of text.split(/(?=^# tests \d+$)/m)) {
    const tap = Object.fromEntries([...run.matchAll(/^# (tests|pass|fail|cancelled|skipped|todo) (\d+)$/gm)]
      .map(([, key, count]) => [key, Number(count)]));
    if (!('tests' in tap)) continue;
    requireThat(tap.tests === tap.pass + tap.fail + tap.skipped + tap.cancelled + tap.todo, 'Incomplete TAP totals');
    rows.push(`${tap.pass}/${tap.tests} pass, ${tap.fail} fail, ${tap.cancelled} cancelled, ${tap.skipped} skipped, ${tap.todo} todo`);
  }
  return rows.join(' / ') || 'No test totals';
}

function capture(dir) {
  const read = name => readFileSync(join(dir, name));
  const source = read('commit').toString().trim();
  const host = read('dev-host.sha256').toString().split(/\s/)[0];
  requireThat(/^[a-f0-9]{40}$/.test(source) && /^[a-f0-9]{64}$/.test(host), 'Invalid source or host identity');
  const rows = [`Source \`${source}\``, '', `Development host SHA-256 \`${host}\``, '',
    '| Local log | SHA-256 | Test totals in run order |', '| --- | --- | --- |'];
  const logs = readdirSync(dir, { withFileTypes: true }).filter(f => f.isFile() && /^ew-[\w.-]+$/.test(f.name)).map(f => f.name).sort();
  requireThat(logs.length, 'No archived logs');
  for (const name of logs) {
    const data = read(name);
    const digest = createHash('sha256').update(data).digest('hex');
    rows.push(`| ${name} | \`${digest}\` | ${summaries(data.toString())} |`);
  }
  return rows.join('\n');
}

export function checkChanges(changed, added) {
  const entries = added.filter(path => path.startsWith(prefix) && record.test(path.slice(prefix.length)));
  for (const path of changed) {
    if (path.startsWith(prefix) && record.test(path.slice(prefix.length))) {
      requireThat(entries.includes(path), `Append a correction instead of replacing ${path}`);
    }
  }
  if (changed.some(path => /^(desktop\/|src\/evoninfer\/|native\/)/.test(path))) {
    requireThat(entries.length, 'Add a client iteration record for this change');
  }
}

function main([option, arg]) {
  if (option === '--capture') return console.log(capture(arg));
  requireThat(!option || option === '--base' || option === '--verify-local', 'Unknown option');
  const files = readdirSync(journal).filter(f => f.endsWith('.md') && f !== 'README.md').sort();
  requireThat(files.length, 'Missing iteration history');
  let previous;
  let verified = 0;
  for (const name of files) {
    let fields;
    try {
      fields = validate(name, readFileSync(join(journal, name), 'utf8'), previous);
    } catch (error) {
      throw Error(name + ' — ' + error.message);
    }
    if (option === '--verify-local') {
      const source = fields.Evidence.match(/^Source `([a-f0-9]{40})`/);
      if (source) {
        requireThat(fields.Evidence === capture(join(arg, source[1].slice(0, 7))), `Log mismatch for ${name}`);
        verified++;
      }
    }
    previous = name;
  }
  if (option === '--verify-local') {
    requireThat(verified > 0, 'No archived evidence found');
    console.log(`Matched ${verified} local evidence sets`);
  }
  if (option === '--base') {
    requireThat(/^[0-9a-f]{40}$/.test(arg), 'Use a full base commit');
    const diff = flags => execFileSync('git', ['diff', '--no-renames', '--name-only', '-z', ...flags,
      arg + '...HEAD', '--'], { cwd: root, encoding: 'utf8' }).split('\0');
    checkChanges(diff([]), diff(['--diff-filter=A']));
  }
  console.log(`Checked ${files.length} iterations through ${previous}`);
}

if (resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  try { main(process.argv.slice(2)); }
  catch (error) { console.error(error.message); process.exitCode = 1; }
}
