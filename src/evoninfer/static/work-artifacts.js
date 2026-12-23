/* The editor owns file access. Generated code only runs in an opaque frame. */
(() => {
  const zh = () =>
    (document.documentElement.lang || navigator.language).startsWith('zh');
  const label = (en, cn) => (zh() ? cn : en);
  const mime = {
    png: 'image/png',
    jpg: 'image/jpeg',
    jpeg: 'image/jpeg',
    webp: 'image/webp',
    gif: 'image/gif',
    svg: 'image/svg+xml',
    avif: 'image/avif',
    html: 'text/html',
    htm: 'text/html',
  };
  const type = (path) => mime[path.split('.').pop().toLowerCase()];
  let chart;
  function loadChart() {
    chart ??= fetch('/_evoninfer/vendor/chart.umd.min.js')
      .then(async (response) => {
        if (!response.ok) throw Error('Chart bundle unavailable');
        const bytes = new Uint8Array(await response.arrayBuffer());
        let binary = '';
        for (let i = 0; i < bytes.length; i += 8192)
          binary += String.fromCharCode(...bytes.subarray(i, i + 8192));
        return btoa(binary);
      })
      .catch((error) => {
        chart = undefined;
        throw error;
      });
    return chart;
  }
  function preview(host, { path, data, name, retry }) {
    const abort = new AbortController();
    const options = { signal: abort.signal };
    const message = document.createElement('div');
    message.className = 'evon-artifact-status';
    message.setAttribute('role', 'status');
    host.replaceChildren(message);
    let timer, url;
    function failed(blocked = false) {
      clearTimeout(timer);
      message.hidden = false;
      message.textContent = blocked
        ? label(
            'Some resources were blocked. Use a self-contained HTML file.',
            '已拦截外部资源，请使用独立 HTML 文件。',
          )
        : label('Could not display the entire file.', '文件未能完整显示。');
      const button = document.createElement('button');
      button.textContent = label('Retry', '重试');
      button.onclick = retry;
      message.append(button);
    }
    function ready() {
      if (!timer) return;
      clearTimeout(timer);
      message.hidden = true;
    }
    message.textContent = label('Loading preview…', '正在加载预览…');
    timer = setTimeout(() => failed(), 15000);
    Promise.resolve()
      .then(data)
      .then(async (bytes) => {
        if (abort.signal.aborted) return;
        if (!bytes?.byteLength || bytes.byteLength > 16 * 1024 * 1024)
          throw Error('Preview size');
        if (type(path) === 'text/html') {
          const source = await window.EvonPreviewSource(bytes, loadChart);
          if (abort.signal.aborted) return;
          const frame = document.createElement('iframe');
          frame.title = path.split('/').pop();
          frame.name = name || '';
          frame.sandbox = 'allow-scripts';
          frame.referrerPolicy = 'no-referrer';
          frame.dataset.htmlPreview = 'true';
          let error = false;
          window.addEventListener(
            'message',
            (event) => {
              if (
                event.source !== frame.contentWindow ||
                event.origin !== 'null' ||
                event.data?.kind !== 'evon-preview'
              )
                return;
              const status = event.data.status;
              if (status === 'ready' && !error) ready();
              if (status === 'blocked' || status === 'error') {
                error = true;
                failed(status === 'blocked');
              }
            },
            options,
          );
          frame.srcdoc = source;
          host.append(frame);
        } else {
          const img = document.createElement('img');
          img.alt = path.split('/').pop();
          img.onload = ready;
          img.onerror = () => failed();
          img.src = url = URL.createObjectURL(
            new Blob([bytes], { type: type(path) }),
          );
          host.append(img);
        }
      })
      .catch(() => {
        if (!abort.signal.aborted) failed();
      });
    return () => {
      abort.abort();
      clearTimeout(timer);
      if (url) URL.revokeObjectURL(url);
      host.replaceChildren();
    };
  }
  function Document({ react, data, name }) {
    const ref = react.useRef(null);
    const [attempt, retry] = react.useReducer((n) => n + 1, 0);
    react.useEffect(
      () =>
        preview(ref.current, {
          path: 'Preview.html',
          data: () => data,
          name,
          retry,
        }),
      [data, name, attempt],
    );
    return react.createElement('div', {
      className: 'evon-artifact-view evon-artifact-pane',
      ref,
    });
  }
  function Gallery({
    react,
    sessionId,
    useSessions,
    openFile,
    paths,
    artifactFiles,
  }) {
    const cwd = useSessions((state) => state.byId[sessionId]?.cwd);
    const root = cwd && cwd.replace(/\/+$/, '') + '/';
    const inside = (p) =>
      root && p.startsWith(root) && !p.split('/').includes('..');
    const files = [...new Set(paths)]
      .filter(
        (p) =>
          typeof p === 'string' &&
          Object.hasOwn(mime, p.split('.').pop().toLowerCase()) &&
          inside(p),
      )
      .sort(
        (a, b) =>
          Number(type(b) === 'text/html') - Number(type(a) === 'text/html'),
      );
    const [selected, select] = react.useState('');
    const path = files.includes(selected) ? selected : files[0];
    const [attempt, retry] = react.useReducer((n) => n + 1, 0);
    const ref = react.useRef(null);
    react.useEffect(() => {
      if (!path) return;
      const target = ref.current;
      const request = new AbortController();
      let cleanup;
      async function data() {
        const { signal } = request;
        const before = await artifactFiles.stat(sessionId, path, signal);
        if (
          !before.ok ||
          !inside(before.value.absolutePath) ||
          before.value.size > 16 * 1024 * 1024
        )
          throw Error('File unavailable');
        const read = await artifactFiles.readBytes(sessionId, path, {}, signal);
        if (
          !read.ok ||
          !inside(read.value.absolutePath) ||
          before.value.version !== read.value.version
        )
          throw Error('File changed');
        return read.value.data;
      }
      const observer = new IntersectionObserver(
        (entries) => {
          if (!entries.some((entry) => entry.isIntersecting)) return;
          observer.disconnect();
          cleanup = preview(target, { path, data, retry });
        },
        { rootMargin: '200px' },
      );
      observer.observe(target);
      return () => {
        request.abort();
        observer.disconnect();
        cleanup?.();
      };
    }, [sessionId, path, attempt]);
    if (!path) return null;
    const h = react.createElement;
    return h(
      'section',
      {
        className: 'evon-artifact',
        'aria-label': label('Result preview', '成果预览'),
      },
      h(
        'div',
        { className: 'evon-artifact-bar' },
        files.length === 1
          ? h('strong', { title: path }, path.split('/').pop())
          : h(
              'select',
              {
                'aria-label': label('Preview file', '选择预览文件'),
                value: path,
                onChange: (e) => select(e.target.value),
              },
              files.map((p) =>
                h('option', { key: p, value: p }, p.slice(root.length)),
              ),
            ),
        h(
          'button',
          { type: 'button', onClick: () => openFile(path) },
          label('Open in sidebar ↗', '在侧栏打开 ↗'),
        ),
      ),
      h('div', { className: 'evon-artifact-view', ref }),
    );
  }
  window.EvonArtifacts = Object.freeze({ Gallery, Document, preview });
})();
