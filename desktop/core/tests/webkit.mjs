// Development integration only. The app gets an empty PATH and a private home.
// All inference routes are fixtures. Never start a worker from this test.
import assert from 'node:assert/strict';
import { spawn } from 'node:child_process';
import { once } from 'node:events';
import {
  existsSync,
  mkdtempSync,
  readFileSync,
  mkdirSync,
  rmSync,
} from 'node:fs';
import { createServer } from 'node:http';
import { tmpdir } from 'node:os';
import { join, resolve } from 'node:path';
import { createInterface } from 'node:readline';
import { DatabaseSync } from 'node:sqlite';
import { test } from 'node:test';
import { pathToFileURL } from 'node:url';

const { webkit } = await import(
  process.env.PLAYWRIGHT_CORE
    ? pathToFileURL(process.env.PLAYWRIGHT_CORE).href
    : 'playwright-core'
);
const host = resolve(
  process.argv[2],
  'Contents/Resources/evoninfer-client-host',
);
const json = (path) =>
  JSON.parse(readFileSync(new URL(path, import.meta.url), 'utf8'));
const standard = json('../../../src/evoninfer/data/work-standard.json')
  .cartridges[0];
async function fixture(t, serve) {
  const home = mkdtempSync(join(tmpdir(), 'evonwork-webkit-'));

  const server = createServer(serve);
  server.listen(0, '127.0.0.1');
  await once(server, 'listening');
  t.after(() => {
    server.close();
    server.closeAllConnections();
  });
  const url = 'http://127.0.0.1:' + server.address().port + '/v1';
  const browser = await webkit.launch();
  t.after(() => browser.close());
  async function open(check, { init, expectedErrors = [] } = {}) {
    const child = spawn(host, ['console', '--desktop', '--port', '0'], {
      cwd: home,
      env: { HOME: home, PATH: '', EVONWORK_WINDOW_LIFELINE_FD: '0' },
      stdio: ['pipe', 'pipe', 'inherit'],
    });
    const exited = once(child, 'exit');
    const lines = createInterface({ input: child.stdout });
    const errors = [];
    let page;
    try {
      const [hello] = await once(lines, 'line', {
        signal: AbortSignal.timeout(8000),
      });
      page = await browser.newPage({ viewport: { width: 1300, height: 840 } });
      page.setDefaultTimeout(9000);
      page.on('pageerror', (e) => errors.push(e.message));
      page.on('response', (r) => {
        if (r.status() >= 400)
          errors.push([r.status(), new URL(r.url()).pathname]);
      });
      await page.addInitScript(() =>
        localStorage.setItem('evon-workspace-guide-v1', 'seen'),
      );
      if (init) await page.addInitScript(init);
      await page.goto(JSON.parse(hello).launch_url);
      await check(page);
      assert.deepEqual(errors, expectedErrors);
    } finally {
      try {
        await page?.close();
      } finally {
        lines.close();
        child.stdin.end();
        const timer = setTimeout(() => child.kill('SIGKILL'), 7000);
        try {
          assert.deepEqual(await exited, [0, null]);
        } finally {
          clearTimeout(timer);
        }
      }
    }
  }
  const root = join(home, '.evoninfer');
  mkdirSync(root, { mode: 0o700 });
  const db = new DatabaseSync(join(root, 'workspace.sqlite3'));
  t.after(() => {
    db.close();
    rmSync(home, { recursive: true, force: true });
  });
  db.exec(readFileSync(new URL('../src/schema.sql', import.meta.url), 'utf8'));
  const set = (name, value) =>
    db
      .prepare('INSERT OR REPLACE INTO settings VALUES(?,?)')
      .run(name, JSON.stringify(value));
  set('local_endpoint', url);
  set('workspace_guide_seen', true);
  return { set, open, db, root, server };
}

test('Self-check and Model setup save configuration-only reports offline across a host restart', async (t) => {
  const unexpected = [];
  const { set, open, db, root } = await fixture(t, (req, res) => {
    if (
      req.method !== 'GET' ||
      !['/nano/diagnostics', '/nano/service-summary', '/v1/models'].includes(
        req.url,
      )
    )
      unexpected.push([req.method, req.url]);
    res.writeHead(503).end();
  });
  set('studio_mode', 'server');
  const navigate = (p, id) =>
    p
      .locator('[data-page="' + id + '"]')
      .first()
      .click();
  const selected = (p) => p.getByRole('article', { name: 'Selected report' });
  const count = (p) => p.locator('[data-action="report-select"]').count();
  let first;
  await open(async (p) => {
    await navigate(p, 'reports');
    await p.getByRole('heading', { name: 'No reports yet' }).waitFor();
    await p.getByRole('button', { name: 'Run preflight' }).click();
    const report = selected(p);
    await report
      .getByText('Configuration only. No inference was tested.', {
        exact: true,
      })
      .waitFor();
    await report
      .getByText('Weight files and disk space', { exact: true })
      .waitFor();
    assert.equal(await report.locator('li[data-result="skipped"]').count(), 2);
    assert.equal(await count(p), 1);
    first = await report
      .locator('[data-action="report-download"]')
      .getAttribute('data-id');
    assert.match(first, /^[a-zA-Z0-9_-]{22}$/);
  });
  await open(async (p) => {
    await navigate(p, 'reports');
    await selected(p)
      .locator('[data-action="report-download"][data-id="' + first + '"]')
      .waitFor();
    assert.equal(await count(p), 1);
    await navigate(p, 'setup');
    await p.getByRole('button', { name: 'Run preflight' }).click();
    const receipt = p.locator('.setup-report').first();
    await receipt.getByText('Engine limits', { exact: true }).waitFor();
    await receipt.getByRole('button', { name: 'View full report' }).click();
    await selected(p)
      .getByText('Configuration only. No inference was tested.', {
        exact: true,
      })
      .waitFor();
    assert.equal(await count(p), 2);
    assert.notEqual(
      await selected(p)
        .locator('[data-action="report-download"]')
        .getAttribute('data-id'),
      first,
    );
    assert.equal(
      await p
        .getByText('Verified on the current engine instance.', { exact: true })
        .count(),
      0,
    );
  });
  assert.deepEqual(unexpected, []);
  assert.equal(existsSync(join(root, 'models')), false);
  assert.equal(
    db.prepare("SELECT value FROM settings WHERE key='setup_last_ready'").get(),
    undefined,
  );
  const library = db
    .prepare("SELECT value FROM settings WHERE key='model_profiles_v1'")
    .get();
  assert.deepEqual(library ? JSON.parse(library.value).downloads : [], []);
});

