"""Synthetic audio for tests and self-checks (no microphone, no files, no models)."""
import math
import random
from array import array


def silence(seconds, rate=16000):
    return array("h", bytes(2 * int(seconds * rate)))


def sine(freq, seconds, rate=16000, amp=0.5):
    n = int(seconds * rate)
    a = int(max(0.0, min(1.0, amp)) * 32767)
    return array("h", (int(a * math.sin(2 * math.pi * freq * i / rate)) for i in range(n)))


def noise(seconds, rate=16000, amp=0.01, seed=1):
    rnd = random.Random(seed)
    a = int(max(0.0, min(1.0, amp)) * 32767)
    return array("h", (rnd.randint(-a, a) for _ in range(int(seconds * rate))))


def concat(*parts):
    out = array("h")
    for p in parts:
        out.extend(p)
    return out


def utterance(rate=16000, lead=0.5, speech=1.0, tail=0.8, noise_amp=0.003):
    """Quiet noise, a loud voiced-like tone burst, quiet noise."""
    return concat(noise(lead, rate, noise_amp, 1), sine(220, speech, rate, 0.4),
                  noise(tail, rate, noise_amp, 2))
