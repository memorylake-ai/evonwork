// Keep provenance across pi-ai's conversion of checkpoint messages to plain text.
import { createHash } from 'node:crypto';

export function apply(
  ctx,
  { compaction, projectCheckpoints = false, localMemory = false } = {},
) {
  if (localMemory)
    ctx.inject(['tools', 'agentPresets'], (scope) => {
      // Keep a single small schema in the prompt. Only the gateway adds the
      // selected text to an inference copy. Never persist it as a tool result.
      scope.tools.register(
        {
          name: 'memory_lookup',
          description:
            'Find relevant saved preferences by keyword (search) or note number (read, related, source). Use only for missing context.',
          parameters: {
            type: 'object',
            additionalProperties: false,
            required: ['action', 'query'],
            properties: {
              action: {
                type: 'string',
                enum: ['search', 'read', 'related', 'source'],
              },
              query: { type: 'string', maxLength: 160 },
            },
          },
          output: {
            schema: { type: 'string' },
            render: (_args, text) => [{ type: 'text', text }],
          },
          async execute(args) {
            if (
              !['search', 'read', 'related', 'source'].includes(args?.action) ||
              typeof args.query !== 'string' ||
              !args.query.trim() ||
              args.query.length > 160
            )
              throw new Error('Choose an action and a short query.');
            return 'Local memory lookup requested. Only use supplied matches. No matches means unavailable.';
          },
        },
        {
          when: ({ agent }) =>
            ['standard', 'evon-essentials', 'ptc'].includes(
              scope.agentPresets.composedPreset(agent.ctx),
            ),
        },
      );
    });
  // Preset-local groups own separate compaction engines. Keep the preset's
  // complete plugin list and any existing per-model overrides intact.
  if (compaction) {
    ctx.on('internal/config', (fiber, next) => {
      const raw = next();
      if (
        fiber.entry?.options.name === '@deepseek-ai/dsh-tool-fs' &&
        fiber.parent?.fiber?.entry !== fiber.entry
      ) {
        // Keep room for line numbers and a continuation even for CJK text.
        return {
          ...raw,
          readLimit: Math.min(raw?.readLimit ?? 192, 192),
          readMaxBytes: Math.min(raw?.readMaxBytes ?? 6144, 6144),
          readMaxLineLength: Math.min(raw?.readMaxLineLength ?? 1536, 1536),
        };
      }
      if (
        fiber.entry?.options.name !== '@deepseek-ai/dsh-compaction-basic' ||
        fiber.parent?.fiber?.entry === fiber.entry
      )
        return raw;
      const policies = raw?.modelPolicies ?? [];
      if (
        policies.some(
          (p) =>
            p.provider === compaction.provider && p.model === compaction.model,
        )
      )
        return raw;
      return { ...raw, modelPolicies: [...policies, compaction] };
    });
  }

  ctx.on('llm-pi-ai/request-headers', (request, initial, next) => {
    const headers = next();
    if (
      request.provider !== 'evoninfer' ||
      request.model !== 'qwen4-35b-a3b' ||
      !/^http:\/\/127\.0\.0\.1:\d+\/_model\/v1\/?$/.test(request.baseURL)
    )
      return headers;

    if (request.purpose === 'compaction') {
      headers.set('X-EvonWork-Compaction', '1');
    }
    const session =
      request.sessionId && ctx.get('sessions')?.get(request.sessionId);
    if (!session) return headers;
    if (localMemory && !request.purpose && !session.header.lineage) {
      // Only a live human event can author a note. Never infer authorship
      // from OpenAI roles (reminders and compacted history also use user).
      const event = session.log.findLast(
        (e) =>
          e.type === 'turn/start' ||
          (e.type === 'user/message' && e.data.source?.kind === 'user'),
      );
      if (
        event?.type === 'user/message' &&
        event.seq >= session.inheritedEventCount
      ) {
        const blocks = event.data.content;
        const text =
          blocks.length === 1 && blocks[0].type === 'text'
            ? blocks[0].text
            : '';
        const envelope = Buffer.from(
          JSON.stringify({
            sid: session.id,
            cwd: session.header.cwd,
            seq: event.seq,
            turn: session.log.findLast((e) => e.type === 'turn/start')?.data
              .turn,
            text: text.slice(0, 900),
            clipped: text.length > 900,
          }),
        );
        if (envelope.length <= 4800)
          headers.set('X-EvonWork-Memory', envelope.toString('base64'));
      }
    }
    if (!projectCheckpoints) return headers;
    const marks = [];
    for (const message of session.deriveMessages()) {
      if (
        message.role !== 'user' ||
        message.source?.kind !== 'compact-checkpoint' ||
        !message.content.every((block) => block.type === 'text')
      )
        continue;
      const text = message.content.map((block) => block.text).join('');
      marks.push(createHash('sha256').update(text).digest('hex'));
    }
    // Only a bounded set of digests travels over the private loopback hop.
    if (marks.length)
      headers.set('X-EvonWork-Checkpoints', marks.slice(-8).join(','));
    return headers;
  });
}