test('Profiles survive offline creation, reopen, edit and removal while local HTTP stalls', async (t) => {
  const { set, open, db } = await fixture(t, () => {});
  set('studio_mode', 'server');
  const library = () =>
    JSON.parse(
      db
        .prepare("SELECT value FROM settings WHERE key='model_profiles_v1'")
        .get().value,
    );
  const name = '未下载测试';
  const click = (p, op) =>
    p
      .locator('[data-action="' + op + '"]')
      .first()
      .click();
  for (const fresh of [true, false]) {
    await open(async (p) => {
      await p
        .locator('[data-action="navigate"][data-id="profiles"]')
        .first()
        .click({ timeout: 3000 });
      if (fresh) {
        await click(p, 'profile-new');
        await click(p, 'profile-hardware');
        await p.locator('#profile-name').fill(name);
        await click(p, 'profile-review');
        await click(p, 'profile-save');
      }
      await p.getByRole('heading', { name, exact: true }).waitFor();
      await p.getByText('Saved', { exact: true }).waitFor();
      const { items, downloads } = library();
      assert.deepEqual(downloads, []);
      assert.equal(items.length, 1);
      assert.equal(items[0].name, name);
      assert.ok(!items[0].prepared && !items[0].verified);
      if (fresh) return;
      await click(p, 'profile-edit');
      await click(p, 'setup-review');
      await p.locator('#advanced-name').fill('已重新命名');
      await click(p, 'profile-advanced-save');
      await p
        .getByRole('heading', { name: '已重新命名', exact: true })
        .waitFor();
      assert.equal(library().items[0].id, items[0].id);
      await click(p, 'profile-remove');
      await click(p, 'profile-delete');
      await p
        .getByRole('heading', { name: 'Set up Qwen on this Mac' })
        .waitFor();
      assert.deepEqual(library().items, []);
    });
  }
});

test('Reopening Profiles pauses an interrupted download and keeps the saved profile after cancellation', async (t) => {
  const { open, set, db } = await fixture(t, () => {});
  set('studio_mode', 'server');
  const key = 'model_profiles_v1';
  const id = 'a'.repeat(32);
  const job = {
    id,
    rust_iq1: true,
    name: 'IQ1 interrupted',
    state: 'running',
    workers: 1,
    approved: 0,
    revision: 'fixture',
    transfer: {
      files: [
        {
          path: 'one.gguf',
          size: 100,
          done: 42,
          package: 'iq1',
          stage: 'Downloading',
        },
      ],
    },
  };
  set(key, {
    items: [
      {
        id: 'b'.repeat(32),
        revision: 1,
        name: '保留此配置',
        choice: { weight_release: 'iq1-research-v1', context: 32768, slots: 1 },
        download: id,
        prepared: false,
        budget: 12 * 2 ** 30,
      },
    ],
    downloads: [job],
    default: null,
  });
  await open(async (p) => {
    await p
      .locator('[data-action="navigate"][data-id="profiles"]')
      .first()
      .click();
    const card = p.locator('#download-' + id);
    await card.getByText('Download paused', { exact: true }).waitFor();
    assert.match(await card.innerText(), /42%/);
    await card.locator('[data-action="profile-cancel"]').click();
    await card
      .getByText('Download cancelled', { exact: true })
      .first()
      .waitFor();
    await card.locator('[data-action="profile-dismiss"]').click();
    await card.waitFor({ state: 'detached' });
    await p.getByRole('heading', { name: '保留此配置', exact: true }).waitFor();
    const lib = JSON.parse(
      db.prepare('SELECT value FROM settings WHERE key=?').get(key).value,
    );
    assert.deepEqual(lib.downloads, []);
    assert.equal(lib.items[0].prepared, false);
  });
});

