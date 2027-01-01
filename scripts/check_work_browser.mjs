// Exercise Work tools against a disposable loopback form and a local document.
import assert from 'node:assert/strict';
import { randomUUID } from 'node:crypto';
import {
  mkdtemp,
  readFile,
  rm,
  writeFile,
  realpath,
  lstat,
  symlink,
} from 'node:fs/promises';
import { createServer } from 'node:http';
import { tmpdir } from 'node:os';
import path from 'node:path';
import { pathToFileURL } from 'node:url';

const [harness] = process.argv.slice(2);
if (!harness)
  throw new Error('Pass the staged or installed harness directory.');
const plugin = path.resolve(
  harness,
  'node/node_modules/@evoninfer/work-browser/index.js',
);
const { apply } = await import(pathToFileURL(plugin));
if (!process.argv.includes('--legacy')) {
  for (const profile of [
    'dsh-base/cordis.patch.yml',
    'dsh-web-app/presets/standard.patch.yml',
    'dsh-web-app/presets/ptc.patch.yml',
    'dsh-web-app/presets/cordis.patch.yml',
  ]) {
    const config = path.resolve(
      harness,
      'node/node_modules/@deepseek-ai',
      profile,
    );
    assert.match(
      await readFile(config, 'utf8'),
      /id: tool-web\s+name: '@deepseek-ai\/dsh-tool-web'\s+config:\s+fetch: false\s/,
      'URL visits must follow Work site approval in ' + profile,
    );
  }
  const { initializeWorkPlugins } = await import(
    pathToFileURL(
      path.resolve(
        harness,
        'node/node_modules/@deepseek-ai/dsh-app-boot/lib/work-profile.js',
      ),
    )
  );
  const existing = { dsh: { profile: { bundles: ['custom-plugin'] } } };
  const upgraded = initializeWorkPlugins(existing, true, true);
  assert.deepEqual(
    new Set(upgraded.dsh.profile.bundles),
    new Set([
      'custom-plugin',
      '@evoninfer/work-browser',
      '@deepseek-ai/dsh-cua-bundle',
    ]),
  );
  upgraded.dsh.profile.bundles = ['custom-plugin'];
  assert.equal(initializeWorkPlugins(upgraded, true, true), upgraded);
  const onOlderMacOS = initializeWorkPlugins(existing, false, true);
  const afterOSUpgrade = initializeWorkPlugins(onOlderMacOS, true, true);
  assert.ok(
    afterOSUpgrade.dsh.profile.bundles.includes('@evoninfer/work-browser'),
  );
}
const reportIndex = process.argv.indexOf('--click-report');
const reportPath = reportIndex < 0 ? undefined : process.argv[reportIndex + 1];
if (reportIndex >= 0)
  assert.ok(
    reportPath &&
      !process.argv.some((arg) =>
        ['--legacy', '--ask-only', '--measure'].includes(arg),
      ),
  );
const report = { passed: false, durations_ms: {} };
async function timed(step, run) {
  const start = performance.now();
  try {
    return await run();
  } catch (error) {
    report.failed_step = step;
    throw error;
  } finally {
    report.durations_ms[step] = performance.now() - start;
  }
}
const marker = randomUUID();
let foreignLoads = 0;
const other = createServer((_req, response) => {
  foreignLoads++;
  response.setHeader('content-type', 'text/html; charset=utf-8');
  response.end('<h1>Second test site</h1>');
});
await new Promise((ready) => other.listen(0, '127.0.0.1', ready));
const second = 'http://127.0.0.1:' + other.address().port;
let requests = 0;
const site = createServer((req, res) => {
  requests++;
  res.setHeader('content-type', 'text/html; charset=utf-8');
  if (req.url === '/ranges') {
    res.end(
      '<title>Chart</title><h1 id="selection">Ready</h1>' +
        ['1D', '5D', '5Y', '1M']
          .map(
            (label) =>
              `<button onclick="document.getElementById('selection').textContent+='|${label}'">${label}</button>`,
          )
          .join(''),
    );
    return;
  }
  if (req.url === '/long') {
    res.end(
      '<title>Research</title>' +
        Array.from(
          { length: 1800 },
          (_, i) =>
            '<p>第' + i + '行 🧭 evidence for this report ' + i + '</p>',
        ).join(''),
    );
    return;
  }
  if (req.url === '/handoff') {
    res.writeHead(302, { Location: second + '/' });
    res.end();
    return;
  }
  if (req.url === '/scripted') {
    res.end(
      '<title>Plan</title><label>Plan<select id="plan"><option value="day">Day</option><option value="week">Week</option></select></label>' +
        '<button id="preview">Preview plan</button><output id="status">Ready</output><a href="/handoff">Handoff</a>' +
        '<script>document.getElementById("preview").onclick=()=>{document.getElementById("status").textContent=document.getElementById("plan").value+" ' +
        marker +
        '"}</script>',
    );
    return;
  }
  res.end(
    req.url === '/verify?code=GREEN'
      ? '<h1>Receipt ' + marker + '</h1>'
      : '<title>Local form</title><a href="' +
          second +
          '">Second site</a><form action="/verify"><label>Code <input name="code"></label><button>Show receipt</button></form>',
  );
});
await new Promise((ready) => site.listen(0, '127.0.0.1', ready));
const url = 'http://127.0.0.1:' + site.address().port;
const tools = new Map();
const settings = await mkdtemp(path.join(tmpdir(), 'evon-default-sites-'));
const rulesPath = path.join(settings, 'permissions.json');
process.env.EVONWORK_SITE_POLICY = rulesPath;
const legacy =
  process.argv.includes('--legacy') || process.argv.includes('--ask-only');
