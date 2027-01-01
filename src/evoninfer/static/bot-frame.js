const frame = document.querySelector('iframe');
const destination = new URL(frame.src).origin;
function appearance() {
  const data = parent.document.documentElement.dataset;
  frame.contentWindow.postMessage(
    {
      type: 'evoninfer-appearance',
      local: data.inference === 'local',
      tone: data.tone,
      material: data.material,
    },
    destination,
  );
}
new MutationObserver(appearance).observe(parent.document.documentElement, {
  attributes: true,
  attributeFilter: ['data-tone', 'data-material', 'data-inference'],
});

window.addEventListener('message', (e) => {
  if (
    e.origin === destination &&
    e.source === frame.contentWindow &&
    (e.data === 'evonwork-show-permissions' ||
      e.data?.type === 'evonwork-show-permissions')
  )
    parent.postMessage(
      { type: 'evonwork-show-permissions', site: e.data.site },
      location.origin,
    );
  if (
    e.origin === location.origin &&
    e.source === parent &&
    e.data === 'evoninfer-sidebar'
  )
    frame.contentWindow.postMessage({ type: 'evoninfer-sidebar' }, destination);
});

// A one-use private port keeps drafts off the window message bus. The outer
// frame is same-origin. The inner origin is fixed by /bot/frame and its CSP.
// A cached child can finish before this deferred script executes. The
// wrapper load waits for both the script and the initial child document.
window.addEventListener(
  'load',
  () => {
    appearance();
    frame.addEventListener('load', appearance);
    const { port1, port2 } = new MessageChannel();
    window.frameElement?.dispatchEvent(
      new CustomEvent('work-channel', { detail: port1 }),
    );
    frame.contentWindow.postMessage({ type: 'evonwork-entry' }, destination, [
      port2,
    ]);
  },
  { once: true },
);