test('Packaged Work preserves Standard tools and recalls local memory on the next turn', async (t) => {
  const calls = [];
  const model = 'qwen4-35b-a3b';
  const responses = {
    '/v1/models': { data: [{ id: model, context_length: 32768 }] },
    '/nano/diagnostics': {
      model,
      engine_profile: { context: 32768, max_tokens: 4096 },
    },
    '/nano/traces': { items: [] },
    '/nano/service-summary': { online: true },
  };
  const { open } = await fixture(t, async (req, res) => {
    if (req.method === 'GET' && Object.hasOwn(responses, req.url)) {
      res.writeHead(200, { 'content-type': 'application/json' });
      res.end(JSON.stringify(responses[req.url]));
      return;
    }
    if (req.method !== 'POST' || req.url !== '/v1/chat/completions') {
      res.writeHead(404).end();
      return;
    }
    let body = '';
    req.setEncoding('utf8');
    for await (const chunk of req) body += chunk;
    const index = calls.push(JSON.parse(body));
    res.writeHead(200, { 'content-type': 'text/event-stream' });
    for (const [delta, finish_reason] of [
      [{ role: 'assistant', content: 'EVON_WORK_OK' + index }, null],
      [{}, 'stop'],
    ]) {
      const chunk = {
        id: 'chatcmpl-local',
        object: 'chat.completion.chunk',
        model,
        created: 1798500000,
        choices: [{ index: 0, delta, finish_reason }],
      };
      res.write('data: ' + JSON.stringify(chunk) + '\n\n');
    }
    res.end('data: [DONE]\n\n');
  });
  await open(async (p) => {
    const work = p
      .frameLocator('#bot-client')
      .frameLocator('iframe[title="EvonBot workspace"]');
    for (const [index, prompt] of [
      '记住 M1 Pro 16GB 的 TTFT 发布验收需要 IQ1 权重',
      'M1 Pro 16GB 发布时用什么权重',
    ].entries()) {
      await work.locator('[contenteditable=true]').last().click();
      await p.keyboard.insertText(prompt);
      await p.keyboard.press('Enter');
      await work
        .getByText('EVON_WORK_OK' + (index + 1), { exact: true })
        .first()
        .waitFor();
    }
    assert.equal(calls.length, 2);
    for (const q of calls) {
      assert.equal(q.stream, true);
      assert.deepEqual(q.messages[0], standard.messages[0]);
      assert.deepEqual(
        q.tools.toSorted((a, b) =>
          a.function.name < b.function.name
            ? -1
            : a.function.name > b.function.name
              ? 1
              : 0,
        ),
        standard.tools,
      );
    }
    const recall = (q) =>
      q.messages.filter((m) =>
        JSON.stringify(m).includes('[Saved local facts.'),
      );
    assert.equal(recall(calls[0]).length, 0);
    assert.match(JSON.stringify(recall(calls[1])), /TTFT/);
    // Keep only shapes. Never include user text, session IDs or workspace paths.
    console.log(
      JSON.stringify({
        standard: calls.map((q) => ({
          roles: q.messages.map((m) => m.role),
          effort: q.reasoning_effort ?? null,
          saved: recall(q).length,
          tools: q.tools.map((t) => t.function.name),
        })),
      }),
    );
    const dir = process.env.EVONWORK_TEST_SCREENSHOTS;
    if (dir) await p.screenshot({ path: join(dir, 'work-standard.png') });
  });
});

test('Playground paints Responses text before the final event and retains the result', async (t) => {
  const model = 'qwen4-35b-a3b';
  const calls = [];
  const status = {
    '/v1/models': { data: [{ id: model, context_length: 32768 }] },
    '/nano/diagnostics': {
      model,
      engine_profile: { context: 32768, max_tokens: 4096 },
    },
    '/nano/traces': { items: [] },
    '/nano/service-summary': { online: true },
  };
  const release = Promise.withResolvers();
  const { set, open } = await fixture(t, async (req, res) => {
    if (req.method === 'GET' && Object.hasOwn(status, req.url)) {
      res.writeHead(200, { 'content-type': 'application/json' });
      res.end(JSON.stringify(status[req.url]));
      return;
    }
    if (req.method !== 'POST' || req.url !== '/v1/responses') {
      res.writeHead(404).end();
      return;
    }
    let body = '';
    req.setEncoding('utf8');
    for await (const chunk of req) body += chunk;
    calls.push(JSON.parse(body));
    res.writeHead(200, { 'content-type': 'text/event-stream' });
    const emit = (type, data) =>
      res.write(
        'event: ' +
          type +
          '\ndata: ' +
          JSON.stringify({ type, ...data }) +
          '\n\n',
      );
    emit('response.output_text.delta', { delta: '四十' });
    await release.promise;
    emit('response.output_text.delta', { delta: '二' });
    emit('response.completed', {
      response: {
        status: 'completed',
        output: [
          {
            type: 'message',
            content: [{ type: 'output_text', text: '四十二' }],
          },
        ],
        usage: { input_tokens: 7, output_tokens: 2, total_tokens: 9 },
      },
    });
    res.end('data: [DONE]\n\n');
  });
  set('studio_mode', 'server');
  const capture = async (page, name) => {
    const dir = process.env.EVONWORK_TEST_SCREENSHOTS;
    if (dir) await page.screenshot({ path: join(dir, name + '.png') });
  };
  await open(async (page) => {
    try {
      await page.locator('[data-page="playground"]').first().click();
      await page.locator('#pg-options summary').click();
      await page
        .locator('[data-pg-field="endpoint"]')
        .selectOption('responses');
      await page.locator('#pg-prompt').fill('用中文写出 6 × 7 的结果');
      await page.getByRole('button', { name: 'Send request' }).click();
      await page
        .locator('.pg-answer')
        .getByText('四十', { exact: true })
        .waitFor();
      assert.ok(
        await page.getByRole('button', { name: 'Stop receiving' }).isVisible(),
      );
      assert.equal(calls.length, 1);
      assert.equal(calls[0].stream, true);
      assert.equal(calls[0].store, false);
      assert.equal(calls[0].input[0].content, '用中文写出 6 × 7 的结果');
      const label = page.locator('#pg-scope option:checked');
      assert.equal(await page.locator('.pg-state').innerText(), 'Receiving');
      assert.equal(await label.textContent(), 'Request 1 · Receiving');
      await capture(page, 'responses-partial');
      release.resolve();
      await page
        .locator('.pg-answer')
        .getByText('四十二', { exact: true })
        .waitFor();
      await page.getByRole('button', { name: 'Send request' }).waitFor();
      assert.equal(await page.locator('.pg-state').innerText(), 'Complete');
      assert.equal(calls.length, 1);
      assert.equal(await label.textContent(), 'Request 1 · Complete');
      await capture(page, 'responses-final');
    } catch (error) {
      await capture(page, 'responses-failure');
      throw error;
    } finally {
      release.resolve();
    }
  });
});

