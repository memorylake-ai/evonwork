# Work memory and context management

[Try the original design study](work-memory.html) · [Read the retrieval study](../performance/work-memory/README.md)

The HTML study uses fictional data and resets on reload. The implemented Work
interface uses the active local chat library. The details below describe the
source implementation.

## What people see

Open **Memory** at the bottom of the sidebar or use the bookmark below a reply. The
library has counts and filters for personal, project, conversation and disabled
entries. Search the text, add a note, edit its scope, undo the last change,
disable it or confirm deletion. Activity shows recent changes without a second
copy of the text. The inspector shows the source conversation and message
number for automatic entries. Manual edits keep one previous version until
another edit, undo or deletion.

A bookmark below the answer shows a newly saved preference and **Undo**.
Open the sentence to inspect its scope. Work links the note to the session,
turn and message sequence, without storing another copy of its text. The UI
can show the last 100 active automatic notes in the conversation. An edit,
deletion or pause hides the old receipt. When the latest answer has no new
preference, the bookmark opens **This request**. While drafting, open this
tab in the library to review likely matches and exclude one from this chat.
The estimate has no live engine token count. After a successful request,
Sent to model shows the latest step's actual entry IDs, versions and reasons.
It cannot tell which facts influenced the answer. A changed or deleted entry
does not reveal its old contents in this view. Earlier reads shortened for
this step are counted separately.

Turn off automatic capture to keep reading existing entries. Pause memory
in a conversation to suppress automatic writes, retrieval and lookups there.
The active chat transcript and summaries remain available as usual. Deleting
memory leaves the original conversation intact. Delete sensitive source
messages separately. Memory management remains available when capture is off.

## Trust and storage

1. The bundled agent plugin checks the provider, model, loopback model route,
   request purpose and current user event in the active session. A bounded
   private header carries the session ID, event sequence, cwd and up to 900
   characters to the authenticated local gateway. It is never forwarded to
   inference. Attachments and multi-block messages do not author notes.
2. Only matching user text in the inference payload qualifies. Automatic
   extraction recognizes short, explicit standing preferences and conventions
   in Chinese and English. One-off instructions, common quotations, secrets,
   approval directives and ambiguous content are filtered conservatively.
   Heuristics can miss paraphrases or fail to identify a pasted sentence or
   an unfamiliar secret. Use Pause before entering private material.
3. A named project's canonical directory determines its scope. The shared
   default workspace keeps project rules inside the current chat. Clear
   response preferences can apply across projects. The gateway establishes
   project scope on its first live request. Draft previews before then only
   include known chat and personal matches. No model-supplied path or session
   can widen the lookup scope. Notes never grant tool permissions.
4. Each selected library has a private SQLite file under
   `storages/work-memory/notes.sqlite`. File permissions are 0600. The file
   inherits the storage volume's encryption. No separate encryption key is
   created. High-water sequence numbers suppress duplicate capture during
   retries and replay, even after deletion. A same-topic correction can
   replace an automatic entry. Manual and disabled entries resist replacement.
   Edits check the revision. Automatic memory is independent of the chosen
   engine profile. The only supported route is local Qwen via loopback.
5. The UI uses an authenticated same-origin POST with a custom header and
   no-store responses. UI library management may browse all scopes. Model
   lookup filters eligibility before ranking. The log stores source IDs and
   the note, with no separate copy of the full source message. The currently
   supported removal workflow is explicit memory deletion. Removing a chat
   does not cascade into the library.

## 16 GB execution path

A single SQLite FTS5 index has separate channels for normalized words,
identifiers, Chinese bigrams and a small bilingual concept dictionary. A
joint identifier query keeps rare combinations in the candidate pool.
Within each channel, FTS5 ranks matches. Merge by weighted reciprocal rank
with factor 12 / (12 + zero-based rank). The lexical, concept and joint
identifier channels weigh 1, 0.86 and 1.1. Include standing style and
continuation references with separate weights of 1.7 and 1.4. Reject
contradictory tiers or identifier families. Add subject coverage, exact
compound matches, manual edits, local scope and a small recency bonus.
Choose complete records in descending marginal gain, penalizing Jaccard
overlap with selected records and serialized byte cost. No fixed count of
three applies. None may qualify.

The four read-only operations search, read, related and source share one
`memory_lookup` schema in tool-capable modes. Only a matching call and
result on the live turn can request details. The result persisted by the
agent is a receipt. Eligible note text is added to the inference copy only.
Source returns provenance, never the whole original chat. There is no
separate embedding model, GPU allocation or network vector database.
The concept dictionary cannot generalize to every domain.

### Context pressure

Reserve the actual requested output first. Estimate input from serialized
request bytes including the tools, charging one token per two bytes plus a
template margin of max(512, window / 16). Cap optional note bytes by the
smallest of window / 24, 2,048 and a quarter of the estimated free space.
This gives at most 682 bytes at 16K and 1,365 at 32K, including the disclaimer,
IDs and quoting. If that estimate is exhausted after folding, the guarded
local path tries up to 384 bytes when four bytes per token would still
leave room. Actual admission uses the engine tokenizer.

Keep the system prefix and logged events untouched. In the inference copy,
place quoted notes before the current question or append them to the
requested lookup result. At pressure,
shorten old matched read observations while keeping the newest three,
their call arguments and continuation markers. File and browser tools
retain their existing segmented reads. Conversation compaction still runs
at the existing 70% policy threshold. A typed pre-generation overflow
drops optional notes before the two stronger read-folding retries. There
is no replay of a tool action or a partially streamed response. A prompt
whose mandatory content cannot fit may still require a smaller input.

## Verification

Run `make ui-lint` with the bundled Harness available. Both browser engines
must complete the real Work flow using a deterministic model double.
Chromium exercises mouse input, WebKit uses touch and keyboard. Both hit-test
through the two nested frames. The tests also validate private session
provenance, temporary mode, per-project isolation, correction, replay, tool
receipts and typed overflow recovery. Real 16 GB hardware, live-model output
quality, native accessibility and signed installer acceptance remain separate
checks.
