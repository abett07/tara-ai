"""Tiny in-memory sliding-window limiter (injectable clock). Not shared across processes."""
import threading
import time
from collections import deque


class SlidingLimiter:
    def __init__(self, clock=time.time):
        self._clock, self._d, self._lock = clock, {}, threading.Lock()

    def _prune(self, q, now, window):
        while q and now - q[0] >= window:
            q.popleft()

    def check(self, key, limit, window):
        """True if one more event fits. Does not record."""
        with self._lock:
            q = self._d.get(key)
            if q is None:
                return True
            self._prune(q, self._clock(), window)
            return len(q) < limit

    def hit(self, key, limit, window):
        """Record an event if it fits; return True. Return False (and record nothing) when over the limit."""
        with self._lock:
            now = self._clock()
            q = self._d.setdefault(key, deque())
            self._prune(q, now, window)
            if len(q) >= limit:
                return False
            q.append(now)
            if len(self._d) > 5000:      # bound memory: drop idle keys
                for k in [k for k, v in self._d.items() if not v][:1000]:
                    del self._d[k]
            return True

    def retry_after(self, key, window):
        with self._lock:
            q = self._d.get(key)
            if not q:
                return 0
            return max(0, int(window - (self._clock() - q[0])) + 1)
