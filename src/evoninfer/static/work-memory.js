// Only the authenticated Work frame can reach this library. Notes are plain text.
(() => {
  const zh =
    navigator.language.startsWith('zh') ||
    document.documentElement.lang.startsWith('zh');
  const t = (en, cn) => (zh ? cn : en);
  const labels = {
    personal: t('Personal', '个人'),
    project: t('Project', '项目'),
    chat: t('Chat', '对话'),
    disabled: t('Disabled', '已停用'),
    keywords: t('Keywords', '关键词'),
    topic: t('Topic', '主题'),
    identifier: t('Exact ID', '标识符'),
    preference: t('Preference', '偏好'),
    source: t('Source', '来源'),
    read: t('Read by tool', '工具读取'),
    continuation: t('Follow-up', '延续任务'),
    saved: t('Saved', '已记住'),
    edited: t('Edited', '已编辑'),
    corrected: t('Updated', '已更新'),
    deleted: t('Deleted', '已删除'),
    enabled: t('Enabled', '已启用'),
    restored: t('Restored', '已还原'),
    paused: t('Paused', '已暂停'),
    resumed: t('Resumed', '已恢复'),
    'auto on': t('Auto on', '开启自动记忆'),
    'auto off': t('Auto off', '关闭自动记忆'),
  };
  const title = t('Memory', '记忆');
  const undo = t('Undo', '撤销');
  const close = t('Close', '关闭');
  const create = (tag, cls, ...children) => {
    const e = document.createElement(tag);
    if (cls) e.className = cls;
    e.append(...children);
    return e;
  };
  const row = (...children) => create('div', 'wm-row', ...children);
  const sub = (...children) => create('div', 'wm-sub', ...children);
  const button = (text, fn, cls = '') => {
    const e = create('button', cls, text);
    e.type = 'button';
    e.onclick = fn;
    return e;
  };
  const toggle = (label, checked, fn) => {
    const input = create('input');
    input.type = 'checkbox';
    input.checked = checked;
    input.onchange = () => fn(input.checked);
    return create('label', 'wm-row', input, label);
  };
  const explain = (item) => item.why.map((k) => labels[k]).join(' · ');
  const date = (seconds) => new Date(seconds * 1000).toLocaleString();
  // Each reply owns its seat, even when the chat virtualizes older turns.
  const seats = new Map();
  function attach(node, sid) {
    const turn = Number(node.closest('[data-turn-tail]')?.dataset.turnTail);
    if (!Number.isSafeInteger(turn) || turn < 1) return;
    seats.set(node, { sid, turn });
    if (current?.sid === sid) current.changed();
    return () => seats.delete(node);
  }
  let current;
  function mount(dock, sid) {
    const state = { sid, dock };
    current = state;
    const controller = new AbortController();
    let ticket = 0,
      timer,
      heartbeat;
    const dialog = create('dialog', 'wm-dialog');
    dialog.setAttribute('aria-label', title);
    document.body.append(dialog);
    async function api(op, fields = {}) {
      const res = await fetch('/_evoninfer/memory', {
        method: 'POST',
        signal: controller.signal,
        headers: { 'Content-Type': 'application/json', 'X-Work-Memory': '1' },
        body: JSON.stringify({ sid, op, ...fields }),
      });
      if (!res.ok)
        throw Error(
          res.status === 400
            ? await res.text()
            : t('Local memory unavailable', '本地记忆不可用'),
        );
      return res.json();
    }
    const editor = () =>
      document.querySelector('[data-composer-card] [contenteditable=true]');
    const query = () => editor()?.innerText.trim().slice(0, 900) || '';
    const stamp = (item) => ({ id: item.id, rev: item.rev });
    const error = create('div', 'wm-error');
    error.setAttribute('role', 'alert');
    function fail(e) {
      if (controller.signal.aborted) return;
      if (dialog.open) error.textContent = e.message;
      else {
        error.textContent = e.message;
        dialog.replaceChildren(
          error,
          button(close, () => dialog.close()),
        );
        dialog.showModal();
      }
    }
    const filters = ['personal', 'project', 'chat', 'disabled'];
    let tab = 'all',
      filter = '',
      offset = 0,
      search = '',
      detail = null,
      preview = [];
    function paint({ paused, receipt, turns = [] }, q) {
      const saved = new Map(turns.map((note) => [note.turn, note]));
      const latest = Math.max(
        0,
        ...Array.from(seats.values(), (seat) =>
          seat.sid === sid ? seat.turn : 0,
        ),
      );
      for (const [node, seat] of seats) {
        if (seat.sid !== sid) continue;
        const note = saved.get(seat.turn);
        const label = paused
          ? t('Memory paused', '记忆已暂停')
          : q
            ? t('Suggested', '预计引用') + ' · ' + preview.length
            : receipt.length
              ? t('Sent to model', '已提供给模型') + ' · ' + receipt.length
              : title;
        const key = note
          ? note.id + ':' + note.rev
          : seat.turn === latest
            ? label
            : '';
        if (node.dataset.state === key) continue;
        node.dataset.state = key;
        node.replaceChildren();
        if (!key) continue;
        const link = button(
          '',
          () => (note ? open('all', note.id) : open('context')),
          'wm-mark',
        );
        const svg = document.createElementNS(
          'http://www.w3.org/2000/svg',
          'svg',
        );
        svg.setAttribute('viewBox', '0 0 24 24');
        svg.setAttribute('aria-hidden', 'true');
        const path = document.createElementNS(svg.namespaceURI, 'path');
        path.setAttribute(
          'd',
          'M5 4a1 1 0 0 1 1-1h12a1 1 0 0 1 1 1v17l-7-4-7 4Z M9 8h6 M9 11h4',
        );
        svg.append(path);
        link.append(svg);
        if (!note) {
          link.title = label;
          link.setAttribute('aria-label', title + ' · ' + label);
          node.append(link);
          continue;
        }
        const text = t('Remembered', '已记住');
        link.append(text, create('span', 'wm-receipt', note.text));
        link.title = text + ' · ' + labels[note.scope] + ' · ' + note.text;
        const revert = button(
          undo,
          async () => {
            revert.disabled = true;
            try {
              await api('undo', stamp(note));
              await refresh();
            } catch (e) {
              fail(e);
            } finally {
              revert.disabled = false;
            }
          },
          'wm-link',
        );
        node.append(link, revert);
      }
    }
    async function refresh() {
      const id = ++ticket;
      try {
        const q = query();
        const response = await api(
          q ? 'preview' : 'status',
          q ? { query: q } : {},
        );
        if (id !== ticket || controller.signal.aborted) return;
        preview = response.preview || [];
        paint(response, q);
      } catch (e) {
        if (id === ticket && dialog.open) fail(e);
      }
    }
    function changed() {
      clearTimeout(timer);
      timer = setTimeout(refresh, 300);
    }
    function submitted() {
      clearTimeout(heartbeat);
      let n = 0;
      const check = () => {
        refresh();
        if (++n < 5)
          heartbeat = setTimeout(check, [0, 600, 1300, 2600, 5000][n]);
      };
      heartbeat = setTimeout(check, 200);
    }
    // Observe input and submit events rather than polling an idle conversation.
    document.addEventListener(
      'input',
      (e) => {
        if (editor()?.contains(e.target)) changed();
      },
      { capture: true, signal: controller.signal },
    );
    document.addEventListener(
      'keydown',
      (e) => {
        if (e.key === 'Enter' && !e.shiftKey && editor()?.contains(e.target))
          submitted();
      },
      { capture: true, signal: controller.signal },
    );
    document.addEventListener(
      'click',
      (e) => {
        if (e.target.closest('[data-composer-card] button')) submitted();
      },
      { capture: true, signal: controller.signal },
    );
    state.changed = changed;
    let pending = 0;
    async function render(op = 'list', fields = {}) {
      const id = ++pending;
      error.textContent = '';
      try {
        const data = await api(op, {
          offset,
          filter,
          query: search,
          ...fields,
        });
        if (op !== 'list') await refresh();
        if (id !== pending || !dialog.open) return;
        offset = data.offset;
        const { counts, items, paused, automatic, activity, excluded } = data;
        const head = row(
          create('h2', '', title),
          create('span', 'wm-local', t('On this Mac', '仅此 Mac')),
          button(close, () => dialog.close(), 'wm-right'),
        );
        const controls = row(
          toggle(
            t('Remember preferences automatically', '自动记住偏好'),
            automatic,
            (value) => render('automatic', { value }),
          ),
          toggle(
            t('Pause memory in this chat', '本对话暂停读写'),
            paused,
            (value) => render('pause', { value }),
          ),
        );
        const nav = row();
        for (const [id, name] of [
          ['all', t('Library', '全部记忆')],
          ['context', t('This request', '本次请求')],
          ['history', t('Activity', '活动')],
        ]) {
          const b = button(
            name,
            () => {
              tab = id;
              detail = null;
              render();
            },
            tab === id ? 'wm-active' : '',
          );
          b.setAttribute('aria-pressed', tab === id);
          nav.append(b);
        }
        const content = create('div', 'wm-body');
        const card = (item, ...children) =>
          create(
            'section',
            'wm-card',
            row(
              create('b', '', '#' + item.id),
              sub(explain(item)),
              item.scope ? sub(labels[item.scope]) : '',
            ),
            create(
              'div',
              'wm-text',
              item.text ??
                t('Changed or deleted since sending', '发送后已变更或删除'),
            ),
            ...children,
          );
        if (tab === 'context') {
          content.append(
            create('h3', '', t('Suggested for your draft', '当前草稿预计引用')),
            sub(
              t(
                'Estimates can change with available context.',
                '实际引用取决于剩余上下文空间。',
              ),
            ),
          );
          for (const item of preview)
            content.append(
              card(
                item,
                button(t('Exclude from chat', '本对话排除'), () =>
                  render('exclude', { ...stamp(item), value: true }),
                ),
              ),
            );
          if (!preview.length)
            content.append(
              sub(t('No matches for the current draft.', '当前草稿无匹配。')),
            );
          content.append(
            create(
              'h3',
              '',
              t('Sent with the last request', '上次请求实际提供'),
            ),
            sub(
              t(
                'Available for reference. This does not prove the answer used them.',
                '仅表示模型收到了这些内容，不代表回答实际采用。',
              ),
            ),
          );
          if (data.shortened)
            content.append(
              sub(
                zh
                  ? '本次缩短了 ' +
                      data.shortened +
                      ' 条较早的读取结果，原文仍保留在本地对话中。'
                  : data.shortened +
                      ' earlier reads shortened. Originals remain in local chat history.',
              ),
            );
          for (const item of data.supplied)
            content.append(
              card(
                item,
                row(
                  sub(t('Version ', '版本 ') + item.rev),
                  item.text
                    ? button(t('View entry', '查看记忆'), () =>
                        open('all', item.id),
                      )
                    : '',
                ),
              ),
            );
          if (!data.supplied.length)
            content.append(sub(t('No memory supplied.', '未提供记忆。')));
        } else if (tab === 'history') {
          content.append(
            ...activity.map((a) =>
              row(
                create('strong', '', labels[a.action] || a.action),
                a.note ? '#' + a.note : '',
                sub(date(a.stamp)),
              ),
            ),
          );
          if (!activity.length)
            content.append(sub(t('No activity yet.', '暂无活动。')));
        } else {
          const total = Object.values(counts).reduce((a, b) => a + b, 0);
          const stats = create('div', 'wm-stats');
          for (const key of filters) {
            const bar = create('progress');
            bar.max = Math.max(1, total);
            bar.value = counts[key] || 0;
            const b = button(
              labels[key] + ' · ' + bar.value,
              () => {
                filter = filter === key ? '' : key;
                offset = 0;
                render();
              },
              filter === key ? 'wm-active' : '',
            );
            bar.setAttribute('aria-label', labels[key]);
            b.append(bar);
            stats.append(b);
          }
          const find = create('input', 'wm-find');
          find.type = 'search';
          find.value = search;
          find.placeholder = t('Search saved text', '搜索记忆内容');
          find.setAttribute('aria-label', find.placeholder);
          const run = () => {
            search = find.value;
            offset = 0;
            detail = null;
            render();
          };
          find.onkeydown = (e) => {
            if (e.key === 'Enter') run();
          };
          content.append(
            stats,
            row(
              find,
              button(t('Search', '搜索'), run),
              button(t('+ New', '＋ 新增'), () => edit(), 'wm-active'),
            ),
          );
          const grid = create('div', 'wm-grid'),
            list = create('div', 'wm-list'),
            inspector = create('div', 'wm-inspector');
          grid.append(list, inspector);
          content.append(grid);
          function edit(item) {
            detail = item?.id || null;
            const input = create('textarea');
            input.maxLength = 360;
            input.value = item?.text || '';
            input.setAttribute('aria-label', t('Memory text', '记忆内容'));
            const scope = create('select');
            scope.setAttribute('aria-label', t('Scope', '生效范围'));
            for (const key of ['chat', 'project', 'personal']) {
              if (
                key === 'project' &&
                !data.project &&
                item?.scope !== 'project'
              )
                continue;
              const o = create('option', '', labels[key]);
              o.value = key;
              o.selected = key === (item?.scope || 'chat');
              scope.append(o);
            }
            const save = button(
              t('Save', '保存'),
              () => {
                const fields = { text: input.value, scope: scope.value };
                if (item) Object.assign(fields, stamp(item));
                search = '';
                offset = 0;
                filter = '';
                render(item ? 'edit' : 'add', fields);
              },
              'wm-active',
            );
            inspector.replaceChildren(
              row(scope, save),
              input,
              sub(
                t(
                  'Personal entries can apply across projects.',
                  '个人记忆可跨项目使用。',
                ),
              ),
            );
            if (item) {
              inspector.append(
                sub(
                  (item.manual
                    ? t('Edited by you', '手动保存')
                    : t('Automatically saved', '自动保存')) +
                    ' · ' +
                    date(item.updated),
                ),
                sub(
                  t('Source', '来源') +
                    ' · ' +
                    (item.source === sid
                      ? t('This chat', '本对话')
                      : item.source) +
                    (item.seq != null ? ' #' + item.seq : ''),
                ),
              );
              if (item.previous)
                inspector.append(
                  sub(t('Previous version', '上一版')),
                  create('div', 'wm-text', item.previous),
                  button(undo, () => render('undo', stamp(item))),
                );
              const actions = row(
                toggle(t('Enabled', '启用'), item.enabled, (value) =>
                  render('enable', { ...stamp(item), value }),
                ),
              );
              if (item.here)
                actions.append(
                  toggle(
                    t('Exclude from chat', '本对话排除'),
                    excluded.includes(item.id),
                    (value) => render('exclude', { ...stamp(item), value }),
                  ),
                );
              const del = button(
                t('Delete', '删除'),
                () => {
                  del.replaceWith(
                    button(
                      t('Confirm deletion', '确认删除'),
                      () => {
                        detail = null;
                        render('delete', stamp(item));
                      },
                      'wm-danger',
                    ),
                  );
                },
                'wm-danger',
              );
              actions.append(del);
              inspector.append(actions);
            } else input.focus();
          }
          const visible = items;
          for (const item of visible) {
            const select = button(
              '',
              () => {
                edit(item);
                for (const b of list.children)
                  b.classList.toggle('wm-picked', b === select);
              },
              'wm-entry',
            );
            select.append(
              sub(
                '#' +
                  item.id +
                  ' · ' +
                  labels[item.scope] +
                  (!item.here
                    ? ' · ' + t('Other workspace or chat', '其他项目或对话')
                    : '') +
                  (!item.enabled ? ' · ' + labels.disabled : ''),
              ),
              create('div', 'wm-text', item.text),
            );
            list.append(select);
          }
          if (!visible.length)
            list.append(
              sub(
                t(
                  'No matching memories. Try “I prefer concise answers.”',
                  '暂无匹配。试着说「以后请用中文回答」。',
                ),
              ),
            );
          const selected = visible.find((i) => i.id === detail) || visible[0];
          if (selected) {
            edit(selected);
            list.children[visible.indexOf(selected)].classList.add('wm-picked');
          }
          if (offset || data.more) {
            const pages = row();
            if (offset)
              pages.append(
                button(t('Previous', '上一页'), () => {
                  offset -= 50;
                  render();
                }),
              );
            if (data.more)
              pages.append(
                button(t('Next', '下一页'), () => {
                  offset += 50;
                  render();
                }),
              );
            content.append(pages);
          }
        }
        dialog.replaceChildren(
          head,
          controls,
          sub(
            t(
              'Only lasting preferences from your messages are eligible. Saved notes never grant permissions.',
              '只自动提取你消息中的长期偏好。记忆不能授予操作权限。',
            ),
          ),
          nav,
          error,
          content,
        );
      } catch (e) {
        if (!dialog.contains(error)) dialog.append(error);
        fail(e);
      }
    }
    function open(start = 'all', key = null) {
      tab = start;
      filter = '';
      offset = 0;
      search = '';
      detail = key;
      if (!dialog.open) dialog.showModal();
      render('list', { focus: key });
    }
    state.open = open;
    refresh();
    return () => {
      controller.abort();
      for (const [node, seat] of seats) {
        if (seat.sid !== sid) continue;
        node.replaceChildren();
        delete node.dataset.state;
      }
      clearTimeout(timer);
      clearTimeout(heartbeat);
      dialog.remove();
      if (current === state) current = null;
    };
  }
  window.EvonMemory = { mount, attach, open: () => current?.open() };
})();
