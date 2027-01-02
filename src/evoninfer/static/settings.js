import { html, icon, heading, btn, bytes, date } from './ui.js';
import { connection } from './views.js';

const panes = [
  ['engine', 'cpu', 'Engine'],
  ['memory', 'memory', 'Memory & cache'],
  ['access', 'plug', 'Access'],
  ['recording', 'trace', 'Recording'],
  ['appearance', 'appearance', 'Appearance'],
];
const controls = {
  port: ['API port', 'Loopback listener for the local engine.', 1, 65535],
  context: [
    'Context window',
    'Shared by messages, tool definitions and the reply. Allow 32,768 or more for Standard mode in Work.',
    128,
    1048576,
  ],
  max_tokens: [
    'Maximum output',
    'Per model call, including reasoning, tool arguments and the answer. Input and output share the context window.',
    1,
    1048575,
  ],
  slots: [
    'Conversation slots',
    'Independent resident conversations sharing one worker.',
    1,
    8,
  ],
  total_mib: [
    'Total engine budget',
    'MiB for the API and model worker. Zero reserves 25% of RAM for other apps.',
    0,
    1048576,
  ],
  metal_limit_mib: [
    'Metal buffer budget',
    'MiB for model buffers. Zero follows the device and total budget.',
    0,
    1048576,
  ],
  hot_mib: [
    'Hot prefix cache',
    'MiB of unified memory. Zero selects the adaptive budget, up to 12 GiB.',
    0,
    65536,
  ],
  disk_mib: [
    'Disk prefix cache',
    'MiB on local storage. Zero disables this tier.',
    0,
    65536,
  ],
  idle_seconds: [
    'Unload when idle',
    'Seconds after the last request. Zero keeps weights resident.',
    0,
    86400,
  ],
};
function localLimits(s) {
  if (s.ws.url !== s.settings?.local_endpoint) return null;
  if (s.d.online && s.d.restart_limits) return s.d.restart_limits;
  return s.settings?.engine_lts && !s.d.online
    ? { min_context: 128, max_context: 65536, slots: 1 }
    : null;
}
export function restartCorrection(s) {
  const limits = localLimits(s);
  if (!limits) return null;
  const p = s.draft || s.settings.profile;
  const context = Math.max(
    limits.min_context,
    Math.min(p.context, limits.max_context),
  );
  if (context === p.context && limits.slots === p.slots) return null;
  return { context, slots: limits.slots };
}

