"""Shared fixtures: fake clock, fake sender, sample exports/cache. No network, no real services, fake data only."""
import json
import os
import shutil
import sys
import tempfile
import unittest

sys.path.insert(0, os.path.join(os.path.dirname(__file__), ".."))
from tara_granola import GranolaConfig, create_granola  # noqa: E402


def slurp(path):
    with open(path, encoding="utf-8") as f:
        return f.read()


class Clock:
    def __init__(self, t=1800000000.0):
        self.t = t

    def __call__(self):
        return self.t

    def advance(self, s):
        self.t += s


CONSENT = {"granted": True, "by": "Abett", "basis": "all participants informed", "participants_informed": True,
           "allow_handoff": True}
NO_HANDOFF = {"granted": True, "by": "Abett"}

MD = """---
title: Weekly Sync
date: 2026-12-01T15:00:00Z
attendees: [Alice Smith, Bob]
---
# Weekly Sync

Discussed the launch. We decided to go with vendor B.

## Action items
- [ ] Send the launch report (owner: Bob, due: 2026-12-05)
- [ ] Book the room

## Transcript
[00:00:05] Alice Smith: Welcome to the sync.
[00:00:20] Bob: I will draft the roadmap by Monday.
"""

JS = json.dumps({
    "id": "abc", "title": "Design review", "created_at": "2026-12-02T10:00:00.123456789Z",
    "attendees": [{"name": "Carol", "email": "carol@example.com"}, "Dana"],
    "notes_markdown": "Reviewed the mock.\n- [ ] Update the mock",
    "transcript": [{"speaker": "Carol", "text": "Hi team", "start": 1.5},
                   {"source": "microphone", "text": "I'll send the file by Friday.", "start_timestamp": "2026-12-02T10:00:07Z"}],
    "action_items": ["Email Dana"]})

CACHE = json.dumps({
    "cache": {"state": {
        "documents": {
            "doc1": {"title": "Cache Meeting", "created_at": "2026-12-03T09:00:00Z", "notes_markdown": "Note about pricing.",
                     "people": {"attendees": [{"name": "Eve"}]}, "access_token": "FAKE-secret-token-value-0001"},
            "doc2": {"title": "Deleted one", "deleted_at": "2026-12-04T00:00:00Z"}},
        "transcripts": {"doc1": [{"source": "system", "text": "Hello there", "start_timestamp": "2026-12-03T09:00:01Z"},
                                 {"source": "microphone", "text": "Please send the pricing sheet.",
                                  "start_timestamp": "2026-12-03T09:00:09Z"}]}}},
    "auth": {"access_token": "FAKE-secret-token-value-0002"}})


class FakeSender:
    def __init__(self, fail=None, result=True):
        self.calls, self.fail, self.result = [], fail, result

    def __call__(self, target, handoff):
        self.calls.append((target, handoff))
        if self.fail:
            raise self.fail
        return self.result


class Base(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.mkdtemp()
        self.addCleanup(shutil.rmtree, self.tmp, True)
        self.exp = os.path.join(self.tmp, "exports")
        os.mkdir(self.exp)

    def write(self, name, text, d=None):
        p = os.path.join(d or self.exp, name)
        os.makedirs(os.path.dirname(p), exist_ok=True)
        with open(p, "w", encoding="utf-8") as f:
            f.write(text)
        return p

    def make(self, files=None, clock=None, **kw):
        clock = clock or Clock()
        for n, t in (files if files is not None else {"sync.md": MD, "design.json": JS}).items():
            self.write(n, t)
        cf = {k: kw.pop(k) for k in list(kw) if k in GranolaConfig.__dataclass_fields__}
        cf.setdefault("enabled", True)
        cf.setdefault("import_dirs", (self.exp,))
        return create_granola(GranolaConfig(**cf), clock=clock, **kw), clock

    def imported(self, g, ref="d0/sync.md", consent=CONSENT, **kw):
        return g.service.import_meeting(ref, consent, **kw)["content"]["meeting_id"]
