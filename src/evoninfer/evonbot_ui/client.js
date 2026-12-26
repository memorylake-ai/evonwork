// Use the Harness client module contract and its public composition slots.
window.__ModuleLoader__.load({
  id: '@evoninfer/evonbot-ui',
  factory(require) {
    const h = require('react').createElement;
    const { useEffect, useRef } = require('react');
    function MemoryDock({ memorySession }) {
      const dock = useRef(null);
      useEffect(
        () => window.EvonMemory?.mount(dock.current, memorySession),
        [memorySession],
      );
      return h('div', {
        hidden: true,
        ref: dock,
        'data-work-memory': memorySession,
      });
    }
    function mark({ size = 32 }) {
      return h('img', {
        src: '/_evoninfer/brand.png',
        width: size,
        height: size,
        alt: '',
        className: 'evonbot-mark',
      });
    }
    function name() {
      return h('span', { className: 'evonbot-wordmark' }, 'EvonBot');
    }
    return {
      inject: ['slots'],
      apply(ctx) {
        ctx.slots.inject('conversation.input.dock', () =>
          ctx.slots.register(
            {
              name: 'conversation.input.dock',
              id: 'work-memory',
              order: 30,
              inject: (sessionId) => ({ memorySession: sessionId }),
            },
            MemoryDock,
          ),
        );
        ctx.slots.inject('conversation.chat.turnTail', () =>
          ctx.slots.register(
            {
              name: 'conversation.chat.turnTail',
              id: 'work-memory-receipt',
              order: 90,
              inject: (sessionId) => ({ memorySession: sessionId }),
            },
            function MemoryReceipt({ memorySession, turn }) {
              const ref = useRef(null);
              useEffect(
                () => window.EvonMemory?.attach(ref.current, memorySession),
                [memorySession, turn],
              );
              return h('div', { ref, className: 'wm-tail' });
            },
          ),
        );
        ctx.slots.inject('sidebar.footer.action', () =>
          ctx.slots.register(
            { name: 'sidebar.footer.action', id: 'memory', order: 5 },
            ({ wide }) => {
              const label = navigator.language.startsWith('zh')
                ? '记忆'
                : 'Memory';
              return h(
                'button',
                {
                  type: 'button',
                  className: 'wm-launch',
                  title: label,
                  'aria-label': label,
                  onClick: () => window.EvonMemory?.open(),
                },
                h(
                  'svg',
                  {
                    width: 18,
                    height: 18,
                    viewBox: '0 0 24 24',
                    fill: 'none',
                    stroke: 'currentColor',
                    strokeWidth: 1.7,
                    'aria-hidden': true,
                  },
                  h('path', {
                    d: 'M5 4h12a2 2 0 0 1 2 2v14l-7-4-7 4z M9 8h6 M9 11h4',
                    strokeLinejoin: 'round',
                    strokeLinecap: 'round',
                  }),
                ),
                wide && label,
              );
            },
          ),
        );
        ctx.slots.inject('plugins.bundle.config', () =>
          ctx.slots.register(
            { name: 'plugins.bundle.config', key: '@evoninfer/work-browser' },
            () =>
              h(
                'section',
                null,
                h(
                  'p',
                  null,
                  'Browse all websites in a private session, or ask before visiting new sites. Work does not import your personal browser logins.',
                ),
                h(
                  'button',
                  {
                    type: 'button',
                    onClick: () => {
                      // Only a request to display the dialog crosses the frame.
                      parent.postMessage('evonwork-show-permissions', '*');
                    },
                  },
                  'Work permissions',
                ),
              ),
          ),
        );
        for (const [slot, component] of [
          ['sidebar.brand.mark', mark],
          ['sidebar.brand.name', name],
          ['conversation.hero.brand.mark', mark],
        ]) {
          ctx.slots.inject(slot, () =>
            ctx.slots.register({ name: slot, priority: 100 }, component),
          );
        }
      },
    };
  },
});