let grant = false;
let refusal = 'rejected';
let prompts = 0;
let dispose;
let onResult;
let workspaceFs;
apply({
  get fs() {
    return workspaceFs;
  },
  on: (event, fn) => {
    if (event === 'tools/result') onResult = fn;
  },
  agents: { turnBoundaryOf: () => ({ lastTurn: 1, openTurnStartSeq: 1 }) },
  agentPresets: { composedPreset: (ctx) => ctx },
  effect: (setup) => {
    dispose = setup();
  },
  tools: {
    register(tool, scope) {
      if (scope) {
        for (const preset of ['standard', 'evon-essentials', 'ptc'])
          assert.equal(scope.when({ agent: { ctx: preset } }), true);
        assert.equal(scope.when({ agent: { ctx: 'chat-only' } }), false);
      }
      tools.set(tool.name, tool);
    },
  },
  approval: {
    async request(request) {
      assert.ok(
        [url, second].some((origin) => request.reason.endsWith(origin + '?')),
      );
      prompts++;
      return grant ? 'allowed-once' : refusal;
    },
  },
});
const invoke = (name, args, id = 'test-task') =>
  tools.get(name).execute(args, { agent: { id }, callId: randomUUID() });
function ref(page, label) {
  const element = page
    .split('\n')
    .find(
      (line) =>
        line.replaceAll("'", '"').includes(label) &&
        /\[ref=[^\]]+\]/.test(line),
    );
  assert.ok(element, 'Missing accessible element ' + label);
  return element.match(/\[ref=([^\]]+)\]/)[1];
}
try {
  assert.deepEqual([...tools.keys()].sort(), [
    'browser_back',
    'browser_click',
    'browser_close',
    'browser_open',
    'browser_read',
    ...(tools.has('browser_screenshot') ? ['browser_screenshot'] : []),
    'browser_select',
    'browser_type',
  ]);
  await assert.rejects(
    invoke('browser_open', { url: 'file:///any' }),
    /HTTP or HTTPS/,
  );
  assert.equal(prompts, 0);
  if (!legacy && !process.argv.includes('--measure')) {
    const cwd = await realpath(settings);
    const files = [];
    const session = {
      header: { cwd },
      append: (event, data) => {
        assert.equal(event, 'deliverables/presented');
        files.push(...data.files);
      },
    };
    workspaceFs = {
      resolve: (p, { cwd }) => realpath(path.resolve(cwd || '/', p)),
      contains: (root, p) => p.startsWith(root + '/'),
      lstat: async (p) => ({
        type: (await lstat(path.resolve(cwd, p))).isFile() ? 'file' : 'other',
      }),
      readBytes: (p) => readFile(p),
      processPath: (p) => p,
    };
    async function local(name, args = {}) {
      const exec = {
        agent: { id: 'preview', session, ctx: {} },
        signal: new AbortController().signal,
        callId: randomUUID(),
      };
      const out = await tools.get(name).execute(args, exec);
      onResult(exec, { isError: false });
      return out;
    }
    const file = path.join(cwd, '本地 chart+#.html');
    const source = (width) =>
      '<div id="report" style="width:' +
      width +
      ';background:#00a;color:white">Chart</div><button onclick="this.textContent=123">Update</button><img src="' +
      url +
      '/blocked">';
    await writeFile(file, source('1400px'));
    await symlink(file, path.join(cwd, 'link.html'));
    await assert.rejects(
      local('browser_open', { url: 'link.html' }),
      /regular HTML/,
    );
    await assert.rejects(
      local('browser_open', { url: 'file://remote.invalid/test.html' }),
      /local file/,
    );
    const first = await local('browser_open', {
      url: pathToFileURL(file).href,
    });
    assert.match(first, /horizontal overflow: [1-9]/);
    assert.match(
      await timed('local_click', () =>
        local('browser_click', { ref: ref(first, 'Update') }),
      ),
      /123/,
    );
    assert.match(await local('browser_read'), /123/);
    assert.match(
      await timed('local_screenshot', () => local('browser_screenshot')),
      /multiple sampled colors/,
    );
    const before = await readFile(files.at(-1).path);
    assert.equal(before.toString('hex', 0, 8), '89504e470d0a1a0a');
    await writeFile(file, source('100%'));
    assert.match(
      await local('browser_open', { url: path.basename(file) }),
      /horizontal overflow: 0px/,
    );
    assert.match(
      await timed('repaired_screenshot', () => local('browser_screenshot')),
      /horizontal overflow: 0px/,
    );
    const after = await readFile(files.at(-1).path);
    assert.ok(!before.equals(after));
    report.screenshot_bytes = [before.length, after.length];
    // Use the real isolated WebKit renderer. The placeholder persists longer
    // than the old delay and the same button changes its identity in place.
    await writeFile(
      file,
      `<button id="go">Load</button><output>0</output>
      <script>
        const go = document.querySelector('button');
        go.onclick = () => {
          document.querySelector('output').textContent++;
          go.setAttribute('aria-busy','true');
          setTimeout(() => {
            go.textContent = 'Done';
            go.removeAttribute('aria-busy');
          }, 240);
        };
      </script>`,
    );
    const delayed = await local('browser_open', { url: path.basename(file) });
    const old = ref(delayed, 'Load');
    const updated = await timed('local_delayed', () =>
      local('browser_click', { ref: old }),
    );
    assert.ok(ref(updated, 'Done'));
    await assert.rejects(
      local('browser_click', { ref: old }),
      /current controls/,
    );
    const proof = await local('browser_read');
    assert.match(proof, /^Done\s*1$/m);
    report.local_update_once = true;
    await writeFile(file, '<button aria-busy="true">Pending</button>');
    const busy = await timed('local_busy', () =>
      local('browser_open', { url: path.basename(file) }),
    );
    assert.match(busy, /Preview still changing/);
    assert.doesNotMatch(busy, /\[ref=/);
    report.busy_refs_withheld = true;
    report.local_network_requests = requests;
    assert.equal(requests, 0);
    await local('browser_close');
    console.log(
      'Verified local HTML read, interaction, screenshots, overflow repair and network isolation.',
    );
  }
  if (!legacy && !process.argv.includes('--measure')) {
    const chart = await timed('chart_open', () =>
      invoke('browser_open', { url: url + '/ranges' }),
    );
    const oldRef = await timed('ref_5d', () => ref(chart, 'button "5D"'));
    const changed = await timed('select_5d', () =>
      invoke('browser_click', { ref: oldRef }),
    );
    const selections = (snapshot) =>
      snapshot
        .match(/Ready((?:[|][0-9A-Z]+)+)/)?.[1]
        .slice(1)
        .split('|') ?? [];
    report.selections = selections(changed);
    assert.deepEqual(report.selections, ['5D']);
    await timed('stale_ref', () =>
      assert.rejects(
        invoke('browser_click', { ref: oldRef }),
        /current element ref/,
      ),
    );
    const refreshed = await timed('chart_read', () =>
      invoke('browser_read', {}),
    );
    report.selections = selections(refreshed);
    assert.deepEqual(report.selections, ['5D']);
    report.stale_ref_rejected = true;
    const nextRef = await timed('ref_1m', () => ref(refreshed, 'button "1M"'));
    const final = await timed('select_1m', () =>
      invoke('browser_click', { ref: nextRef }),
    );
    report.selections = selections(final);
    assert.deepEqual(report.selections, ['5D', '1M']);
    await invoke('browser_close', {});
    const start = await invoke('browser_open', { url });
    const next = await invoke('browser_click', {
      ref: ref(start, 'link "Second site"'),
    });
    assert.match(next, /Second test site/);
    const redirected = await invoke('browser_open', { url: url + '/handoff' });
    assert.match(redirected, /Second test site/);
    assert.ok(foreignLoads >= 2);
    await assert.rejects(
      invoke('browser_open', { url: 'https://user:secret@example.org' }),
      /without credentials/,
    );
    assert.equal(prompts, 0);
    await writeFile(
      rulesPath,
      JSON.stringify({ mode: 'ask', revision: 'restricted', sites: [] }),
    );
    await assert.rejects(invoke('browser_read', {}), /browser_open first/);
    await invoke('browser_close', {});
    requests = foreignLoads = 0;
  }
  await writeFile(
    rulesPath,
    JSON.stringify({ mode: 'ask', revision: 'a', sites: [] }),
  );
  await assert.rejects(invoke('browser_open', { url }), /not approved/);
  assert.equal(requests, 0);
  await assert.rejects(invoke('browser_read', {}), /browser_open first/);
  grant = true;
  const started = performance.now();
  const first = await invoke('browser_open', { url });
  const firstPageMs = performance.now() - started;
  assert.ok(!first.includes(marker));
  await invoke('browser_type', {
    ref: ref(first, 'textbox "Code"'),
    text: 'GREEN',
  });
  const form = await invoke('browser_read', {});
  const submitted = await timed('submit', () =>
    invoke('browser_click', {
      ref: ref(form, 'button "Show receipt"'),
    }),
  );
  const formMs = performance.now() - started;
  if (process.argv.includes('--measure'))
    await new Promise((resolve) => setTimeout(resolve, 500));
  assert.ok(
    submitted.includes(marker),
    'Receipt must come from the submitted form.',
  );
  await assert.rejects(
    invoke('browser_read', {}, 'other-task'),
    /browser_open first/,
  );
  await assert.rejects(invoke('browser_read', { offset: -1 }), /nonnegative/);
  const previous = await invoke('browser_back', {});
  assert.ok(previous.includes('Show receipt'));
  await timed('denied_click', () =>
    assert.rejects(
      invoke('browser_click', { ref: ref(previous, 'link "Second site"') }),
      /approval/,
    ),
  );
  report.denied_site_requests = foreignLoads;
  assert.equal(foreignLoads, 0);
  assert.equal(prompts, 2);
  await invoke('browser_close', {});
  await assert.rejects(invoke('browser_read', {}), /browser_open first/);
  grant = false;
  await assert.rejects(invoke('browser_open', { url }), /not approved/);
  assert.equal(prompts, 3);
  if (!process.argv.includes('--measure')) {
    grant = true;
    let plan = await invoke('browser_open', { url: url + '/scripted' });
    plan = await invoke('browser_select', {
      ref: ref(plan, 'combobox'),
      value: 'week',
    });
    plan = await invoke('browser_click', { ref: ref(plan, 'Preview plan') });
    assert.ok(plan.includes('week ' + marker));
    try {
      const denied = await invoke('browser_click', {
        ref: ref(plan, 'Handoff'),
      });
      assert.match(denied, /Navigation failed[\s\S]*UrlBlocked/);
    } catch (error) {
      if (error.code === 'ERR_ASSERTION') throw error;
      assert.match(error.message, /approval/);
    }
    assert.equal(foreignLoads, 0);
    const approved = await invoke('browser_open', { url: second });
    assert.ok(approved.includes('Second test site'));
    assert.equal(prompts, 5);
    await invoke('browser_close', {});
    if (!process.argv.includes('--legacy')) {
      const { segment } = await import(
        new URL('./snapshots.js', pathToFileURL(plugin))
      );
      const original = ('a'.repeat(3599) + '🧭中\n').repeat(21);
      let joined = '';
      while (joined.length < original.length) {
        const part = segment(original, joined.length);
        const piece = part.slice(0, part.lastIndexOf('\n[Chars'));
        assert.equal(piece, Buffer.from(piece).toString());
        joined += piece;
      }
      assert.equal(joined, original);
      let page = await invoke(
        'browser_open',
        { url: url + '/long' },
        'archive',
      );
      const snapshot = page.match(/snapshot=([a-f0-9]+)/)?.[1];
      assert.ok(snapshot, page.slice(-170));
      const loads = requests;
      let all = '';
      for (let n = 0; n < 80; n++) {
        assert.ok(page.length < 3900);
        all += page.slice(0, page.lastIndexOf('\n[Chars'));
        const next = page.match(/browser_read offset=(\d+)/);
        if (!next) break;
        assert.equal(Number(next[1]), all.length);
        page = await invoke(
          'browser_read',
          { offset: all.length, snapshot },
          'archive',
        );
      }
      assert.ok(
        all.includes('第900行') && all.includes('第1799行'),
        all.slice(-260),
      );
      assert.equal(requests, loads);
      await invoke('browser_open', { url }, 'archive');
      assert.match(
        await invoke('browser_read', { snapshot }, 'archive'),
        /Archived page/,
      );
      await assert.rejects(
        invoke('browser_read', { snapshot: '../sites.txt' }, 'archive'),
        /expired/,
      );
      await invoke('browser_close', {}, 'archive');
      assert.equal(prompts, 6);
      const directory = await mkdtemp(path.join(tmpdir(), 'evon-site-check-'));
      const oldPolicy = process.env.EVONWORK_SITE_POLICY;
      try {
        const policy = path.join(directory, 'sites.json');
        process.env.EVONWORK_SITE_POLICY = policy;
        await writeFile(
          policy,
          JSON.stringify({ revision: '1', sites: legacy ? [url] : [second] }),
        );
        grant = false;
        await invoke('browser_open', { url });
        assert.equal(prompts, 6);
        await writeFile(
          policy,
          JSON.stringify({ revision: '2', mode: 'ask', sites: [] }),
        );
        if (legacy) {
          await assert.rejects(invoke('browser_read', {}), /not approved/);
        } else {
          // A policy change closes the unfiltered document before any further read.
          const loads = requests;
          await assert.rejects(
            invoke('browser_read', {}),
            /browser_open first/,
          );
          assert.equal(prompts, 6);
          await assert.rejects(invoke('browser_open', { url }), /not approved/);
          assert.equal(requests, loads);
        }
        assert.equal(prompts, 7);
        await invoke('browser_close', {});
        const before = requests;
        if (!legacy) {
          for (const reason of ['cancelled', 'unavailable']) {
            refusal = reason;
            await assert.rejects(
              invoke('browser_open', { url }),
              new RegExp(reason),
            );
            assert.equal(requests, before);
          }
          await writeFile(
            policy,
            JSON.stringify({ revision: 'bad', mode: 'typo', sites: [] }),
          );
          await assert.rejects(invoke('browser_open', { url }), /Cannot read/);
          assert.equal(requests, before);
          await writeFile(
            policy,
            JSON.stringify({ revision: '3', mode: 'all', sites: [] }),
          );
          assert.match(await invoke('browser_open', { url }), /Show receipt/);
          assert.equal(prompts, 9);
          await invoke('browser_close', {});
        }
      } finally {
        if (oldPolicy === undefined) delete process.env.EVONWORK_SITE_POLICY;
        else process.env.EVONWORK_SITE_POLICY = oldPolicy;
        await rm(directory, { recursive: true, force: true });
      }
    }
  }
  if (process.argv.includes('--measure')) {
    process.stdout.write(
      JSON.stringify({
        first_page_ms: firstPageMs,
        form_ms: formMs,
        receipt_verified: true,
      }) + '\n',
    );
  } else
    process.stdout.write(
      'Browser passed consent, form entry, receipt, history, isolation and cleanup.\n',
    );
  report.passed = true;
} catch (error) {
  report.failed_step ??= Object.keys(report.durations_ms).at(-1) ?? 'setup';
  report.error = error.code ?? error.name;
  throw error;
} finally {
  await dispose();
  await rm(settings, { recursive: true, force: true });
  other.closeAllConnections();
  await new Promise((resolve) => other.close(resolve));
  site.closeAllConnections();
  await new Promise((resolve) => site.close(resolve));
  if (reportPath)
    await writeFile(reportPath, JSON.stringify(report, null, 2) + '\n', {
      flag: 'wx',
    });
}