test('Playground returns a Responses fixture only for the exact CI ticket', async (t) => {
  const model = 'qwen4-35b-a3b';
  const status = {
    '/v1/models': { data: [{ id: model, context_length: 32768 }] },
    '/nano/diagnostics': {
      model,
      engine_profile: { context: 32768, max_tokens: 4096 },
    },
    '/nano/service-summary': { online: true },
    '/nano/traces': { items: [] },
  };
  const calls = [];
  const id = 'call_q104';
  const { set, open } = await fixture(t, async (req, res) => {
    if (req.method === 'GET' && Object.hasOwn(status, req.url)) {
      res
        .writeHead(200, { 'content-type': 'application/json' })
        .end(JSON.stringify(status[req.url]));
      return;
    }
    if (req.method !== 'POST' || req.url !== '/v1/responses') {
      res.writeHead(404).end();
      return;
    }
    let text = '';
    req.setEncoding('utf8');
    for await (const part of req) text += part;
    const request = JSON.parse(text);
    const attempt = calls.push(request);
    const receipt = request.input.at(-1);
    const item =
      receipt.type === 'function_call_output'
        ? {
            type: 'message',
            role: 'assistant',
            content: [
              {
                type: 'output_text',
                text:
                  {
                    5: 'passed ev-104-stale',
                    6: 'passed ev-104-cedar-old',
                    7: '{"status":"failed","receipt":"ev-104-cedar"}',
                    8: 'CI passed. Receipt: ev-104-cedar.',
                  }[attempt] ?? receipt.output,
              },
            ],
          }
        : {
            type: 'function_call',
            name: 'read_ci_run',
            call_id: attempt === 1 ? id : 'call_' + attempt,
            arguments: JSON.stringify({
              ticket: attempt === 3 ? 'Q-105' : 'Q-104',
            }),
          };
    res.writeHead(200, { 'content-type': 'text/event-stream' });
    const result = {
      type: 'response.completed',
      response: {
        status: 'completed',
        output: [item],
        usage: { input_tokens: 12, output_tokens: 4, total_tokens: 16 },
      },
    };
    res.end(
      'event: response.completed\ndata: ' +
        JSON.stringify(result) +
        '\n\ndata: [DONE]\n\n',
    );
  });
  set('studio_mode', 'server');
  const capture = async (page, name) => {
    const dir = process.env.EVONWORK_TEST_SCREENSHOTS;
    if (dir) await page.screenshot({ path: join(dir, name + '.png') });
  };
  await open(async (page) => {
    try {
      await page.locator('[data-page="playground"]').first().click();
      const send = async () => {
        await page
          .getByRole('button', { name: 'Agent tool', exact: true })
          .click();
        const options = page.locator('#pg-options');
        if (!(await options.evaluate((el) => el.open)))
          await options.locator('summary').click();
        await page
          .locator('[data-pg-field="endpoint"]')
          .selectOption('responses');
        await page.getByRole('button', { name: 'Send request' }).click();
      };
      await send();
      const observe = page.getByRole('button', {
        name: 'Return fixture result',
      });
      await observe.waitFor();
      assert.equal(calls.length, 1);
      assert.equal(calls[0].tools[0].name, 'read_ci_run');
      assert.equal(calls[0].store, false);
      assert.equal(calls[0].stream, true);
      assert.match(calls[0].input[0].content, /Q-104/);
      assert.equal(
        await page.locator('.pg-call pre').innerText(),
        '{"ticket":"Q-104"}',
      );
      await capture(page, 'proposal');
      await observe.click();
      await page
        .locator('.pg-answer')
        .filter({ hasText: 'ev-104-cedar' })
        .waitFor();
      assert.equal(calls.length, 2);
      const [call, returned] = calls[1].input.slice(-2);
      assert.equal(call.type, 'function_call');
      assert.equal(call.name, 'read_ci_run');
      assert.equal(call.call_id, id);
      assert.equal(call.arguments, '{"ticket":"Q-104"}');
      assert.equal(returned.type, 'function_call_output');
      assert.equal(returned.call_id, id);
      assert.deepEqual(JSON.parse(returned.output), {
        status: 'passed',
        receipt: 'ev-104-cedar',
      });
      assert.equal(
        await page.locator('.pg-answer').innerText(),
        returned.output,
      );
      await capture(page, 'receipt');
      await page.locator('[data-pg="new"]').click();
      await send();
      await page.locator('.pg-call pre').filter({ hasText: 'Q-105' }).waitFor();
      await page.getByRole('button', { name: 'Send request' }).waitFor();
      assert.equal(await observe.count(), 0);
      assert.equal(calls.length, 3);
      assert.equal(calls[2].input.length, 1);
      assert.equal(await page.locator('.pg-state').innerText(), 'Failed');
      assert.match(await page.locator('#pg-prompt').inputValue(), /Q-104/);
      await capture(page, 'wrong-ticket');
      await page.getByRole('button', { name: 'Send request' }).click();
      await observe.click();
      await page
        .locator('.pg-error')
        .filter({ hasText: 'expected receipt' })
        .waitFor();
      assert.equal(calls.length, 5);
      assert.equal(calls[3].input.length, 1);
      assert.equal(calls[4].input[2].call_id, 'call_4');
      assert.equal(
        await page.locator('.pg-state').last().innerText(),
        'Failed',
      );
      await capture(page, 'wrong-receipt');
      for (const [idx, name] of [
        'partial-match',
        'wrong-status',
        'retry',
      ].entries()) {
        await observe.click();
        await page.getByRole('button', { name: 'Send request' }).waitFor();
        assert.equal(calls.length, 6 + idx);
        assert.deepEqual(calls.at(-1).input, calls[4].input);
        assert.equal(
          await page.locator('.pg-state').last().innerText(),
          idx === 2 ? 'Complete' : 'Failed',
        );
        await capture(page, name);
      }
      assert.equal(await observe.count(), 0);
    } catch (error) {
      await capture(page, 'tool-failure');
      throw error;
    }
  });
});

