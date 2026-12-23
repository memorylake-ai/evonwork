() => {
  const issues = [],
    root = document.documentElement;
  const visible = (el) =>
    el.checkVisibility
      ? el.checkVisibility({ visibilityProperty: true }) &&
        el.getClientRects().length
      : el.getClientRects().length &&
        getComputedStyle(el).visibility !== 'hidden';
  const name = (el) =>
    (
      el.getAttribute('aria-label') ||
      el.textContent.trim() ||
      el.id ||
      el.tagName
    ).slice(0, 45);
  if (root.scrollWidth > innerWidth + 1) issues.push('document overflow');
  const bar = document.querySelector('#topbar');
  const bottom = bar.getBoundingClientRect().bottom;
  if (visible(bar) && Math.abs(bar.getBoundingClientRect().top) > 1)
    issues.push('header displaced');
  // Check the rendered theme, including the stationary canvas behind unfilled titles.
  const sample = document.createElement('canvas').getContext('2d');
  const rgb = (color) => {
    sample.clearRect(0, 0, 1, 1);
    sample.fillStyle = color;
    sample.fillRect(0, 0, 1, 1);
    return sample.getImageData(0, 0, 1, 1).data;
  };
  const luminance = (c) =>
    c.slice(0, 3).reduce((sum, value, i) => {
      const v = value / 255;
      return (
        sum +
        [0.2126, 0.7152, 0.0722][i] *
          (v <= 0.04045 ? v / 12.92 : ((v + 0.055) / 1.055) ** 2.4)
      );
    }, 0);
  const canvas = document.querySelector('#studio-scene');
  for (const title of document.querySelectorAll(
    '#main h1, #bot-surface h1, #topbar .crumb, .work-entry p',
  )) {
    if (!visible(title)) continue;
    const r = title.getBoundingClientRect();
    if (r.bottom <= 0 || r.top >= innerHeight) continue;
    const fg = rgb(getComputedStyle(title).color);
    let bg;
    for (
      let node = title;
      node && node !== document.body;
      node = node.parentElement
    ) {
      const c = rgb(getComputedStyle(node).backgroundColor);
      if (c[3] >= 220) {
        bg = c;
        break;
      }
    }
    if (!bg && canvas?.width && canvas.height) {
      bg = canvas
        .getContext('2d')
        .getImageData(
          Math.floor((r.left * canvas.width) / innerWidth),
          Math.max(0, Math.floor((r.top * canvas.height) / innerHeight)),
          1,
          1,
        ).data;
    }
    if (!bg || !fg || bg[3] === 0) continue;
    const a = luminance(fg),
      b = luminance(bg);
    if (
      (Math.max(a, b) + 0.05) / (Math.min(a, b) + 0.05) <
      (title.matches('h1') ? 3 : 4.5)
    )
      issues.push('low contrast ' + name(title) + ' ' + fg + ' on ' + bg);
  }
  const controls = Array.from(
    document.querySelectorAll(
      '#topbar button, #main :is(button, input, textarea, select, summary, a[href]), #bot-surface button',
    ),
  ).filter(visible);
  let tested = 0;
  const seen = [];
  for (const el of controls) {
    const r = el.getBoundingClientRect(),
      x = r.left + r.width / 2,
      y = r.top + r.height / 2;
    if (!r.width || !r.height || el.type === 'hidden') continue;
    const label = name(el),
      header = bar.contains(el);
    if (
      el.matches('button,summary') &&
      (el.scrollWidth > el.clientWidth + 2 ||
        el.scrollHeight > el.clientHeight + 2)
    )
      issues.push('clipped ' + label);
    if (
      header &&
      (r.left < -1 ||
        r.right > innerWidth + 1 ||
        r.top < -1 ||
        r.bottom > bottom + 1)
    )
      issues.push('header overflow ' + label);
    if (y >= innerHeight || (!header && y < bottom) || x < 0 || x >= innerWidth)
      continue;
    if (el.disabled || getComputedStyle(el).pointerEvents === 'none') continue;
    tested++;
    const hit = document.elementFromPoint(x, y);
    if (!el.contains(hit) && !hit?.closest('label')?.contains(el))
      issues.push('covered ' + label + ' by ' + (hit ? name(hit) : 'none'));
    for (const [other, b] of seen) {
      // Scrolling content legitimately passes behind the sticky header.
      // Its visible center and all header hit targets are still checked.
      if (scrollY > 0 && header !== bar.contains(other)) continue;
      if (el.contains(other) || other.contains(el)) continue;
      if (
        Math.min(r.right, b.right) - Math.max(r.left, b.left) > 2 &&
        Math.min(r.bottom, b.bottom) - Math.max(r.top, b.top) > 2
      )
        issues.push('overlap ' + label + ' / ' + name(other));
    }
    seen.push([el, r]);
  }
  return {
    width: innerWidth,
    height: innerHeight,
    controls: controls.length,
    tested,
    issues,
  };
};
