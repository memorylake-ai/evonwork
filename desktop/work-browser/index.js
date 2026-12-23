import { readFile } from 'node:fs/promises';
import { fileURLToPath } from 'node:url';
import { realpath } from 'node:fs/promises';
import { defineTool } from '@deepseek-ai/dsh-tools';
import { BrowserTask } from './browser.js';

export const name = 'evon-work-browser';
export const inject = ['tools', 'approval', 'agentPresets', 'agents', 'fs'];

// Local output uses the same durable delivery event as Harness's present tool.
// Neither the private web browser nor a website ever receives a local path.
function artifactPath(input) {
  if (typeof input !== 'string') return null;
  let path = input.trim();
  if (/^file:/i.test(path)) {
    const url = new URL(path);
    if (url.host || url.hash || url.search)
      throw Error('Use a local file URL without a host, query or fragment.');
    path = fileURLToPath(url);
  } else if (/^(?:[a-z][\w+.-]*:|\/\/)/i.test(path)) return null;
  return /\.html?$/i.test(path) ? path : null;
}

async function delivery(ctx, exec, path) {
  const { agent, signal } = exec;
  const { session } = agent;
  const boundary = ctx.agents.turnBoundaryOf(session);
  if (boundary.openTurnStartSeq === null || !session.header.cwd)
    throw Error('Open a Work workspace first.');
  const fs = ctx.fs;
  const cwd = session.header.cwd;
  const root = await fs.resolve(cwd, { signal });
  const target = await fs.resolve(path, { cwd, signal });
  if (!fs.contains(root, target))
    throw Error('Only files inside the current workspace can be previewed.');
  const item = await fs.lstat(path, { cwd }, signal);
  if (item?.type !== 'file' || item.size > 16 * 1024 * 1024)
    throw Error('Choose a regular HTML file up to 16 MiB in this workspace.');
  const bytes = await fs.readBytes(target, signal, 16 * 1024 * 1024);
  signal.throwIfAborted();
  return {
    bytes,
    cwd: await realpath(cwd),
    session,
    turn: boundary.lastTurn,
    files: [{ path: fs.processPath(target) }],
  };
}

async function sitePolicy() {
  try {
    if (process.env.EVONWORK_SITE_POLICY) {
      const policy = JSON.parse(
        await readFile(process.env.EVONWORK_SITE_POLICY, 'utf8'),
      );
      if (
        typeof policy?.revision !== 'string' ||
        !policy.revision ||
        !Array.isArray(policy.sites) ||
        !policy.sites.every((s) => typeof s === 'string') ||
        ![undefined, 'all', 'ask'].includes(policy.mode)
      )
        throw new Error('Invalid website permissions');
      if (policy.mode !== undefined) return policy;
    }
  } catch (error) {
    if (error.code !== 'ENOENT')
      throw new Error(
        'Cannot read website permissions. Open Work permissions and try again.',
      );
  }
  return { revision: 'initial', mode: 'all', sites: [] };
}

const ref = {
  type: 'string',
  required: true,
  description: 'Element ref from the current page, such as e12.',
};
const actions = [
  [
    'browser_open',
    'Open HTTP(S) pages or a workspace HTML file (path or file://) in a private browser. Local HTML runs offline and is previewed in your answer. For a signed-in window use computer_use.',
    {
      url: { type: 'string', required: true, description: 'Full page URL.' },
    },
  ],
  [
    'browser_read',
    'Continue with the returned offset and snapshot ID. Without either, refresh the current page. Snapshots expire when this browser closes.',
    {
      snapshot: {
        type: 'string',
        description: 'Saved page ID from this task.',
      },
      offset: {
        type: 'integer',
        description: 'Starting character for a long snapshot.',
      },
    },
  ],
  [
    'browser_click',
    'Click once and return the updated page. Report the result directly when it answers the request. Never repeat a submission.',
    { ref },
  ],
  [
    'browser_type',
    'Fill a referenced text field.',
    {
      ref,
      text: { type: 'string', required: true, description: 'Text to enter.' },
    },
  ],
  [
    'browser_select',
    'Choose an option in a referenced menu.',
    {
      ref,
      value: {
        type: 'string',
        required: true,
        description: 'Option value.',
      },
    },
  ],
  [
    'browser_screenshot',
    'Capture the current local HTML viewport as a PNG in the workspace. Returns the file path and layout diagnostics for repairs. After editing, reopen the file to check again.',
    {},
  ],
  ['browser_back', 'Reopen the previous URL on this site.', {}],
  ['browser_close', 'Close this browser and forget the approved sites.', {}],
];

