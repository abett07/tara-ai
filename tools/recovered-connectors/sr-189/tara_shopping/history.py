"""Local price history in SQLite. Stored: page hash, canonical URL, title, seller, price, currency, availability,
timestamp. Nothing else (no IPs, cookies, user ids, queries). The file is created chmod 600. Stays on this machine."""
import os
import sqlite3
import threading
import time
from decimal import Decimal

from .errors import NotFound
from .models import AVAILABLE_STATES
from .urls import product_key

SCHEMA = """CREATE TABLE IF NOT EXISTS observations (
  id INTEGER PRIMARY KEY AUTOINCREMENT, product_key TEXT NOT NULL, url TEXT NOT NULL, title TEXT, seller TEXT,
  price TEXT NOT NULL, currency TEXT NOT NULL, availability TEXT NOT NULL, observed_at INTEGER NOT NULL);
CREATE INDEX IF NOT EXISTS obs_key_time ON observations (product_key, observed_at);"""


def _pct(new, old):
    return round(float((new - old) / old * 100), 2) if old else None


class PriceHistory:
    def __init__(self, path=":memory:", clock=time.time, retention_days=365, dedupe_seconds=3600, max_rows=500):
        self.clock, self.retention, self.dedupe, self.max_rows = clock, retention_days, dedupe_seconds, max_rows
        self._lock = threading.Lock()
        if path != ":memory:":
            fd = os.open(path, os.O_RDWR | os.O_CREAT, 0o600)
            os.close(fd)
            try:
                os.chmod(path, 0o600)
            except OSError:
                pass
        self._db = sqlite3.connect(path, check_same_thread=False)
        self._db.executescript(SCHEMA)

    def close(self):
        self._db.close()

    def __del__(self):
        try:
            self._db.close()
        except Exception:
            pass

    def __enter__(self):
        return self

    def __exit__(self, *exc):
        self.close()

    @staticmethod
    def pick(offers):
        """The offer a page is tracked by: cheapest available priced offer with a currency, else cheapest priced."""
        priced = [o for o in offers if o.price is not None and o.currency]
        pool = [o for o in priced if o.availability in AVAILABLE_STATES] or priced
        return min(pool, key=lambda o: Decimal(o.price)) if pool else None

    def record(self, url, offer):
        """Store one observation. Skips an identical one seen within dedupe_seconds. Returns True if stored."""
        if offer is None or offer.price is None or not offer.currency:
            return False
        key, now = product_key(url), int(self.clock())
        with self._lock:
            last = self._db.execute("SELECT price, currency, availability, observed_at FROM observations "
                                    "WHERE product_key=? ORDER BY observed_at DESC, id DESC LIMIT 1", (key,)).fetchone()
            if last and last[:3] == (offer.price, offer.currency, offer.availability) and now - last[3] < self.dedupe:
                return False
            self._db.execute("INSERT INTO observations (product_key,url,title,seller,price,currency,availability,observed_at) "
                             "VALUES (?,?,?,?,?,?,?,?)",
                             (key, url[:2000], (offer.title or "")[:300], (offer.seller or "")[:200], offer.price,
                              offer.currency, offer.availability, now))
            self._db.execute("DELETE FROM observations WHERE observed_at < ?", (now - self.retention * 86400,))
            self._db.execute("DELETE FROM observations WHERE product_key=? AND id NOT IN (SELECT id FROM observations "
                             "WHERE product_key=? ORDER BY observed_at DESC, id DESC LIMIT ?)", (key, key, self.max_rows))
            self._db.commit()
        return True

    def observations(self, url, limit=100):
        with self._lock:
            rows = self._db.execute("SELECT price,currency,availability,seller,title,observed_at FROM observations "
                                    "WHERE product_key=? ORDER BY observed_at DESC, id DESC LIMIT ?",
                                    (product_key(url), max(1, min(int(limit), 1000)))).fetchall()
        return [{"price": r[0], "currency": r[1], "availability": r[2], "seller": r[3], "title": r[4], "observed_at": r[5]}
                for r in reversed(rows)]

    def stats(self, url):
        obs = self.observations(url, 1000)
        if not obs:
            raise NotFound("no price history for this page yet")
        cur = obs[-1]["currency"]
        same = [Decimal(o["price"]) for o in obs if o["currency"] == cur]
        return {"currency": cur, "observations": len(obs), "first_seen": obs[0]["observed_at"],
                "last_seen": obs[-1]["observed_at"], "latest": obs[-1]["price"], "lowest": format(min(same), "f"),
                "highest": format(max(same), "f")}

    def check_drop(self, url, min_drop_percent=5.0, min_drop_amount=None, target_price=None, window_days=30):
        """Compare the latest observation with the previous one and with the window high (same currency only).

        dropped = latest is lower than the previous observation by >= min_drop_percent (or >= min_drop_amount).
        Only OUR OWN observations are used: a page's "was" price is never trusted."""
        obs = self.observations(url, 1000)
        if not obs:
            raise NotFound("no price history for this page yet")
        latest = obs[-1]
        cur = latest["currency"]
        now = latest["observed_at"]
        same = [o for o in obs if o["currency"] == cur]
        d_latest = Decimal(latest["price"])
        prev = same[-2] if len(same) >= 2 else None
        window = [Decimal(o["price"]) for o in same if o["observed_at"] >= now - int(window_days) * 86400]
        w_high, w_low = max(window), min(window)
        res = {"currency": cur, "latest": latest["price"], "latest_at": now, "observations": len(same),
               "previous": prev["price"] if prev else None, "window_days": int(window_days),
               "window_high": format(w_high, "f"), "window_low": format(w_low, "f"),
               "is_window_low": d_latest <= w_low and len(window) > 1, "dropped": False,
               "pct_vs_previous": None, "pct_vs_window_high": _pct(d_latest, w_high),
               "mixed_currency_history": len(same) != len(obs), "available": latest["availability"] in AVAILABLE_STATES}
        if prev:
            d_prev = Decimal(prev["price"])
            res["pct_vs_previous"] = _pct(d_latest, d_prev)
            drop = d_prev - d_latest
            res["dropped"] = drop > 0 and ((drop / d_prev * 100) >= Decimal(str(min_drop_percent)) or
                                           (min_drop_amount is not None and drop >= Decimal(str(min_drop_amount))))
        if target_price is not None:
            res["target_price"] = str(target_price)
            res["at_or_below_target"] = d_latest <= Decimal(str(target_price))
        return res

    def forget(self, url=None):
        """Delete one page's history, or everything when url is None. Returns rows deleted."""
        with self._lock:
            if url is None:
                n = self._db.execute("DELETE FROM observations").rowcount
            else:
                n = self._db.execute("DELETE FROM observations WHERE product_key=?", (product_key(url),)).rowcount
            self._db.commit()
        return n

    def prune(self, older_than_days):
        with self._lock:
            n = self._db.execute("DELETE FROM observations WHERE observed_at < ?",
                                 (int(self.clock()) - int(older_than_days) * 86400,)).rowcount
            self._db.commit()
        return n
