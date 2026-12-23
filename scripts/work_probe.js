async (root) => {
  const doc = root.ownerDocument,
    win = doc.defaultView;
  await doc.fonts.ready;
  await new Promise((resolve) =>
    win.requestAnimationFrame(() => win.requestAnimationFrame(resolve)),
  );
  const issues = [],
    points = [],
    seen = [];
  const width = win.innerWidth,
    height = win.innerHeight;
  const rect = root.getBoundingClientRect();
  if (
    doc.documentElement.scrollWidth > width + 1 ||
    root.scrollWidth > root.clientWidth + 2
  )
    issues.push('horizontal overflow');
  if (
    root !== doc.body &&
    (rect.left < -1 ||
      rect.right > width + 1 ||
      rect.top < -1 ||
      rect.bottom > height + 1)
  )
    issues.push('panel outside viewport');
  const table = root.querySelector('[data-trajectory-scroll]');
  const seat = root.querySelector('[data-composer-seat]');
  if (
    table?.clientHeight &&
    seat?.clientHeight &&
    table.getBoundingClientRect().bottom > seat.getBoundingClientRect().top + 1
  )
    issues.push('trajectory under composer');
  const selector =
    'button, input:not([type=hidden]), textarea, select, summary, a[href], [role=button], [role=tab], [role=switch], [contenteditable=true]';
  let controls = 0;
  for (const el of root.querySelectorAll(selector)) {
    if (
      (el.checkVisibility
        ? !el.checkVisibility({
            opacityProperty: true,
            visibilityProperty: true,
          })
        : win.getComputedStyle(el).visibility === 'hidden') ||
      el.closest('[inert]') ||
      win.getComputedStyle(el).pointerEvents === 'none'
    )
      continue;
    const r = el.getBoundingClientRect();
    if (!r.width || !r.height) continue;
    const x = r.left + r.width / 2,
      y = r.top + r.height / 2;
    const label = el.tagName + '#' + ++controls;
    if (y < 0 || y >= height) continue;
    let clipped = false;
    for (
      let node = el.parentElement;
      node && node !== doc.body;
      node = node.parentElement
    ) {
      const style = win.getComputedStyle(node),
        bounds = node.getBoundingClientRect();
      if (
        (style.overflowY !== 'visible' &&
          (y < bounds.top || y >= bounds.bottom)) ||
        (style.overflowX !== 'visible' &&
          (x < bounds.left || x >= bounds.right))
      )
        clipped = true;
    }
    if (clipped) {
      if (el.matches('[contenteditable=true], [data-sidebar-opener]'))
        issues.push('inaccessible ' + label);
      continue;
    }
    // The empty request marker paints a floating tooltip via ::after.
    // Its scroll width includes the hidden tooltip even when the dot fits.
    const marker =
      el.matches('button[data-request-run-index][data-label]:empty') &&
      win.getComputedStyle(el).overflow === 'visible' &&
      win.getComputedStyle(el, '::after').position === 'absolute';
    if (r.left < -1 || r.right > width + 1)
      issues.push('outside width ' + label);
    if (
      !marker &&
      el.matches('button,[role=tab],summary') &&
      (el.scrollWidth > el.clientWidth + 2 ||
        el.scrollHeight > el.clientHeight + 2) &&
      win.getComputedStyle(el).textOverflow !== 'ellipsis'
    )
      issues.push('clipped ' + label);
    if (el.disabled || el.getAttribute('aria-disabled') === 'true') continue;
    const hit = doc.elementFromPoint(x, y);
    if (!el.contains(hit) && !hit?.closest('label')?.contains(el))
      issues.push('covered ' + label);
    for (const [other, b] of seen) {
      if (el.contains(other) || other.contains(el)) continue;
      if (
        Math.min(r.right, b.right) - Math.max(r.left, b.left) > 2 &&
        Math.min(r.bottom, b.bottom) - Math.max(r.top, b.top) > 2
      )
        issues.push('overlap ' + label);
    }
    seen.push([el, r]);
    points.push([x, y]);
  }
  if (!points.length) issues.push('no usable controls');
  return { width, height, controls, tested: points.length, issues, points };
};
