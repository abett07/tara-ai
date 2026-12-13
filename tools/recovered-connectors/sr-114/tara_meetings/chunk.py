"""Split turns into size-bounded chunks (for search and for LLM input). Deterministic, no dependencies."""
import re

_SENT = re.compile(r"(?<=[.!?])\s+")


def split_long(text, max_chars):
    """Split one long text at sentence ends, then at spaces, so each piece is <= max_chars."""
    if len(text) <= max_chars:
        return [text]
    out, cur = [], ""
    for p in _SENT.split(text):
        while len(p) > max_chars:
            cut = p.rfind(" ", 0, max_chars)
            cut = cut if cut > 0 else max_chars
            if cur:
                out.append(cur)
                cur = ""
            out.append(p[:cut])
            p = p[cut:].lstrip()
        if not p:
            continue
        if cur and len(cur) + 1 + len(p) > max_chars:
            out.append(cur)
            cur = p
        else:
            cur = (cur + " " + p) if cur else p
    if cur:
        out.append(cur)
    return out


def format_line(speaker, text):
    return "%s: %s" % (speaker, text) if speaker else text


def chunk_turns(turns, max_chars=1500, overlap_turns=1):
    """-> list of {idx, text, start, end, speakers, turn_from, turn_to}. Overlap repeats the last turn(s)."""
    items = []
    for ti, t in enumerate(turns):
        room = max(50, max_chars - len(t.speaker or "") - 2)
        for piece in split_long(t.text, room):
            items.append((ti, t.speaker, t.start, t.end, format_line(t.speaker, piece)))
    chunks, i, n = [], 0, len(items)
    while i < n:
        j, size = i, 0
        while j < n and (j == i or size + len(items[j][4]) + 1 <= max_chars):
            size += len(items[j][4]) + 1
            j += 1
        grp = items[i:j]
        starts = [g[2] for g in grp if g[2] is not None]
        ends = [g[3] if g[3] is not None else g[2] for g in grp if g[3] is not None or g[2] is not None]
        speakers = []
        for g in grp:
            if g[1] and g[1] not in speakers:
                speakers.append(g[1])
        chunks.append({"idx": len(chunks), "text": "\n".join(g[4] for g in grp),
                       "start": starts[0] if starts else None, "end": ends[-1] if ends else None,
                       "speakers": speakers, "turn_from": grp[0][0], "turn_to": grp[-1][0]})
        if j >= n:
            break
        i = max(j - overlap_turns if (j - i) > overlap_turns else j, i + 1)
    return chunks