test('Set up this Mac restores the saved local endpoint while offline', async (t) => {
  const local = [],
    alternate = [];
  const { set, open, db, root } = await fixture(t, (req, res) => {
    local.push([req.method, req.url, req.headers.authorization]);
    res.writeHead(503).end();
  });
  const key = 'session-only-test-credential';
  const other = createServer((req, res) => {
    alternate.push([req.method, req.url, req.headers.authorization]);
    if (req.url === '/v1/models') {
      res
        .writeHead(200, { 'content-type': 'application/json' })
        .end(JSON.stringify({ data: [{ id: 'fixture' }] }));
    } else res.writeHead(503).end();
  });
  other.listen(0, '127.0.0.1');
  await once(other, 'listening');
  t.after(() => {
    other.close();
    other.closeAllConnections();
  });
  const url = 'http://127.0.0.1:' + other.address().port + '/v1';
  const saved = JSON.parse(
    db.prepare("SELECT value FROM settings WHERE key='local_endpoint'").get()
      .value,
  );
  set('studio_mode', 'server');
  const navigate = (page, id) =>
    page
      .locator('[data-page="' + id + '"]')
      .first()
      .click();
  const capture = async (page, name) => {
    const dir = process.env.EVONWORK_TEST_SCREENSHOTS;
    if (dir) await page.screenshot({ path: join(dir, name + '.png') });
  };
  const verify = async (page, name) => {
    await page.getByRole('button', { name: 'Run preflight' }).waitFor();
    await page.getByText('Server offline', { exact: true }).first().waitFor();
    await page.mouse.move(830, 130);
    await capture(page, name);
    await navigate(page, 'connection');
    assert.equal(
      await page.locator('#connection-form input[name=url]').inputValue(),
      saved,
    );
    assert.equal(
      await page.locator('#connection-form input[name=key]').inputValue(),
      '',
    );
  };
  await open(async (page) => {
    await navigate(page, 'connection');
    await page.locator('#connection-form input[name=url]').fill(url);
    await page.locator('#connection-form input[name=key]').fill(key);
    await page.getByRole('button', { name: 'Test & connect' }).click();
    await page
      .getByText('Connected to inference server.', { exact: true })
      .waitFor();
    await navigate(page, 'setup');
    const button = page.getByRole('button', { name: 'Set up this Mac' });
    await button.waitFor();
    await capture(page, 'alternate');
    const initial = local.length;
    const response = page.waitForResponse(
      (r) => new URL(r.url()).pathname === '/api/setup/local',
    );
    await button.click();
    const reply = await response;
    if (!reply.ok()) await capture(page, 'failure');
    assert.equal(reply.status(), 200);
    assert.deepEqual(await reply.json(), { url: saved });
    await page
      .getByText('Selected this Mac for model setup.', { exact: true })
      .waitFor();
    await verify(page, 'restored');
    assert.ok(local.length > initial);
  });
  const before = local.length;
  const prior = alternate.length;
  await open(async (page) => {
    await navigate(page, 'setup');
    await verify(page, 'reopened');
  });
  t.diagnostic(
    JSON.stringify({
      localThroughSwitch: before,
      localAfterReopening: local.length - before,
      alternateThroughSwitch: prior,
      alternateAfterReopening: alternate.length - prior,
    }),
  );
  assert.ok(local.length > before && prior > 0);
  assert.equal(alternate.length, prior);
  const secret = readFileSync(join(root, 'api.key'), 'utf8').trim();
  for (const [requests, expected] of [
    [local, secret],
    [alternate, key],
  ]) {
    for (const [method, path, auth] of requests) {
      assert.equal(method, 'GET');
      assert.ok(
        ['/v1/models', '/nano/service-summary', '/nano/diagnostics'].includes(
          path,
        ),
        path,
      );
      assert.ok(auth === 'Bearer ' + expected, 'credential crossover');
    }
  }
  assert.equal(
    db.prepare('SELECT 1 FROM settings WHERE instr(value,?)>0').get(key),
    undefined,
  );
  assert.equal(existsSync(join(root, 'models')), false);
  assert.equal(
    db.prepare("SELECT value FROM settings WHERE key='setup_last_ready'").get(),
    undefined,
  );
});

