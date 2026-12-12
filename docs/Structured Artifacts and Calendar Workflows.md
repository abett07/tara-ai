# Structured artifacts, persistent formulas, two-dimensional layout and calendar workflows

Base 9063671; branch feat/structured-artifacts-formulas. This development
slice advances the requested priorities, not full specification closure.

## Structured native document and presentation editing

Five previously retained Muse modules (document_block_model,
document_block_edit, document_plain_export, presentation_slide_model,
presentation_slide_edit) are registered and integrated. Additive
local_structured_artifacts preserves legacy local text documents without
migration or silent conversion. Explicit stable block/slide IDs,
revision-checked create/save, agent and conversation ownership, 32
artifacts per agent/256 workspace, 64 KiB validated text and bounded
encoded input. Native Spaces > Documents has a typed JSON editor with
block preview, exact block-text replacement, slide title/bullets/notes
editing and exact snapshot slide movement. Add/remove blocks/slides and
change types via validated JSON; not rich-text WYSIWYG. Structured
artifact deletion, table-linked report sections, history and rich media
remain open. Existing plain-text document workflow unchanged.

## Actual local file exports

Native guarded save picker exports current exact saved structured
snapshot to new files only, using shared bounded binary create-new
writer, Unix mode 0600, no overwrite. TXT uses Muse plain-text renderer.
PDF 1.4 renderer provides letter-size multipage text documents with
title, heading, paragraph and bullet styles, or 960x540 landscape
slide pages. Standard Courier/Courier-Bold WinAnsi, printable Latin-1
only; unsupported glyphs rejected, no silent replacement. Long text
hard-wraps and documents paginate; overfull slide pages rejected rather
than clipped. Speaker notes excluded from slide PDF. No font embedding,
complex scripts, images, tables, charts or rich styling.

Editable ODP presentation export is a minimal ODF 1.2 archive with
stored ZIP entries, first mimetype entry, manifest, styles, editable
title/body text boxes and optional notes. XML escaping and invalid XML
code point check; slide text preserved, basic whitespace/rendering
depends on reader. Deck title remains stored in the app and used as
suggested export filename; no embedded document-title metadata.
Existing locked transitive crc32fast 1.5.6 now direct dependency
for CRC generation; lock diff only adds root dependency, no download.
No PPTX or DOCX writer; no office suite available to validate actual
ODP rendering or full schema compliance.

Synthetic test files on secondary SSD:
 /run/media/gypsy/frr/tara-build/evidence/structured-artifacts/
pdfinfo confirmed PDF 1.4, 1 letter page and 1 landscape slide page;
pdftotext confirmed literal "<slide> & café" and supplied bullet.
Both page renders inspected with pdftoppm (90dpi). ZIP CRC validation,
first uncompressed MIME entry and XML parsing passed; this is structural
validation, not office-suite acceptance. No user data in evidence.

## Persistent reviewed spreadsheet formulas

Additive local_table_formulas bound to exact table ID/revision and
included in Table snapshot equality. Existing tables without formulas
remain compatible. Applied formula JSON persists atomically with the
reviewed numeric table. Opening saved table reloads definitions.
On save, both UI and transaction verify formulas recalculate to exactly
the stored data; changed or invalid outputs reject save. User can
preview and apply recalculation or explicitly remove definitions while
retaining numeric cells. Same bounded finite arithmetic, local A1–P200
references, topological evaluation, cycle rejection. Coordinates remain
fixed when rows are reordered; no implicit reference rewriting, no
automatic recalc, XLSX or external expressions. CSV still exports
static values. No implicit formula execution in imports.

## Two-dimensional dashboard layout editing

Persistent dashboard_rect_layouts stores revisioned 12-column by
60-row rectangles for agent-owned widget IDs. Default layout from old
ordered vertical stack; explicit edit uses full expected layout and
exact widget rectangle, validates bounds, identity and overlap with
Muse edit_layout. New widgets find a valid free rectangle in stored
layout; removal updates layout atomically. Native selectable miniature
layout canvas and explicit row,column,width,height editor; detailed
data cards still rendered in separate existing ordered stack. Existing
vertical list ordering and size presets remain independent. Geometry
is editable, but not yet full data-card 2D rendering, drag/drop or
scheduled widget refresh. History records rectangle changes as moved.
No settled native visual acceptance.

## Calendar schedules and proactive local briefings

Dot fixed-offset Gregorian conversion and calendar review integrated.
Activity > Approvals accepts 1–50 explicit sorted unique dates
YYYY-MM-DD HH:MM and owner-supplied UTC offset minutes (no guessed
timezone or DST). Dates must be future and within 365 days. Preview
binds exact owner/chat/input/task and occurrence timestamps; save
revalidates. Task mode uses existing reviewed one-shot schedule
creation for note/checklist/reason and exact original calendar metadata.
Existing per-run approval and pause semantics unchanged. Subsequent
schedule edits label original reviewed date, not current calendar data.
No automatic recurrence calendar engine, external Calendar sync or
event-triggered execution.

Local briefing mode persists selected dates in local_scheduled_briefings,
100 total records per agent. While app open and agent selected, minute
poll processes one due briefing at a time, respects workspace pause,
checks source chat/owner, generates deterministic local active-project
and open milestone/responsibility deadline snapshot, up to 12 overdue
and 12 upcoming items with explicit omission counts. No AI inference,
external calls, implicit private goals or notifications. Ready/cancelled
retained in Inbox (latest 20 displayed), exact pending cancellation,
no duplicate same-agent/date, restart persistence. No daemon or OS push.
Due briefings can be generated late when the selected agent is next
active; timestamps record actual generation.

## Public external connector slice

GitHub public repository adapter using official REST GET /repos/OWNER/REPO:
https://docs.github.com/en/rest/repos/repos#get-a-repository
Public endpoint documented usable without authentication. Fixed HTTPS
destination, strict owner/repo tokens, existing reviewed FetchWebsite
pipeline, no credentials, redirects, private repository or writes.
Connectors prepares /github repo OWNER/REPO in empty chat draft; send
creates exact review proposal. Completed receipt only projected to typed
public metadata when source header, requested identity, public visibility
and exact repository URL match. Description/language optional, no
invented data. Activity preserves raw untrusted result. Synthetic
approved-claim receipt tests; no live GitHub call. Not an authenticated
GitHub account connection. Gmail, Calendar, Drive, Slack and private
GitHub OAuth/credential storage/revocation still require authorized
backend integration; no fake connected status. Existing MCP policy
unchanged. Codex auth/worker/benchmark branches remain separate and
previous permission blocker not bypassed.

## Evidence

Final all-target locked offline compilation clean.
Final combined focused Nextest 52/52 pass, 306 not selected, 358
discovered. Evidence target/structured-final-check.log and
target/structured-final-tests.log. Earlier 13/13 structured exports,
24/24 persisted formulas and 19/19 calendar/layout selections overlap.
Initial --locked check rejected direct dependency change; regenerated
lock offline (root dependency only), subsequent --locked checks pass.
Initial layout test expected the wrong latest history event after new
create/remove test steps; corrected assertion, rerun passed.
No full regression or live provider/connector test, native settled UI
acceptance or independent certification. System disk ~4.5 GiB free,
98–99% used during work, secondary ~411 GiB free; no deletion or move
performed. No push/merge. Release HOLD.
