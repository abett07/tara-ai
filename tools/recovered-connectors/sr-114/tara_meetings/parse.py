"""Transcript parsers: WebVTT, SRT and plain text -> list of Turn(speaker, start, end, text). Pure functions."""
import html
import re
from collections import namedtuple

from .errors import LimitExceeded, ParseError
from .redact import redact
from .text import sanitize

Turn = namedtuple("Turn", "speaker start end text")

_TS = re.compile(r"^(?:(\d{1,3}):)?(\d{1,2}):(\d{2})(?:[.,](\d{1,3}))?$")
_TIME = r"(?:\d{1,3}:)?\d{1,2}:\d{2}(?:[.,]\d{1,3})?"
_TIMING = re.compile(r"^\s*(" + _TIME + r")\s*-->\s*(" + _TIME + r")")
_LEAD_TS = re.compile(r"^(?:\[|\()?(" + _TIME + r")(?:\]|\))?(?:\s+-?\s*|$)(.*)$")
_SPK = re.compile(r"^([^\W\d_][\w.'\-]*(?: [\w.'\-]+){0,3}):\s+(\S.*)$")
_NOT_SPK = {"note", "action", "action item", "action items", "decision", "todo", "to do", "update", "reminder",
            "agenda", "summary", "question", "warning", "important", "subject", "re", "fyi", "next steps", "topic",
            "goal", "idea", "http", "https", "ps", "tldr"}
_VTAG = re.compile(r"<v(?:\.[^ >]*)?\s+([^>]+)>")
_TAG = re.compile(r"<[^>]+>")
_BLANK = re.compile(r"\n[ \t]*\n")
_SRT_SNIFF = re.compile(r"^\s*\d+\s*\n\s*" + _TIME + r"\s*-->")


def parse_timestamp(s):
    """'HH:MM:SS.mmm', 'MM:SS,mmm' etc -> seconds (float) or None."""
    m = _TS.match(str(s).strip())
    if not m:
        return None
    mi, sec = int(m.group(2)), int(m.group(3))
    if mi > 59 or sec > 59:
        return None
    ms = int(m.group(4).ljust(3, "0")) if m.group(4) else 0
    return int(m.group(1) or 0) * 3600 + mi * 60 + sec + ms / 1000.0


def split_speaker(line):
    """'Alice Smith: hello' -> ('Alice Smith', 'hello'); no speaker -> (None, line)."""
    m = _SPK.match(line)
    if m and m.group(1).lower() not in _NOT_SPK and len(m.group(1)) <= 40:
        return m.group(1), m.group(2)
    return None, line


def detect_format(text):
    t = text.lstrip("\ufeff")
    if t.lstrip().startswith("WEBVTT"):
        return "vtt"
    if _SRT_SNIFF.match(t.replace("\r\n", "\n").replace("\r", "\n")):
        return "srt"
    return "plain"


def _norm(text):
    return text.lstrip("\ufeff").replace("\r\n", "\n").replace("\r", "\n")


def _cues(text):
    out = []
    for block in _BLANK.split(_norm(text)):
        lines = block.split("\n")
        for i, ln in enumerate(lines[:3]):
            m = _TIMING.match(ln)
            if m:
                out.append((parse_timestamp(m.group(1)), parse_timestamp(m.group(2)), lines[i + 1:]))
                break
    return out


def _cue_turn(start, end, payload_lines):
    payload = " ".join(x.strip() for x in payload_lines if x.strip())
    speaker = None
    m = _VTAG.search(payload)
    if m:
        speaker = m.group(1).strip()
    payload = html.unescape(_TAG.sub("", payload)).strip()
    if speaker is None:
        speaker, payload = split_speaker(payload)
    return Turn(speaker, start, end, payload)


def parse_vtt(text):
    if not text.lstrip("\ufeff").lstrip().startswith("WEBVTT"):
        raise ParseError("not a WebVTT file (missing WEBVTT header)")
    turns = [_cue_turn(*c) for c in _cues(text)]
    if not turns:
        raise ParseError("no cues found")
    return turns


def parse_srt(text):
    turns = [_cue_turn(*c) for c in _cues(text)]
    if not turns:
        raise ParseError("no cues found")
    return turns


def parse_plain(text):
    turns, cur, pending = [], None, None
    for raw in _norm(text).split("\n"):
        line = raw.strip()
        if not line:
            cur = None
            continue
        ts = None
        m = _LEAD_TS.match(line)
        if m:
            ts, line = parse_timestamp(m.group(1)), m.group(2).strip()
            if ts is not None and not line:
                pending, cur = ts, None
                continue
            if ts is None:
                line = raw.strip()
        start = ts if ts is not None else pending
        pending = None
        spk, body = split_speaker(line)
        if spk is None and start is None and cur is not None:
            cur[3] += " " + body
            continue
        cur = [spk, start, None, body]
        turns.append(cur)
    if not turns:
        raise ParseError("empty transcript")
    return [Turn(*t) for t in turns]


def merge_turns(turns, max_gap=4.0, max_chars=2000):
    """Join consecutive caption cues by the same speaker that follow each other closely."""
    out = []
    for t in turns:
        p = out[-1] if out else None
        if (p and p.speaker == t.speaker and p.end is not None and t.start is not None
                and 0 <= t.start - p.end <= max_gap and len(p.text) + len(t.text) + 1 <= max_chars):
            out[-1] = Turn(p.speaker, p.start, t.end if t.end is not None else p.end, p.text + " " + t.text)
        else:
            out.append(t)
    return out


def parse_transcript(text, fmt="auto", max_turns=20000, max_turn_chars=4000):
    """Parse, then sanitise every field and redact secrets. Returns a non-empty list of Turn."""
    if not isinstance(text, str):
        raise ValueError("transcript must be a string")
    if fmt not in ("auto", "vtt", "srt", "plain"):
        raise ValueError("format must be auto, vtt, srt or plain")
    if fmt == "auto":
        fmt = detect_format(text)
    raw = {"vtt": parse_vtt, "srt": parse_srt, "plain": parse_plain}[fmt](text)
    if fmt != "plain":
        raw = merge_turns(raw)
    turns = []
    for t in raw:
        body = sanitize(redact(t.text), max_turn_chars)
        if not body:
            continue
        spk = sanitize(redact(t.speaker), 40) if t.speaker else None
        turns.append(Turn(spk or None, t.start, t.end, body))
        if len(turns) > max_turns:
            raise LimitExceeded("too many turns (max %d)" % max_turns)
    if not turns:
        raise ParseError("transcript has no text")
    return turns
