(() => {
  const policy =
    "default-src 'none'; base-uri 'none'; form-action 'none'; script-src 'unsafe-inline' data:; style-src 'unsafe-inline'; img-src data: blob:; font-src data:; worker-src 'none'; frame-src 'none'";
  const bootstrap = `<!doctype html><meta charset="utf-8"><meta http-equiv="Content-Security-Policy" content="${policy}">
    <meta name="referrer" content="no-referrer"><style>img,svg,canvas{max-width:100%}</style>
    <script>(()=>{let count=0;const notify=status=>{if(status!=='ready')document.documentElement.dataset.evonErrors=String(++count);if(parent!==window)parent.postMessage({kind:'evon-preview',status},'*')};
    addEventListener('securitypolicyviolation',()=>notify('blocked'));
    addEventListener('error',()=>notify('error'),true);
    addEventListener('unhandledrejection',()=>notify('error'));
    addEventListener('load',()=>notify('ready'),{once:true})})()</script>`;
  // Substitute only known Chart.js 4 script tags. Never fetch a URL from the file.
  const chartTag =
    /<script\b[^>]{0,1024}?\ssrc\s*=\s*(["'])https:\/\/(?:(?:cdn\.jsdelivr\.net\/npm|unpkg\.com)\/chart\.js(?:@4(?:\.\d+){0,2})?(?:\/dist\/chart\.umd(?:\.min)?\.js)?|cdnjs\.cloudflare\.com\/ajax\/libs\/chart\.js\/4\.\d+\.\d+\/chart\.umd(?:\.min)?\.js)\1[^>]*>\s*<\/script\s*>/gi;
  globalThis.EvonPreviewSource = async function documentSource(
    data,
    loadChart,
  ) {
    let html = new TextDecoder().decode(data);
    if (!html.trim()) throw Error('Empty document');
    if (html.search(chartTag) >= 0) {
      const src = 'data:application/javascript;base64,' + (await loadChart());
      let seen = false;
      html = html.replace(chartTag, () => {
        if (seen) return '';
        seen = true;
        return `<script src="${src}"></script>`;
      });
    }
    return bootstrap + html;
  };
})();