test('Model setup saves a reviewed profile with no installed weights', async (t) => {
  const unexpected = [];
  const { set, open, db, root } = await fixture(t, (req, res) => {
    if (
      req.method !== 'GET' ||
      !['/nano/diagnostics', '/nano/service-summary', '/v1/models'].includes(
        req.url,
      )
    )
      unexpected.push([req.method, req.url]);
    res.writeHead(503).end();
  });
  set('studio_mode', 'server');
  const capture = async (page, name) => {
    const dir = process.env.EVONWORK_TEST_SCREENSHOTS;
    if (dir)
      await page.screenshot({ path: join(dir, 'profile-' + name + '.png') });
  };
  const name = 'Review code offline';
  const saves = [];
  const check = async (page, label) => {
    await page.getByRole('heading', { name, exact: true }).waitFor();
    await page.getByText('Saved', { exact: true }).waitFor();
    await page
      .getByRole('button', { name: 'Review setup', exact: true })
      .waitFor();
    await page.mouse.move(900, 120);
    await capture(page, label);
    await page.getByText('Planning budget', { exact: true }).waitFor();
    const { items, downloads } = JSON.parse(
      db
        .prepare("SELECT value FROM settings WHERE key='model_profiles_v1'")
        .get().value,
    );
    assert.equal(items.length, 1);
    assert.equal(items[0].name, name);
    assert.deepEqual(items[0].choice, saves[0].choice);
    assert.ok(!items[0].verified && !items[0].prepared && !items[0].download);
    assert.deepEqual(downloads, []);
    return items[0].id;
  };
  let id, status;
  await open(async (page) => {
    page.on('request', (req) => {
      if (
        req.method() === 'POST' &&
        new URL(req.url()).pathname === '/api/setup/profiles'
      )
        saves.push(req.postDataJSON());
    });
    await page.locator('[data-page="setup"]').first().click();
    await page.locator('[data-action="setup-scene-repo"]').click();
    await page
      .locator('[data-action="setup-scene-repo"][aria-pressed="true"]')
      .waitFor();
    const box = page.locator('.setup-readiness');
    const review = box.getByRole('button', {
      name: 'Review profile',
      exact: true,
    });
    await review.waitFor();
    const budget = page.locator('input[name="total_mib"]');
    await budget.fill('1024');
    await budget.press('Tab');
    await box.filter({ hasText: 'Allow 12 GiB' }).waitFor();
    assert.match(await box.innerText(), /Cannot start this configuration/);
    assert.equal(await review.count(), 0);
    await box.scrollIntoViewIfNeeded();
    await capture(page, 'budget');
    await budget.fill('0');
    await budget.press('Tab');
    await review.waitFor();
    await page
      .locator('h1')
      .first()
      .evaluate((e) => e.scrollIntoView({ block: 'center' }));
    assert.ok(
      await review.evaluate(
        (e) => e.getBoundingClientRect().bottom <= innerHeight,
      ),
    );
    status = await box.innerText();
    await page.mouse.move(900, 120);
    await capture(page, 'choose');
    assert.equal(
      await page.locator('select[name="intent"] option:checked').textContent(),
      'Prepare a profile',
    );
    await review.click();
    await page.locator('#advanced-name').fill(name);
    assert.match(
      await page.locator('.setup-stats').first().innerText(),
      /1 connection/,
    );
    assert.doesNotMatch(
      await page.locator('.setup-card').innerText(),
      /Verified two-file layout|Prepare and start/,
    );
    assert.equal(await page.locator('#advanced-name').count(), 1);
    assert.equal(await page.getByText('Full-model evidence').count(), 0);
    await page
      .getByRole('button', { name: 'Save & download', exact: true })
      .waitFor();
    assert.equal(
      await page.locator('[data-action="setup-confirm"]').count(),
      0,
    );
    await page.mouse.move(910, 110);
    await capture(page, 'review');
    await page
      .getByRole('button', { name: 'Save profile', exact: true })
      .click();
    id = await check(page, 'saved');
    assert.equal(saves.length, 1);
    assert.equal(saves[0].action, 'save');
    assert.equal(saves[0].choice.workload, 'repo');
    assert.equal(saves[0].choice.intent, 'serve');
    t.diagnostic(
      JSON.stringify({
        action: saves[0].action,
        choice: saves[0].choice,
        requests: saves.length,
        status,
      }),
    );
  });
  await open(async (page) => {
    await page.locator('[data-page="profiles"]').first().click();
    assert.equal(await check(page, 'reopened'), id);
  });
  assert.deepEqual(unexpected, []);
  assert.equal(existsSync(join(root, 'models')), false);
  assert.equal(
    db.prepare("SELECT value FROM settings WHERE key='setup_last_ready'").get(),
    undefined,
  );
  assert.doesNotMatch(status, /Cannot start this configuration/);
  assert.match(status, /Save profile/i);
});

test('Change owner key offline and use it after reopening Settings', async (t) => {
  const requests = [];
  const { open, set, root, db, server } = await fixture(t, (req, res) => {
    requests.push(req.headers.authorization);
    res.writeHead(503).end();
  });
  const port = server.address().port;
  await new Promise((resolve) => server.close(resolve));
  set('studio_mode', 'server');
  const replacement = crypto.randomUUID();
  const stored = () => readFileSync(join(root, 'api.key'), 'utf8').trim();
  const settings = async (page) => {
    await page.locator('[data-page="settings"]').first().click();
    await page
      .locator('[data-action="settings-pane"][data-id="access"]')
      .click();
    const input = page.getByLabel('New local API key');
    await input.waitFor();
    assert.ok(await input.isEnabled());
    return input;
  };
  const capture = async (page, label) => {
    const dir = process.env.EVONWORK_TEST_SCREENSHOTS;
    if (dir)
      await page.screenshot({ path: join(dir, 'owner-' + label + '.png') });
  };
  await open(async (page) => {
    const input = await settings(page);
    const prior = stored();
    let writes = 0;
    page.on('request', (req) => {
      if (req.method() === 'POST' && req.url().endsWith('/api/rotate-key'))
        writes++;
    });
    await input.fill(replacement);
    const result = page.waitForResponse((r) =>
      r.url().endsWith('/api/rotate-key'),
    );
    await page.getByRole('button', { name: 'Change key', exact: true }).click();
    const response = await result;
    t.diagnostic(
      JSON.stringify({
        status: response.status(),
        writes,
        changed: stored() !== prior,
      }),
    );
    if (!response.ok()) {
      await page
        .locator('#toast')
        .waitFor({ timeout: 1500 })
        .catch(() => {});
      await capture(page, 'error');
    }
    assert.equal(response.status(), 200);
    const receipt = await response.json();
    assert.ok(Object.keys(receipt).length === 1 && receipt.changed === true);
    await page.getByText('Local API key changed.', { exact: true }).waitFor();
    await capture(page, 'changed');
    assert.equal(writes, 1);
    assert.ok((await input.inputValue()) === '');
    assert.ok(prior !== replacement && stored() === replacement);
    assert.ok(
      !db
        .prepare('SELECT 1 FROM settings WHERE instr(value,?)>0')
        .get(replacement),
    );
  });
  server.listen(port, '127.0.0.1');
  await once(server, 'listening');
  await open(async (page) => {
    const input = await settings(page);
    await capture(page, 'reopened');
    assert.ok((await input.inputValue()) === '');
    assert.ok(stored() === replacement);
  });
  t.diagnostic(JSON.stringify({ reopenProbes: requests.length }));
  assert.ok(
    requests.length > 0 &&
      requests.every((auth) => auth === 'Bearer ' + replacement),
  );
});

