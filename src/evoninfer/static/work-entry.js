import { html, icon } from './ui.js';

// Keep input outside the replaceable launch/status area. Only the authenticated
// workspace may actually submit, via its normal editor and permission checks.
let entry;

export function prepareEntry(root, stage, state, error) {
  const info = state.bot || {};
  const local = state.ws.url === state.settings?.local_endpoint;
  const available =
    local &&
    state.d.online &&
    info.available &&
    !info.conflict &&
    !info.update_required &&
    !info.error &&
    !error;
  if (!available) {
    entry?.interrupt('Work is unavailable. Your message was not sent.');
    return;
  }
  const frame = stage.querySelector('#bot-client');
  if (!entry && !frame) {
    entry = composer(root, stage, state);
  }
  entry?.update(frame);
}

function composer(root, stage, state) {
  const endpoint = state.ws.url;
  const runtime = state.d.runtime_id;
  const panel = document.createElement('section');
  panel.className = 'work-compose';
  panel.innerHTML = String(
    html`<div>
      <h1><img src="/brand.png" width="36" height="36" alt="" />New session</h1>
      <div class="entry-card">
        <textarea
          aria-label="New message"
          placeholder="Message or run a task"
          rows="3"
        ></textarea>
        <div class="entry-tools">
          <span>Default workspace · Workspace Write</span>
          <button class="btn flat" hidden>Continue in Work</button>
          <button class="btn primary" disabled>${icon('arrow')}Send</button>
        </div>
      </div>
      <p role="status">Opening conversations and tools…</p>
    </div>`,
  );
  const input = panel.querySelector('textarea');
  const [other, send] = panel.querySelectorAll('button');
  const status = panel.querySelector('p');
  let frame,
    port,
    timer,
    connected = false,
    composing = false,
    queued = false,
    transferred = false,
    interrupted = false;
  stage.inert = true;
  root.append(panel);
  if (document.activeElement === document.body) input.focus();
  function close() {
    clearTimeout(timer);
    stage.inert = false;
    if (
      connected &&
      !transferred &&
      !interrupted &&
      !root.hidden &&
      document.activeElement === input
    )
      port.postMessage({ focus: true });
    port?.close();
    panel.remove();
    entry = null;
  }
  function interrupt(message) {
    if (!panel.isConnected || interrupted) return;
    if (!input.value && !composing) return close();
    interrupted = true;
    clearTimeout(timer);
    port?.close();
    status.textContent = transferred
      ? 'Check Work before sending again.'
      : message;
    input.readOnly = false;
    if (!root.hidden) input.select();
    send.hidden = true;
    other.hidden = false;
    other.textContent = 'Discard draft';
  }
  function transfer(submit) {
    if (transferred || interrupted || composing || !input.value.trim()) return;
    if (
      document.hidden ||
      root.hidden ||
      state.ws.url !== endpoint ||
      state.d.runtime_id !== runtime ||
      frame !== stage.querySelector('#bot-client')
    ) {
      return interrupt('Workspace changed. Copy your draft to continue.');
    }
    transferred = true;
    input.readOnly = true;
    send.disabled = true;
    other.hidden = true;
    status.textContent = 'Opening your message…';
    timer = setTimeout(() => interrupt(''), 3000);
    port.postMessage({
      text: input.value,
      submit,
      model: state.bot.model,
      expires: Date.now() + 2500,
    });
  }
  function request() {
    if (composing || interrupted || transferred || !input.value.trim()) return;
    if (connected && !queued) return transfer(true);
    queued = !queued;
    input.readOnly = queued;
    send.textContent = queued ? 'Cancel' : 'Send';
    status.textContent = queued
      ? 'Queued for a new session. You can cancel before Work opens.'
      : 'Opening conversations and tools…';
    if (!queued) input.focus();
  }
  function ready() {
    if (composing || interrupted) return;
    if (!input.value) return close();
    if (queued) return transfer(true);
    other.hidden = false;
    status.textContent =
      'Work is ready. Continue in Work to add files or change settings.';
  }
  input.addEventListener('compositionstart', () => {
    composing = true;
  });
  input.addEventListener('compositionend', () => {
    composing = false;
    if (connected) queueMicrotask(ready);
  });
  input.oninput = () => {
    send.disabled = !input.value.trim();
    if (!input.value && connected && !composing && !interrupted) close();
  };
  input.onkeydown = (event) => {
    if (
      interrupted ||
      event.key !== 'Enter' ||
      event.shiftKey ||
      event.isComposing ||
      event.keyCode === 229 ||
      composing ||
      queued
    )
      return;
    event.preventDefault();
    if (!event.repeat) request();
  };
  send.onclick = request;
  other.onclick = () => {
    if (interrupted || !input.value.trim()) close();
    else transfer(false);
  };
  timer = setTimeout(
    () => interrupt('Work took too long. Copy your draft before retrying.'),
    20000,
  );
  function update(next) {
    if (interrupted) return;
    if (
      state.ws.url !== endpoint ||
      state.d.runtime_id !== runtime ||
      (frame && next !== frame)
    )
      return interrupt('Workspace changed. Copy your draft to continue.');
    if (!next || next === frame) return;
    frame = next;

    frame.addEventListener(
      'work-channel',
      (event) => {
        if (!panel.isConnected || interrupted) return;
        port = event.detail;
        port.onmessage = ({ data }) => {
          if (!panel.isConnected || interrupted) return;
          if (data === 'ready' && !connected) {
            connected = true;
            clearTimeout(timer);
            ready();
          } else if (data === 'accepted' && transferred) close();
          else if (data === 'review') {
            transferred = false;
            interrupt(
              'No message sent. Copy your draft and check the open workspace.',
            );
          }
        };
      },
      { once: true },
    );
  }
  return { update, interrupt };
}
