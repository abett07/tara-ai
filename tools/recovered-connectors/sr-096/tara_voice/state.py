"""Visible, loggable listening state and the mic switch. Logs hold states and reasons only, never audio or text."""
import threading
import time
from collections import deque

from .errors import MicOff

STATES = ("off", "idle", "listening", "processing", "speaking", "error")


class ListeningState:
    def __init__(self, clock=time.time, log=None, max_events=200):
        self._clock, self._log, self.lock = clock, log, threading.RLock()
        self.state = "off"
        self.events = deque(maxlen=max_events)

    def set(self, state, reason=""):
        if state not in STATES:
            raise ValueError("unknown state")
        with self.lock:
            old, self.state = self.state, state
            ev = {"t": round(self._clock(), 3), "from": old, "to": state, "reason": str(reason)[:60]}
            self.events.append(ev)
        if self._log:
            try:
                self._log("voice: %s -> %s (%s)" % (old, state, ev["reason"]))
            except Exception:
                pass          # a failing logger must never break the pipeline
        return ev

    def recent(self, n=20):
        return list(self.events)[-n:]


class MicSwitch:
    """Mic is OFF by default. Only HUMAN-facing code may call enable(); the model-facing registry never gets it.
    The mic auto-expires after ttl seconds."""

    def __init__(self, state, cfg, clock=time.time):
        self._state, self._cfg, self._clock = state, cfg, clock
        self._until = None

    def enable(self, ttl_s=None, reason="user"):
        ttl = self._cfg.mic_ttl_s if ttl_s is None else float(ttl_s)
        if not 0 < ttl <= self._cfg.mic_ttl_max_s:
            raise ValueError("ttl_s must be in (0, %s]" % self._cfg.mic_ttl_max_s)
        self._until = self._clock() + ttl
        if self._state.state == "off":
            self._state.set("idle", "mic on: " + str(reason))
        return ttl

    def disable(self, reason="off"):
        was = self._until is not None
        self._until = None
        if self._state.state in ("idle", "listening", "processing", "error") or was:
            self._state.set("off", "mic off: " + str(reason))
        return was

    def is_on(self):
        if self._until is None:
            return False
        if self._clock() >= self._until:
            self.disable("ttl expired")
            return False
        return True

    def seconds_left(self):
        return round(max(0.0, self._until - self._clock()), 1) if self.is_on() else 0.0

    def require_on(self):
        if not self.is_on():
            raise MicOff("the microphone is off; the user must turn it on")