function field(key, p, limits, lts) {
  let [title, hint, min, max] = controls[key];
  if (limits && key === 'context') {
    min = limits.min_context;
    max = limits.max_context;
    hint =
      min === max
        ? 'Fixed by the running GGUF profile. Choose a different profile to change the window.'
        : `Up to ${max.toLocaleString('en-US')} tokens with this profile.`;
  }
  if (lts && key === 'disk_mib') {
    min = 1;
    hint =
      'SSD target in MiB. Work keeps startup snapshots pinned even under storage pressure. Default 12,288 MiB.';
  }
  if (limits && key === 'slots') {
    min = max = limits.slots;
    hint = 'This GGUF profile runs one conversation at a time.';
  }
  return html`<label class="setting-row"
    ><span><b>${title}</b><small>${hint}</small></span
    ><input
      type="number"
      name="${key}"
      min="${min}"
      max="${max}"
      step="1"
      required
      ${min === max ? html`readonly` : ''}
      value="${p[key]}"
  /></label>`;
}
function choose(key, label, hint, choices, p) {
  return html`<label class="setting-row"
    ><span><b>${label}</b><small>${hint}</small></span
    ><select name="${key}">
      ${choices.map((v) => html`<option value="${v}" ${v === p[key] ? html`selected` : ''}>${v}</option>`)}
    </select></label
  >`;
}
export function settings(s) {
  const pref = s.settings;
  if (!pref) return html`<p>Loading settings…</p>`;
  const p = s.draft || pref.profile,
    pane = s.pane,
    local = s.ws.url === pref.local_endpoint,
    backgroundRunning = local && s.d.online && s.d.background_service === true,
    limits = localLimits(s),
    lts =
      local &&
      pref.engine_lts &&
      (!s.d.online || s.d.engine_profile?.engine_provider === 'evonmaxinfer'),
    correction = restartCorrection(s),
    guard = s.d.memory_guard || {};
  const nav = html`<nav class="settings-panes" aria-label="Settings sections">
    ${panes.map(([id, g, label]) => html`<button type="button" data-action="settings-pane" data-id="${id}" aria-pressed="${id === pane}">${icon(g)}${label}</button>`)}
  </nav>`;
  const form =
    pane === 'engine'
      ? html`<div class="actions">
            <h2>Local inference</h2>
            ${btn('Model setup', 'navigate', 'layers', '', 'setup')}
          </div>
          ${local && s.d.context ? html`<p class="settings-hint">Running context · ${s.d.context.toLocaleString('en-US')} tokens</p>` : ''}
          <div class="settings-group">
            ${['port', 'context', 'max_tokens', 'slots'].map((k) => field(k, p, limits))}${choose('effort', 'Reasoning effort', 'Default for requests without an explicit effort.', ['off', 'low', 'high', 'xhigh'], p)}
          </div>
          ${
            local && pref.engine_lts
              ? html`<div class="settings-group">
                  <label class="setting-row" for="engine-lts-auto"
                    ><span
                      ><b>EvonMaxInfer · ${pref.engine_lts.tag}</b>
                      <small
                        >${
                          pref.engine_lts.available === false
                            ? 'Save the automatic download preference. Background downloads are off in this development build.'
                            : 'Download the latest long-term support release from GitHub in the background. The active engine stays unchanged.'
                        }</small
                      >
                      ${pref.engine_lts.candidate ? html`<small>${pref.engine_lts.candidate} downloaded for review</small>` : pref.engine_lts.enabled && pref.engine_lts.state === 'unavailable' ? html`<small>Update check unavailable. You can keep working offline.</small>` : ''} </span
                    ><input
                      type="checkbox"
                      role="switch"
                      id="engine-lts-auto"
                      ${pref.engine_lts.enabled ? html`checked` : ''}
                  /></label>
                </div>`
              : ''
          }
          ${
            local && pref.background?.available
              ? html`<div class="settings-group">
                  <label class="setting-row" for="background-service">
                    <span
                      ><b>Run Server in the background</b
                      ><small
                        >${
                          backgroundRunning
                            ? 'Server is running in the background. Turning this off stops it when idle. Wait for active requests to finish first.'
                            : 'Applies at the next start. Keep the API running after quitting EvonWork, start at login and recover after a crash.'
                        }</small
                      ></span
                    >
                    <input
                      type="checkbox"
                      role="switch"
                      class="switch"
                      id="background-service"
                      ${pref.background.enabled ? 'checked' : ''}
                    />
                  </label>
                </div>`
              : ''
          }`
      : lts
        ? html`<h2>Memory & cache</h2>
            <div class="settings-group">
              ${field('disk_mib', p, limits, true)}${field('idle_seconds', p)}
            </div>
            <p class="settings-hint">
              EvonMaxInfer manages Metal buffers and checkpoints automatically.
              The active core is limited to 12 GiB.
            </p>
            ${btn('View cache usage', 'navigate', 'disk', 'flat', 'hardware')}`
        : html`<h2>Memory policy</h2>
            <div class="settings-group">
              ${['total_mib', 'metal_limit_mib', 'hot_mib', 'disk_mib'].map((k) => field(k, p))}${choose('prefix_first_tokens', 'First prefix checkpoint', 'Later checkpoints use the 2,048-token grid.', [256, 512, 1024, 2048], p)}${field('idle_seconds', p)}
            </div>
            <p class="settings-hint">
              ${guard.limit_bytes ? 'Current engine budget: ' + bytes(guard.limit_bytes) + '. ' : ''}The
              engine checks model buffer allocations and monitors the API and
              worker footprint every 250 ms.
            </p>`;
  let body;
  if (pane === 'appearance')
    body = html`<h2>Workspace appearance</h2>
      <div class="settings-group">
        <label class="setting-row" for="workspace-material">
          <span
            ><b>Control surfaces</b
            ><small
              >Use translucent navigation and toolbars, or choose a solid
              surface. Your system’s accessibility settings take
              priority.</small
            ></span
          >
          <select id="workspace-material">
            <option
              value="system"
              ${pref.material !== 'solid' ? 'selected' : ''}
            >
              Follow system
            </option>
            <option
              value="solid"
              ${pref.material === 'solid' ? 'selected' : ''}
            >
              Solid
            </option>
          </select>
        </label>
        <label class="setting-row"
          ><span
            ><b>Color appearance</b
            ><small>Choose the Refract palette for EvonWork.</small></span
          ><select id="workspace-tone">
            ${[
              ['dark', 'Dark'],
              ['light', 'Light'],
              ['system', 'Follow system'],
            ].map(
              ([v, t]) =>
                html`<option value="${v}" ${v === pref.tone ? 'selected' : ''}>
                  ${t}
                </option>`,
            )}
          </select></label
        >
      </div>`;
  else if (pane === 'access')
    body = html`<h2>Connection & credentials</h2>
      ${connection(s, true)}
      <div class="settings-group">
        <div class="setting-row">
          <span
            ><b>Owner API key</b
            ><small
              >Copy your local credential for SDKs and agent tools.</small
            ></span
          ><button
            class="btn"
            data-action="copy-key"
            ${local ? '' : html`disabled`}
          >
            Copy key
          </button>
        </div>
        <form class="setting-row credential-row" id="key-form">
          <label
            ><b>Change owner key</b
            ><small>Existing API clients will need the new key.</small
            ><input
              aria-label="New local API key"
              type="password"
              name="key"
              minlength="16"
              maxlength="256"
              autocomplete="new-password"
              required
              ${!local || pref.key_managed ? html`disabled` : ''} /></label
          ><button
            class="btn"
            ${!local || pref.key_managed ? html`disabled` : ''}
          >
            Change key
          </button>
        </form>
      </div>
      ${pref.key_managed ? html`<p class="settings-hint">An environment variable manages the owner key.</p>` : ''}
      <h2>Application keys</h2>
      <p class="settings-hint">
        Give each agent or SDK its own inference-only key. Its secret is shown
        once.
      </p>
      <div class="settings-group">
        <form class="setting-row credential-row" id="issue-key-form">
          <label
            ><b>Key name</b
            ><input
              name="name"
              aria-label="Application key name"
              placeholder="e.g. Pi on this Mac"
              maxlength="64"
              required
              ${local ? '' : html`disabled`} /></label
          ><button class="btn primary" ${local ? '' : html`disabled`}>
            Generate key
          </button>
        </form>
        ${(pref.keys || []).map(
          (k) =>
            html`<div class="setting-row">
              <span
                ><b>${k.name}</b
                ><small
                  >Created ${date(k.created)} ·
                  ${k.last_used ? 'Last used ' + date(k.last_used) : 'Never used'}</small
                ></span
              >${btn('Revoke', 'revoke-key', null, 'danger', k.id)}
            </div>`,
        )}
      </div>`;
  else if (pane === 'recording')
    body = html`<h2>Request recording</h2>
      <div class="settings-group">
        <label class="setting-row"
          ><span
            ><b>Record API calls</b
            ><small
              >Save redacted phase timings and token counts on the connected
              engine.</small
            ></span
          ><input
            type="checkbox"
            role="switch"
            id="trace-switch"
            aria-label="Record API calls"
            class="switch"
            ${s.d.tracing ? html`checked` : ''}
            ${!s.d.online || s.d.external ? html`disabled` : ''}
        /></label>
      </div>
      ${btn('Open request traces', 'navigate', 'trace', '', 'traces')}`;
  else
    body = html`<form id="profile-form">
        ${correction ? html`<div class="settings-hint" role="alert">These settings don’t fit the running GGUF profile. ${btn('Use ' + correction.context.toLocaleString('en-US') + ' tokens · 1 slot', 'repair-restart', null, 'soft')}</div>` : ''}
        ${form}
        <div class="profile-actions">
          <span id="save-state" aria-live="polite"
            >${s.restarting ? 'Restarting the local engine…' : s.dirty ? 'Unsaved changes' : 'Saved settings apply at the next engine start.'}</span
          >
          <div class="actions">
            <button
              class="btn"
              type="submit"
              value="save"
              ${s.restarting ? 'disabled' : ''}
            >
              Save settings
            </button>
            ${local && s.d.online && s.d.restart_supported ? html`<button class="btn primary" id="restart-engine" type="submit" value="restart" ${s.restarting ? 'disabled' : ''}>${s.dirty ? 'Save and restart' : 'Restart engine'}</button>` : local && !s.d.online ? btn('Start engine', 'start-local', 'start') : ''}
          </div>
        </div>
        ${local && s.d.online && !backgroundRunning && !s.d.restart_supported ? html`<p class="settings-hint">This running server needs an engine update for in-app restart.</p>` : ''}
      </form>
      ${
        pane === 'memory' && local
          ? html`<div class="settings-group">
              <div class="setting-row">
                <span
                  ><b>Release model memory</b
                  ><small
                    >Unload an idle worker now. The next request reloads
                    it.</small
                  ></span
                >${btn('Unload model', 'unload', null)}
              </div>
            </div>`
          : ''
      }`;
  const identity = s.ws.build
    ? `EvonWork ${s.ws.version} · Build ${s.ws.build}`
    : `EvonWork ${s.ws.version} · Web`;
  return html`${heading('Settings', identity)}
    <div class="settings-layout">
      ${nav}
      <section class="preferences">${body}</section>
    </div>`;
}
