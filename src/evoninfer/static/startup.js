import { html, btn } from './ui.js';

export function pendingStart(s) {
  if (!s.ws.url || s.ws.url !== s.settings?.local_endpoint) return null;
  const status = s.requestingStart || s.localSummary?.startup;
  return status?.state === 'starting' ? status : null;
}

const phases = {
  'Waiting for idle': 'Waiting for active requests to finish',
  'Stopping previous engine': 'Stopping the previous profile',
  'Starting engine': 'Loading the model into memory',
  'Checking engine': 'Checking the local engine',
  'Testing first response': 'Testing a streamed response',
  'Testing agent tools': 'Checking tool calls',
  'Restoring previous profile':
    'Startup failed. Restoring the previous profile',
  Starting: 'Checking the runtime and model files',
};

let clock;
function showProgress(box, status) {
  const title = status.restarting
    ? 'Restarting server'
    : status.switching
      ? 'Switching profile'
      : status.background
        ? 'Starting the background server'
        : 'Starting server';
  const stage =
    phases[status.stage] || status.stage || 'Waiting for the local engine';
  const key = JSON.stringify([title, stage, status.started, status.name]);
  if (box.dataset.incident === key) return;
  const first = !box.querySelector('.startup-progress');
  clearInterval(clock);
  box.dataset.incident = key;
  box.innerHTML = String(
    html` <div class="startup-progress">
      <span class="launch-spinner" aria-hidden="true"></span>
      <div role="status">
        <strong>${title}${status.name ? ' · ' + status.name : ''}</strong>
        <p>${stage}. You can keep working while this finishes.</p>
      </div>
      <span class="launch-elapsed" role="timer"></span>
    </div>`,
  );
  const counter = box.querySelector('.launch-elapsed');
  const start = status.started || Date.now() / 1000;
  const update = () => {
    const elapsed = Math.max(0, Math.floor(Date.now() / 1000 - start));
    counter.textContent =
      Math.floor(elapsed / 60) + ':' + String(elapsed % 60).padStart(2, '0');
  };
  update();
  clock = setInterval(update, 1000);
  if (first) box.scrollIntoView({ block: 'nearest' });
}

// Preserve the preview across polls. Only the displayed fields can be copied.
export function paintStartup(s, nativeMode) {
  const box = document.getElementById('server-startup');
  const local = s.ws.url && s.ws.url === s.settings?.local_endpoint;
  const pending = pendingStart(s);
  const status = pending || s.startupError || s.localSummary?.startup;
  const d = status?.diagnostic;
  box.hidden =
    s.page === 'bot' ||
    !local ||
    (d && d.incident === s.dismissedIncident) ||
    (!d && !pending && !status?.message);
  if (!box.hidden && pending) return showProgress(box, pending);
  clearInterval(clock);
  if (box.hidden) {
    box.replaceChildren();
    delete box.dataset.incident;
    return;
  }
  const key = d?.incident || status.message;
  const retry = Boolean(
    d?.retry_background &&
    status === s.startupError &&
    !s.d.online &&
    s.settings.background?.available &&
    s.settings.background.enabled,
  );
  if (
    box.dataset.incident === key &&
    Boolean(box.querySelector('[data-action="start-local"]')) === retry
  )
    return;
  box.dataset.incident = key;
  if (!d) {
    box.innerHTML = String(
      html`<div role="alert">
          <strong>Couldn’t confirm startup</strong>
          <p>${status.message}</p>
        </div>
        <div class="actions">
          ${btn('Check status', 'refresh-health')}${btn('Manage profiles', 'navigate', null, '', 'profiles')}${btn('Dismiss', 'startup-dismiss')}
        </div>`,
    );
    box.scrollIntoView({ block: 'nearest' });
    return;
  }
  const report = [
    'EvonWork ' +
      s.ws.version +
      (s.ws.build ? ' (build ' + s.ws.build + ')' : ' (development build)'),
    d.code + ' · ' + d.title,
    'Incident ' +
      d.incident +
      ' · ' +
      new Date(d.timestamp * 1000).toISOString(),
    [
      d.os,
      d.chip,
      d.memory_gib && d.memory_gib + ' GiB RAM',
      d.gpu_cores && d.gpu_cores + ' GPU cores',
    ]
      .filter(Boolean)
      .join(' · '),
    [
      d.weights,
      d.context && d.context + ' tokens',
      d.max_tokens && d.max_tokens + ' max output',
      d.effort && d.effort + ' reasoning',
      d.slots && d.slots + (d.slots === 1 ? ' slot' : ' slots'),
      d.budget_mib &&
        (d.budget_mib % 1024 === 0
          ? d.budget_mib / 1024 + ' GiB budget'
          : d.budget_mib + ' MiB budget'),
      typeof d.draft === 'boolean' && (d.draft ? 'Draft on' : 'Draft off'),
    ]
      .filter(Boolean)
      .join(' · '),
    Number.isInteger(d.exit_code) && 'Process exit ' + d.exit_code,
  ]
    .filter(Boolean)
    .join('\n');
  box.innerHTML = String(
    html`<div role="alert">
        <strong>${d.title}</strong> <code>${d.code}</code>
        <p>${d.action}</p>
        ${status.recovery === 'restored' ? html`<p>The previous profile is back online.</p>` : status.recovery === 'failed' ? html`<p>Couldn’t restore the previous profile. Open Profiles to review it.</p>` : ''}
      </div>
      <div class="actions">
        ${retry ? btn('Start engine', 'start-local', 'start', 'primary') : ''}
        ${d.max_tokens || d.review_settings ? btn('Review settings', 'engine-settings', null, '') : btn('Review setup', 'startup-review', null, '')}
        ${btn('Copy diagnostic', 'startup-copy', null, '')}
        ${btn('Report issue…', 'startup-report', null, '')}
        ${btn('Dismiss', 'startup-dismiss', null, '')}
      </div>
      <details>
        <summary>Diagnostic preview</summary>
        <pre tabindex="0">${report}</pre>
        <p>
          Copy the text above and paste it into the public GitHub form. No logs,
          credentials or conversations are attached. You decide what to submit.
        </p>
        ${nativeMode ? btn('Open GitHub form', 'startup-github', null, '') : html`<a href="https://github.com/memorylake-ai/evonwork/issues/new?template=bug.yml" target="_blank" rel="noopener noreferrer">Open GitHub form ↗</a>`}
      </details>`,
  );
  box.scrollIntoView({ block: 'nearest' });
}
