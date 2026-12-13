"""Shared fixtures: fake clock, fake sender/voice/LLM, sample transcripts. No network, no devices, no real services."""
import os
import sys

sys.path.insert(0, os.path.join(os.path.dirname(__file__), ".."))
from tara_meetings import MeetingsConfig, create_meetings  # noqa: E402


class Clock:
    def __init__(self, t=1000000.0):
        self.t = t

    def __call__(self):
        return self.t

    def advance(self, s):
        self.t += s


CONSENT = {"granted": True, "by": "Abett", "basis": "all participants informed", "participants_informed": True,
           "allow_sharing": True}
NO_SHARE = {"granted": True, "by": "Abett"}

VTT = """WEBVTT

1
00:00:01.000 --> 00:00:04.000
<v Alice Smith>Welcome to the launch review.</v>

2
00:00:04.500 --> 00:00:07.000
<v Alice Smith>We decided to go with the vendor option B.</v>

3
00:00:08.000 --> 00:00:11.000
<v Bob>I will send the launch report by Friday.</v>
"""

SRT = """1
00:00:01,000 --> 00:00:03,000
Alice: Welcome to the budget meeting.

2
00:00:03,500 --> 00:00:06,000
Bob: Dana needs to review the budget by 2026-12-20.
"""

PLAIN = """[00:00:05] Alice: Welcome everyone to the planning session.
[00:00:20] Bob: I will draft the roadmap by Monday.
[00:00:40] Carol: Action item: book the room for the offsite.
Alice: We agreed to keep the weekly sync on Tuesdays.
"""


class FakeSender:
    def __init__(self, fail=None):
        self.calls, self.fail = [], fail

    def __call__(self, channel, recipients, subject, body):
        self.calls.append((channel, list(recipients), subject, body))
        if self.fail:
            raise self.fail
        return True


class FakeVoice:
    def __init__(self, text="Alice: hello from the recording. I will send the notes by Friday.", fail=None):
        self.text, self.fail, self.calls = text, fail, []

    def transcribe_file(self, path, lang=None):
        self.calls.append(("file", path, lang))
        if self.fail:
            raise self.fail
        return {"untrusted": True, "transcript": self.text}

    def listen(self, mode="vad", max_seconds=None, lang=None):
        self.calls.append(("listen", mode, max_seconds, lang))
        return {"untrusted": True, "transcript": self.text}


def make(clock=None, **kw):
    """-> (Meetings, clock). Extra kwargs: config fields; summarizer/voice/sender/approver go to create_meetings."""
    clock = clock or Clock()
    cf = {k: kw.pop(k) for k in list(kw) if k in MeetingsConfig.__dataclass_fields__}
    cf.setdefault("enabled", True)
    m = create_meetings(MeetingsConfig(**cf), clock=clock, **kw)
    return m, clock


def ingest(m, text=PLAIN, **kw):
    kw.setdefault("consent", CONSENT)
    return m.service.ingest_text(text, **kw)["content"]
