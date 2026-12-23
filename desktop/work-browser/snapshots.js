import { createHash } from 'node:crypto';
import { mkdtemp, readFile, rm, writeFile } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { join } from 'node:path';

export function segment(text, offset, id) {
  if (
    !Number.isSafeInteger(offset) ||
    offset < 0 ||
    offset >= text.length ||
    /[\uDC00-\uDFFF]/.test(text[offset])
  )
    throw Error('Use the offset returned by the previous page segment.');
  let end = Math.min(offset + 3600, text.length);
  if (end < text.length) {
    const newline = text.lastIndexOf('\n', end - 1);
    if (newline >= offset + 2400) end = newline + 1;
    if (/[\uDC00-\uDFFF]/.test(text[end])) end--;
  }
  const key = id ? ' snapshot=' + id : '';
  return (
    text.slice(offset, end) +
    '\n[Chars ' +
    offset +
    '..' +
    end +
    ' of ' +
    text.length +
    key +
    (end < text.length
      ? '. Continue with browser_read offset=' + end + key
      : '. End of snapshot') +
    ']'
  );
}

// Kept outside the renderer's writable directory. Only IDs issued to this
// browser task are accepted. Never interpret a model-provided ID as a path.
export class Snapshots {
  entries = new Map();
  async save(url, text, signal) {
    const id = createHash('sha256').update(text).digest('hex').slice(0, 16);
    this.directory ??= await mkdtemp(join(tmpdir(), 'evonwork-pages-'));
    const file = join(this.directory, id);
    if (!this.entries.has(id)) {
      await writeFile(file, text, { mode: 0o600, signal });
    }
    this.entries.delete(id);
    this.entries.set(id, { file, url });
    this.latest = id;
    if (this.entries.size > 8) {
      const [oldest, entry] = this.entries.entries().next().value;
      await rm(entry.file, { force: true });
      this.entries.delete(oldest);
    }
    return segment(text, 0, id);
  }
  async read(id = this.latest, offset = 0, authorize, signal) {
    const entry = this.entries.get(id);
    if (!entry) throw Error('Snapshot expired. Open the source page again.');
    await authorize(new URL(entry.url).origin);
    const text = await readFile(entry.file, { encoding: 'utf8', signal });
    const prefix =
      id === this.latest
        ? ''
        : 'Archived page (read only). Reopen before interacting.\n';
    return prefix + segment(text, offset, id);
  }
  async clear() {
    this.entries.clear();
    this.latest = undefined;
    if (this.directory)
      await rm(this.directory, { recursive: true, force: true });
    this.directory = undefined;
  }
}
