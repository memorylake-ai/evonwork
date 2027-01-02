// Real WebKit click after a rejected background switch in the isolated Rust host.
import assert from 'node:assert/strict';
import { join } from 'node:path';
import { pathToFileURL } from 'node:url';
const { webkit } = await import(
  process.env.PLAYWRIGHT_CORE
    ? pathToFileURL(process.env.PLAYWRIGHT_CORE).href
    : 'playwright-core'
);
const launch = process.env.EVONWORK_FIXTURE_URL;
delete process.env.EVONWORK_FIXTURE_URL;
assert.match(launch, /^http:\/\/127\.0\.0\.1:\d+\/#ticket=/);
const browser = await webkit.launch();
try {
  const page = await browser.newPage({
    viewport: { width: 1300, height: 840 },
  });
  page.setDefaultTimeout(6000);
  const dir = process.env.EVONWORK_TEST_SCREENSHOTS;
  const errors = [];
  let starts = 0;
  page.on('pageerror', (err) => errors.push(err.message));
  const start = (r) =>
    r.method() === 'POST' && r.url().endsWith('/api/engine/start');
  page.on('request', (r) => {
    if (start(r)) starts++;
  });
  await page.addInitScript(() =>
    localStorage.setItem('evon-workspace-guide-v1', 'seen'),
  );
  await page.goto(launch);
  await page.locator('[data-page="setup"]').first().click();
  const job = await page.evaluate(
    async () => (await (await fetch('/api/setup/job')).json()).job,
  );
  assert.equal(job.retry_previous, true);
  assert.equal(job.state, 'failed');
  const retry = page.getByRole('button', {
    name: 'Start previous profile',
    exact: true,
  });
  await retry.waitFor();
  assert.ok(
    await retry.evaluate((el) => {
      const b = el.getBoundingClientRect();
      return el.contains(
        document.elementFromPoint(b.left + b.width / 2, b.top + b.height / 2),
      );
    }),
  );
  assert.equal(starts, 0);
  assert.ok(
    await page
      .getByRole('status')
      .getByText(job.detail, { exact: true })
      .isVisible(),
  );
  if (dir) await page.screenshot({ path: join(dir, 'profile-refusal.png') });
  const pending = page.waitForResponse((r) => start(r.request()));
  const disclosure = page.getByText('Failed startup check', { exact: true });
  await disclosure.click();
  assert.ok(
    await page
      .locator('.setup-report .check-line')
      .getByText(job.detail, { exact: true })
      .isVisible(),
  );
  await disclosure.click();
  await retry.click();
  const response = await pending;
  assert.deepEqual(response.request().postDataJSON(), { retry_switch: job.id });
  assert.equal(response.status(), 200);
  const receipt = await response.json();
  assert.ok(receipt.background && receipt.online && receipt.runtime_id);
  await page.locator('.server-stop').waitFor();
  await retry.waitFor({ state: 'detached' });
  const [live, diag, setup] = await page.evaluate(() =>
    Promise.all(
      ['local-server', 'diagnostics', 'setup/job'].map(async (name) =>
        (await fetch('/api/' + name)).json(),
      ),
    ),
  );
  assert.equal(live.runtime_id, receipt.runtime_id);
  assert.equal(diag.context, 32768);
  assert.equal(setup.job, null);
  await page.locator('[data-page="settings"]').first().click();
  await page.getByText(/Running context.*32,768/).waitFor();
  if (dir) await page.screenshot({ path: join(dir, 'profile-resumed.png') });
  assert.deepEqual(errors, []);
  assert.equal(starts, 1);
  console.log(
    'profile retry click=1 http=200 matched_job=true fresh_online=true context=32768',
  );
} finally {
  await browser.close();
}