export function apply(ctx) {
  const tasks = new Map();
  const pending = new WeakMap();
  ctx.on('tools/result', (exec, result) => {
    const item = pending.get(exec);
    pending.delete(exec);
    if (!item || result.isError || exec.signal.aborted) return;
    const { session, turn, files } = item;
    const current = ctx.agents.turnBoundaryOf(session);
    if (current.openTurnStartSeq !== null && current.lastTurn === turn)
      session.append('deliverables/presented', {
        turn,
        callId: exec.callId,
        files,
      });
  });
  ctx.on('agent/disposed', ({ agent }) => tasks.get(agent.id)?.close());
  ctx.effect(
    () => () => Promise.all([...tasks.values()].map((task) => task.close())),
  );
  for (const [name, description, parameters] of actions) {
    ctx.tools.register(
      defineTool({
        name,
        description,
        parameters,
        output: {
          schema: { type: 'string' },
          render: (_args, text) => [{ type: 'text', text }],
        },
        async execute(args, exec) {
          const agent = exec.agent;
          if (!agent?.id)
            throw new Error('Browser tools require a live Work task.');
          const key = agent.id;
          let task = tasks.get(key);
          const local = name === 'browser_open' && artifactPath(args.url);
          if (name === 'browser_close') {
            await task?.close();
            return 'Browser closed.';
          }
          if (!task && name !== 'browser_open')
            throw new Error('Open a page with browser_open first.');
          if (!task) {
            task = new BrowserTask(() => tasks.delete(key));
            tasks.set(key, task);
          }
          if (
            args.offset !== undefined &&
            (!Number.isSafeInteger(args.offset) || args.offset < 0)
          )
            throw new Error('Use a nonnegative character offset.');
          try {
            return await task.dispatch(async () => {
              if (local) {
                const { bytes, cwd, ...item } = await delivery(
                  ctx,
                  exec,
                  local,
                );
                const snapshot = await task.inspectHTML(
                  bytes,
                  cwd,
                  exec.signal,
                );
                pending.set(exec, item);
                return snapshot.result;
              }
              if (task.local && name !== 'browser_open') {
                if (
                  (await realpath(agent.session.header.cwd)) !== task.local.cwd
                ) {
                  await task.release();
                  throw Error('Workspace changed. Open the HTML file again.');
                }
                const { result, path } = await task.local.act(
                  name,
                  args,
                  exec.signal,
                );
                if (path) {
                  const session = agent.session;
                  pending.set(exec, {
                    session,
                    turn: ctx.agents.turnBoundaryOf(session).lastTurn,
                    files: [{ path }],
                  });
                }
                return result;
              }
              const policy = await sitePolicy();
              return task.act(
                name,
                args,
                exec.signal,
                async (origin) => {
                  if (
                    policy.mode === 'all' ||
                    policy.sites.includes(origin) ||
                    task.approved.get(origin) === policy.revision
                  )
                    return;
                  const outcome = await ctx.approval.request({
                    agent,
                    toolName: name,
                    callId: exec.callId,
                    signal: exec.signal,
                    reason:
                      'Allow this task to read pages, fill forms and click controls in a private browser on ' +
                      origin +
                      '?',
                  });
                  if (outcome !== 'allowed-once') {
                    if (outcome === 'unavailable')
                      throw new Error('Website approval is unavailable.');
                    if (outcome === 'cancelled')
                      throw new Error('Website approval was cancelled.');
                    throw new Error('The site was not approved.');
                  }
                  if ((await sitePolicy()).revision !== policy.revision)
                    throw new Error(
                      'Website permissions changed. Open the page again.',
                    );
                  task.approved.set(origin, policy.revision);
                },
                policy.mode === 'all',
              );
            });
          } finally {
            if (tasks.get(key) === task) {
              if (task.client || task.local) task.scheduleClose();
              else await task.close();
            }
          }
        },
      }),
      {
        when: ({ agent }) =>
          ['standard', 'evon-essentials', 'ptc'].includes(
            ctx.agentPresets.composedPreset(agent.ctx),
          ),
      },
    );
  }
}
