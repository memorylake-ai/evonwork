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
  if (command.ref) {
    const el = globalThis.previewRefs?.get(command.ref);
    if (!el?.isConnected || !visible(el) || el.disabled)
      return { error: 'Read the current controls again.' };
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
  await new Promise((resolve) => setTimeout(resolve, 160));
  const refs = (globalThis.previewRefs = new Map());
  const lines = [];
  for (const el of document.querySelectorAll(controls)) {
    if (!visible(el)) continue;
    const key = command.prefix + 'e' + (refs.size + 1);
    refs.set(key, el);
    lines.push(el.tagName + ' ' + describe(el) + ' [ref=' + key + ']');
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
      ...issues,
      ...lines,
      body.length > 1048576
        ? body.slice(0, 1048576) + '\n[Preview text truncated]'
        : body,
    ].join('\n'),
  };
}