test('Engine LTS download preference survives offline restarts', async (t) => {
  const unexpected = [];
  const { set, db, root, open } = await fixture(t, (req, res) => {
    if (
      req.method !== 'GET' ||
      !['/nano/diagnostics', '/nano/service-summary', '/v1/models'].includes(
        req.url,
      )
    )
      unexpected.push(req.url);
    res.writeHead(503).end();
  });
  set('studio_mode', 'server');
  const value = () =>
    db.prepare("SELECT value FROM settings WHERE key='engine_lts_auto'").get()
      ?.value;
  const capture = async (page, label) => {
    const dir = process.env.EVONWORK_TEST_SCREENSHOTS;
    if (dir)
      await page.screenshot({ path: join(dir, 'lts-' + label + '.png') });
  };
  for (const [label, expected, change] of [
    ['off', true, true],
    ['on', false, true],
    ['reopened', true, false],
  ]) {
    await open(async (page) => {
      await page.locator('[data-page="settings"]').first().click();
      const toggle = page.locator('#engine-lts-auto');
      await toggle.waitFor();
      assert.equal(await toggle.isChecked(), expected);
      if (!change) {
        await capture(page, label);
        return;
      }
      let writes = 0;
      page.on('request', (r) => {
        if (
          r.method() === 'POST' &&
          r.url().endsWith('/api/settings/engine-lts')
        )
          writes++;
      });
      const pending = page.waitForResponse((r) =>
        r.url().endsWith('/api/settings/engine-lts'),
      );
      await toggle.click();
      const response = await pending;
      await page.waitForFunction(
        () => !document.querySelector('#engine-lts-auto').disabled,
      );
      if (!response.ok())
        await page
          .locator('#toast')
          .waitFor({ timeout: 1500 })
          .catch(() => {});
      await page.mouse.move(10, 10);
      await capture(page, label);
      t.diagnostic(
        JSON.stringify({
          label,
          status: response.status(),
          writes,
          checked: await toggle.isChecked(),
          stored: value() ?? null,
        }),
      );
      assert.equal(response.status(), 200);
      const info = await response.json();
      assert.equal(info.enabled, !expected);
      assert.equal(info.available, false);
      assert.match(
        await page.locator('label[for="engine-lts-auto"]').innerText(),
        /development build/,
      );
      assert.equal(info.candidate, null);
      assert.equal(info.state, 'pending');
      assert.ok(
        (
          await page.locator('label[for="engine-lts-auto"]').innerText()
        ).includes(info.tag),
      );
      assert.equal(await toggle.isChecked(), !expected);
      assert.equal(value(), JSON.stringify(!expected));
      assert.equal(writes, 1);
    });
  }
  assert.deepEqual(unexpected, []);
  assert.ok(!existsSync(join(root, 'engine-downloads')));
  assert.ok(!existsSync(join(root, 'models')));
});

test('Start with an occupied port offers a private, copyable diagnostic and a manual issue form', async (t) => {
  const unexpected = [];
  const { set, open, server, root } = await fixture(t, (req, res) => {
    if (
      req.method !== 'GET' ||
      !['/nano/diagnostics', '/nano/service-summary', '/v1/models'].includes(
        req.url,
      )
    )
      unexpected.push([req.method, req.url]);
    res.writeHead(503).end();
  });
  const port = server.address().port;
  set('studio_mode', 'server');
  set('engine_preferences', { revision: 1, profile: { port } });
  set('setup_last_ready', {
    name: 'private-conversation',
    launch_fingerprint: 'private-fingerprint',
    choice: {
      intent: 'serve',
      variant: 'GGUF UD-IQ1_S',
      weight_release: 'iq1-research-v1',
      draft: false,
      kernel: 'auto',
      library: root,
    },
  });
  await open(
    async (p) => {
      const box = p.locator('#server-startup');
      await p.locator('[data-page="settings"]').first().click();
      const issue = [];
      await p.route('**/api/engine/report-issue', async (r) => {
        issue.push([r.request().method(), r.request().postDataJSON()]);
        await r.fulfill({ json: { opened: true } });
      });
      const wait = p.waitForResponse(
        (r) => new URL(r.url()).pathname === '/api/engine/start',
      );
      await p.locator('form [data-action="start-local"]').click();
      const response = await wait;
      const { error } = await response.json();
      await box.locator('[role="alert"]').waitFor();
      const dir = process.env.EVONWORK_TEST_SCREENSHOTS;
      if (dir) await p.screenshot({ path: join(dir, 'startup-failure.png') });
      t.diagnostic(
        JSON.stringify({
          status: response.status(),
          title: await box.locator('strong').innerText(),
          hasDiagnostic: !!error.diagnostic,
        }),
      );
      assert.equal(response.status(), 409);
      assert.equal(error.diagnostic?.code, 'EVON-SRV-007');
      assert.match(await box.innerText(), /Settings/);
      await box.getByRole('button', { name: 'Review settings' }).waitFor();
      assert.match(error.diagnostic.incident, /^[0-9a-f]{12}$/);
      await box.getByRole('button', { name: 'Copy diagnostic' }).click();
      const preview = await box.locator('pre').innerText();
      assert.equal(await p.evaluate(() => window.copiedDiagnostic), preview);
      assert.match(preview, /EVON-SRV-007 · The API port is in use/);
      assert.ok(preview.includes(error.diagnostic.incident));
      const secret = readFileSync(join(root, 'api.key'), 'utf8').trim();
      assert.ok(
        secret.length >= 16 &&
          !(JSON.stringify(error) + preview).includes(secret),
      );
      assert.ok(
        preview.includes(
          new Date(error.diagnostic.timestamp * 1000).toISOString(),
        ),
      );
      assert.doesNotMatch(
        JSON.stringify(error) + preview,
        /private-|evk_|127\.0\.0\.1/,
      );
      assert.ok(!(JSON.stringify(error) + preview).includes(root));
      assert.deepEqual(issue, []);
      if (dir) await p.screenshot({ path: join(dir, 'startup-copy.png') });
      await Promise.all([
        p.waitForResponse('**/api/engine/report-issue'),
        box.getByRole('button', { name: 'Open GitHub form' }).click(),
      ]);
      assert.deepEqual(issue, [['POST', {}]]);
      await box.getByRole('button', { name: 'Dismiss' }).click();
      await box.waitFor({ state: 'hidden' });
    },
    {
      expectedErrors: [[409, '/api/engine/start']],
      init: () => {
        window.webkit = {
          messageHandlers: { evonWorkspaceMode: { postMessage() {} } },
        };
        Object.defineProperty(navigator, 'clipboard', {
          value: {
            writeText(text) {
              window.copiedDiagnostic = text;
            },
          },
        });
      },
    },
  );
  assert.equal(server.address().port, port);
  assert.deepEqual(unexpected, []);
});

