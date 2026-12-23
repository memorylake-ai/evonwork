import { spawn } from 'node:child_process';
import { randomUUID } from 'node:crypto';
import { readFile, realpath, writeFile } from 'node:fs/promises';
import { createInterface } from 'node:readline';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';
import './preview-source.js';
import { segment } from './snapshots.js';

const binary = fileURLToPath(new URL('./bin/work-preview', import.meta.url));
const chart = () =>
  readFile(new URL('./chart.umd.min.js', import.meta.url), 'base64');

// One renderer per active local page. BrowserTask serializes requests and
// owns cancellation, idle expiry, and transitions back to web browsing.
export class LocalPreview {
  constructor(cwd) {
    this.cwd = cwd;
    this.child = spawn(binary, [], {
      stdio: ['pipe', 'pipe', 'ignore'],
      env: { HOME: process.env.HOME, PATH: '/usr/bin:/bin' },
    });
    this.child.stdin.on('error', () => this.close());
    this.child.on('error', () => this.close());
    this.child.on('exit', () => this.fail?.());
    this.lines = createInterface({ input: this.child.stdout });
  }
  close() {
    this.fail?.();
    if (!this.child.killed && this.child.exitCode === null) this.child.kill();
  }
  async act(action, args, signal, bytes) {
    signal.throwIfAborted();
    if (args.snapshot !== undefined)
      throw Error('Open the source website again.');
    if (action === 'browser_read' && args.offset > 0)
      return { result: segment(this.text, args.offset) };
    const html = bytes
      ? await globalThis.EvonPreviewSource(bytes, chart)
      : undefined;
    signal.throwIfAborted();
    if (this.child.exitCode !== null || this.child.killed)
      throw Error('Reopen the local preview.');
    if (action === 'browser_back')
      throw Error('Local previews have no browser history.');
    const command = {
      action,
      ref: args.ref,
      value: args.text ?? args.value,
      prefix: randomUUID().slice(0, 8),
    };
    const line = await new Promise((resolve, reject) => {
      const cancel = () => this.close();
      const timer = setTimeout(cancel, 20000);
      const cleanup = () => {
        clearTimeout(timer);
        signal.removeEventListener('abort', cancel);
        this.lines.off('line', success);
        this.fail = null;
      };
      const success = (value) => {
        cleanup();
        resolve(value);
      };
      this.fail = () => {
        cleanup();
        reject(Error('The local renderer stopped. Reopen the HTML file.'));
      };
      this.lines.once('line', success);
      signal.addEventListener('abort', cancel, { once: true });
      this.child.stdin.write(JSON.stringify({ command, html }) + '\n');
    });
    const { error, png, text } = JSON.parse(line);
    if (error) throw Error(error);
    this.text = 'Local HTML preview\n' + text;
    let result = segment(this.text, 0);
    let path;
    if (png) {
      signal.throwIfAborted();
      path = join(this.cwd, 'preview-' + randomUUID() + '.png');
      if ((await realpath(this.cwd)) !== this.cwd)
        throw Error('Workspace changed. Open the file again.');
      await writeFile(path, Buffer.from(png, 'base64'), {
        flag: 'wx',
        mode: 0o600,
        signal,
      });
      result = 'Viewport screenshot saved to ' + path + '\n' + result;
    }
    return { result, path };
  }
}
