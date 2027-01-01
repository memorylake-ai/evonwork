async function inspectPreview(command) {
  // Executed in a WebKit isolated world. Agent data is supplied as arguments,
  // never interpolated into JavaScript. Refs identify the actual node instance.
  const controls =
    'a[href],button,input:not([type=hidden]),textarea,select,[role=button],[role=tab],[contenteditable=true]';
  const visible = (el) =>
    el.getClientRects().length && getComputedStyle(el).visibility !== 'hidden';
  const describe = (el) =>
    (
      el.getAttribute('aria-label') ||
      el.labels?.[0]?.innerText ||
      el.innerText ||
      el.placeholder ||
      el.title ||
      el.type ||
      el.tagName
    )
      .trim()
      .slice(0, 120);
  // Validate before observing. Never replay an action while settling.
  const target = globalThis.previewRefs?.get(command.ref);
  const el = target?.el;
  if (
    command.ref &&
    (!el?.isConnected ||
      !visible(el) ||
      el.disabled ||
      el.matches(':disabled,[aria-disabled=true]') ||
      el.closest('[aria-busy=true]') ||
      describe(el) !== target.label)
  )
    return { error: 'Read the current controls again.' };

  let candidates;
  let changed = false;
  let lastChange = performance.now();
  const observer = new MutationObserver(() => {
    changed = true;
    candidates = undefined;
    lastChange = performance.now();
  });
  observer.observe(document, {
    subtree: true,
    childList: true,
    characterData: true,
    attributes: true,
  });
  let settled = false;
  try {
    if (command.ref) {
      el.scrollIntoView({ block: 'nearest' });
      if (command.action === 'browser_click') el.click();
      else {
        const value = command.value;
        if (command.action === 'browser_select' && el.matches('select'))
          el.value = value;
        else if (
          command.action === 'browser_type' &&
          el.matches('input:not([type=file]):not([type=password]),textarea')
        )
          el.value = value;
        else if (command.action === 'browser_type' && el.isContentEditable)
          el.textContent = value;
        else
          return { error: 'Choose a compatible text field or select control.' };
        el.dispatchEvent(new Event('input', { bubbles: true }));
        el.dispatchEvent(new Event('change', { bubbles: true }));
      }
    }
    // An offscreen WKWebView may suspend animation frames. Use a bounded
    // timer sample in that case, cancelling the loser on every iteration.
    const sample = () =>
      new Promise((resolve) => {
        const finish = () => {
          cancelAnimationFrame(frame);
          clearTimeout(timer);
          resolve();
        };
        const frame = requestAnimationFrame(finish);
        const timer = setTimeout(finish, 32);
      });
    const start = performance.now();
    let stableSamples = 0;
    while (performance.now() - start < 1200) {
      // Stage the control inventory during rendering. A DOM change discards it.
      // Compute labels, visibility and actionable references only at commit.
      candidates ??= document.querySelectorAll(controls);
      await sample();
      if (
        !candidates ||
        document.fonts.status === 'loading' ||
        document.querySelector('[aria-busy="true"]') ||
        Array.from(document.images).some(
          (im) => !im.complete && im.loading !== 'lazy',
        ) ||
        document
          .getAnimations()
          .some(
            (a) =>
              a.playState === 'running' &&
              Number.isFinite(a.effect?.getComputedTiming().endTime),
          )
      ) {
        stableSamples = 0;
        continue;
      }
      // Timers and canvas paints can leave the DOM unchanged. Keep a grace
      // period on initial load, unchanged actions and canvas previews.
      const grace =
        command.action === 'browser_open' ||
        (command.ref && !changed) ||
        document.querySelector('canvas');
      if (
        ++stableSamples >= 2 &&
        performance.now() - lastChange >= 40 &&
        (!grace || performance.now() - start >= 160)
      ) {
        settled = true;
        break;
      }
    }
  } finally {
    observer.disconnect();
  }
  const refs = (globalThis.previewRefs = new Map());
  const lines = [];
  for (const el of settled ? candidates : []) {
    if (!visible(el)) continue;
    const key = command.prefix + 'e' + (refs.size + 1);
    const label = describe(el);
    refs.set(key, { el, label });
    lines.push(el.tagName + ' ' + label + ' [ref=' + key + ']');
    if (refs.size === 100) break;
  }
  const overflow = Math.max(
    0,
    document.documentElement.scrollWidth - innerWidth,
  );
  const issues = [];
  if (overflow)
    for (const el of document.querySelectorAll('body *')) {
      const box = el.getBoundingClientRect();
      if (box.right > innerWidth + 1 || box.left < -1)
        issues.push(
          el.tagName +
            (el.id ? '#' + el.id.slice(0, 64) : '') +
            ' right=' +
            Math.round(box.right),
        );
      if (issues.length === 5) break;
    }
  const broken = [...document.images].filter(
    (im) => im.complete && !im.naturalWidth,
  ).length;
  const errors = document.documentElement.dataset.evonErrors || '0';
  const body = document.body?.innerText || '';
  return {
    text: [
      'Viewport ' +
        innerWidth +
        'x' +
        innerHeight +
        '; horizontal overflow: ' +
        overflow +
        'px; broken images: ' +
        broken +
        '; script/resource errors: ' +
        errors.slice(0, 12),
      ...(settled
        ? []
        : [
            'Preview still changing. Use browser_read to refresh controls. Do not repeat the action.',
          ]),
      ...issues,
      ...lines,
      body.length > 1048576
        ? body.slice(0, 1048576) + '\n[Preview text truncated]'
        : body,
    ].join('\n'),
  };
}