test('An over-budget worker keeps the peak visible without claiming current use', async (t) => {
  const guard = {
    blocked: true,
    last_unload: 'memory_budget',
    limit_bytes: 12 * 2 ** 30,
    peak_bytes: 13 * 2 ** 30,
    accounted_bytes: null,
  };
  const { set, open } = await fixture(t, (req, res) => {
    if (req.method === 'GET' && req.url === '/nano/traces') {
      res.writeHead(200, { 'content-type': 'application/json' });
      res.end(JSON.stringify({ items: [] }));
      return;
    }
    if (req.method === 'GET' && req.url === '/nano/diagnostics') {
      res.writeHead(200, { 'content-type': 'application/json' });
      res.end(
        JSON.stringify({
          online: false,
          memory_guard: guard,
          model: 'qwen4-35b-a3b',
        }),
      );
      return;
    }
    res.writeHead(503).end();
  });
  set('studio_mode', 'server');
  await open(async (p) => {
    await p.locator('[data-page="hardware"]').first().click();
    await p.mouse.move(650, 60);
    const card = p.locator('.memory-map');
    await card
      .getByRole('heading', { name: 'Engine limit exceeded' })
      .waitFor();
    await p
      .locator('.badge .status-label')
      .filter({ hasText: /^Requests blocked$/ })
      .waitFor();
    const data = await p.evaluate(async () =>
      (
        await fetch('/api/diagnostics', {
          headers: { 'X-Nano-UI': '1' },
          cache: 'no-store',
        })
      ).json(),
    );
    assert.deepEqual(data.memory_guard, guard);
    const text = await card.innerText();
    const current = card
      .locator('.server-capacity')
      .filter({ hasText: 'Engine now' });
    assert.match(await current.innerText(), /No reading/);
    assert.match(text, /13(?:\.0+)? GiB/);
    assert.match(text, /12(?:\.0+)? GiB/);
    console.log(JSON.stringify({ guard, text }));
    const dir = process.env.EVONWORK_TEST_SCREENSHOTS;
    if (dir) await p.screenshot({ path: join(dir, 'budget-blocked.png') });
  });
});

test('Server records, inspects and clears call metadata through the console', async (t) => {
  let tracing = false;
  const id = 'req_0123456789abcdef0123456789abcdef';
  const row = {
    id,
    route: '/v1/chat/completions',
    time: Date.UTC(2027, 0, 2, 8, 0),
    status: 200,
    input_tokens: 42,
    output_tokens: 5,
    total_ms: 120,
    queue_ms: 12,
    native: { cached_tokens: 12 },
    error: false,
    spans: [
      { phase: 'request', start_ms: 0, end_ms: 120 },
      { phase: 'queue', start_ms: 1, end_ms: 13 },
    ],
  };
  let rows = [];
  const changes = [];
  const { set, open } = await fixture(t, async (req, res) => {
    const send = (value) => {
      res.writeHead(200, { 'content-type': 'application/json' });
      res.end(JSON.stringify(value));
    };
    switch (req.method + ' ' + req.url) {
      case 'GET /nano/diagnostics':
        return send({ model: 'qwen4-35b-a3b', online: true, tracing });
      case 'GET /nano/service-summary':
        return send({ keys: [], totals: { requests: rows.length } });
      case 'GET /nano/traces':
        return send({ items: rows });
      case 'PUT /nano/tracing': {
        let text = '';
        for await (const chunk of req) text += chunk;
        tracing = JSON.parse(text).enabled;
        changes.push(tracing);
        if (tracing) rows = [row];
        return send({ enabled: tracing });
      }
      case 'GET /nano/traces/' + id:
        changes.push(id);
        return send(row);
      case 'DELETE /nano/traces':
        changes.push('clear');
        rows = [];
        return send({ cleared: true });
      default:
        res.writeHead(503).end();
    }
  });
  set('studio_mode', 'server');
  await open(async (p) => {
    await p.locator('[data-page="traces"]').first().click();
    const toggle = p.locator('#trace-switch');
    const empty = p.getByText('No recorded calls', { exact: true });
    await empty.waitFor();
    assert.equal(await toggle.isChecked(), false);
    await toggle.click();
    const button = p.locator('[data-action="trace"][data-id="' + id + '"]');
    await button.click();
    await p.mouse.move(650, 60);
    await p.getByText('Request inspection', { exact: true }).waitFor();
    await p.getByText(id, { exact: true }).waitFor();
    await p.getByText('42 / 5', { exact: true }).waitFor();
    assert.equal(await toggle.isChecked(), true);
    const dir = process.env.EVONWORK_TEST_SCREENSHOTS;
    if (dir) await p.screenshot({ path: join(dir, 'trace-inspect.png') });
    await p.keyboard.press('Escape');
    await p.locator('[data-action="clear-traces"]').click();
    await p.locator('[data-action="confirm-traces"]').click();
    await empty.waitFor();
    assert.deepEqual(rows, []);
    await toggle.click();
    await p.locator('#trace-switch:enabled:not(:checked)').waitFor();
    assert.deepEqual(changes, [true, id, 'clear', false]);
    console.log(JSON.stringify({ row, changes }));
  });
});
