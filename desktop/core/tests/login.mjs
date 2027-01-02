// Runs against the Rust test console with an injected login controller.
import assert from 'node:assert/strict';
import { join } from 'node:path';
import { pathToFileURL } from 'node:url';

const { webkit } = await import(
  process.env.PLAYWRIGHT_CORE
    ? pathToFileURL(process.env.PLAYWRIGHT_CORE).href
    : 'playwright-core'
);
const phase = process.argv[2];
const launch = process.env.EVONWORK_FIXTURE_URL;
delete process.env.EVONWORK_FIXTURE_URL;
assert.match(launch, /^http:\/\/127\.0\.0\.1:\d+\/#ticket=/);
const browser = await webkit.launch();
try {
  const page = await browser.newPage({
    viewport: { width: 1300, height: 840 },
  });
  page.setDefaultTimeout(7000);
  const path = '/api/engine/background';
  const recover = phase === 'recover';
  const start = phase === 'start' || phase === 'relaunch' || recover;
  const restart = phase === 'restart';
  const stop = phase === 'stop' || phase === 'stop-busy';
  const busy = phase === 'busy' || phase === 'stop-busy';
  const target = restart
    ? '/api/engine/restart'
    : start
      ? '/api/engine/start'
      : stop
        ? '/api/local-server'
        : path;
  const running = busy || start || restart;
  const errors = [];
  const dir = process.env.EVONWORK_TEST_SCREENSHOTS;
  let restarts = 0;
  let writes = 0;
  page.on('pageerror', (error) => errors.push(error.message));
  page.on('request', (r) => {
    if (r.method() !== 'POST') return;
    if (r.url().endsWith(target)) writes++;
    if (r.url().endsWith('/api/engine/restart')) restarts++;
  });
  await page.addInitScript(() =>
    localStorage.setItem('evon-workspace-guide-v1', 'seen'),
  );
  await page.goto(launch);
  await page.locator('[data-page="settings"]').first().click();
  const toggle = page.locator('#background-service');
  await toggle.waitFor();
  assert.equal(await toggle.isChecked(), phase !== 'enable');
  const pending = page.waitForResponse(
    (r) => r.request().method() === 'POST' && r.url().endsWith(target),
  );
  let prior;
  if (restart || recover) {
    prior = await page.evaluate(async () =>
      (await fetch('/api/local-server')).json(),
    );
    assert.ok(prior.runtime_id && prior.restart_supported);
  }
  if (recover) {
    const failure = page.waitForResponse(
      (r) =>
        r.request().method() === 'POST' &&
        r.url().endsWith('/api/engine/restart'),
    );
    await page.locator('#restart-engine').click();
    const response = await failure;
    assert.equal(response.status(), 502);
    assert.deepEqual(response.request().postDataJSON(), {
      runtime_id: prior.runtime_id,
      revision: 8,
    });
    const { error } = await response.json();
    assert.equal(error.diagnostic.code, 'EVON-SRV-019');
    assert.match(error.diagnostic.action, /Choose Start engine to retry/);
    const alert = page.locator('#server-startup [role="alert"]');
    await alert.getByText(error.diagnostic.action, { exact: true }).waitFor();
    await page.locator('form [data-action="start-local"]').waitFor();
    assert.equal(await page.locator('.server-stop').count(), 0);
    const job = await page.evaluate(
      async (path) => (await fetch(path)).json(),
      path,
    );
    assert.ok(job.needs_attention && job.loaded && job.enabled);
    assert.equal(writes, 0);
    assert.equal(await toggle.isChecked(), true);
    assert.equal(
      await page.locator('input[name="context"]').inputValue(),
      '65536',
    );
    const retry = page.locator('#server-startup [data-action="start-local"]');
    await retry.waitFor();
    assert.equal(await page.locator('#toast').textContent(), '');
    assert.ok(
      await retry.evaluate((el) => {
        const { left, top, width, height } = el.getBoundingClientRect();
        return el.contains(
          document.elementFromPoint(left + width / 2, top + height / 2),
        );
      }),
    );
    if (dir) await page.screenshot({ path: join(dir, 'login-failed.png') });
    console.log(
      'restart failed http=502 EVON-SRV-019 needs_attention=true automatic_starts=0',
    );
  }
  if (restart) {
    const input = page.locator('input[name="context"]');
    assert.equal(await input.inputValue(), '32768');
    await input.fill('65536');
    await page
      .getByRole('button', { name: 'Save and restart', exact: true })
      .click();
    assert.deepEqual((await pending).request().postDataJSON(), {
      runtime_id: prior.runtime_id,
      revision: 8,
    });
  } else if (start) {
    const launch = page.locator(
      recover
        ? '#server-startup [data-action="start-local"]'
        : 'form [data-action="start-local"]',
    );
    await launch.click();
  } else if (stop) {
    const live = await page.evaluate(async () =>
      (await fetch('/api/local-server')).json(),
    );
    assert.ok(live.runtime_id && live.stop_supported && live.online);
    await page
      .getByRole('button', { name: 'Stop Server', exact: true })
      .click();
    assert.deepEqual((await pending).request().postDataJSON(), {
      action: 'stop',
      runtime_id: live.runtime_id,
    });
  } else await toggle.click();
  const response = await pending;
  const body = await response.json();
  assert.equal(response.status(), busy ? 409 : 200);
  await page.waitForFunction(
    () => document.querySelector('#background-service')?.disabled === false,
  );
  await page.mouse.move(10, 10);
  if (restart) {
    assert.equal(body.online, true);
    assert.equal(body.background, true);
    assert.equal(body.context, 65536);
    assert.notEqual(body.runtime_id, prior.runtime_id);
    await page
      .getByText('Engine restarted · 65,536 tokens.', { exact: true })
      .waitFor();
    await page
      .getByText('Running context · 65,536 tokens', { exact: true })
      .waitFor();
    const live = await page.evaluate(async () =>
      (await fetch('/api/diagnostics')).json(),
    );
    assert.equal(live.runtime_id, body.runtime_id);
    assert.equal(live.context, body.context);
    console.log('restart runtime verified revision=8 context=65536');
  } else if (start) {
    assert.equal(body.background, true);
    assert.equal(body.online, true);
    await page
      .getByText('Background server is ready.', { exact: true })
      .waitFor();
    await page
      .getByText(/Server is running in the background/)
      .first()
      .waitFor();
    const live = await page.evaluate(async () =>
      (await fetch('/api/local-server')).json(),
    );
    assert.ok(
      body.runtime_id && live.runtime_id === body.runtime_id && live.online,
    );
    if (recover) {
      assert.notEqual(body.runtime_id, prior.runtime_id);
      await page
        .getByText('Running context · 65,536 tokens', { exact: true })
        .waitFor();
      assert.equal(await page.locator('#server-startup').isVisible(), false);
      const d = await page.evaluate(async () =>
        (await fetch('/api/diagnostics')).json(),
      );
      assert.equal(d.runtime_id, body.runtime_id);
      assert.equal(d.context, 65536);
      console.log(
        'retry same page runtime verified revision=8 context=65536 incident cleared',
      );
    }
    console.log('quick start runtime verified');
  } else if (busy) {
    assert.equal(body.error.message, 'Wait for active requests to finish.');
    await page
      .getByText(body.error.message, { exact: false })
      .first()
      .waitFor();
  } else {
    if (stop) {
      assert.deepEqual(body, { stopped: true });
      await page.getByText('Local Server stopped.', { exact: true }).waitFor();
      await page.locator('form [data-action="start-local"]').waitFor();
      assert.equal(await page.locator('.server-stop').count(), 0);
    } else {
      assert.equal(body.enabled, phase === 'enable');
      assert.equal(body.installed, false);
      assert.equal(body.loaded, false);
    }
  }
  const label = await page
    .locator('label[for="background-service"]')
    .innerText();
  assert.match(
    label,
    running
      ? /Server is running in the background/
      : /Applies at the next start/,
  );
  assert.equal(await page.getByText(/needs an engine update/).count(), 0);
  await toggle.scrollIntoViewIfNeeded();
  assert.equal(restarts, restart || recover ? 1 : 0);
  if (dir)
    await page.screenshot({ path: join(dir, 'login-' + phase + '.png') });
  const checked = await toggle.isChecked();
  const verified = await page.evaluate(
    async (path) => (await fetch(path)).json(),
    path,
  );
  console.log(
    JSON.stringify({
      phase,
      status: response.status(),
      writes,
      checked,
      verified,
    }),
  );
  assert.equal(checked, phase !== 'disable');
  assert.equal(verified.enabled, checked);
  assert.equal(verified.loaded, running);
  assert.equal(verified.installed, running);
  assert.equal('pid' in verified, false);
  assert.equal(writes, 1);
  assert.deepEqual(errors, []);
} finally {
  await browser.close();
}
