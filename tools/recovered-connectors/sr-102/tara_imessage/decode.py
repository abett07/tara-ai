"""Best-effort decoding of Messages database values. UNVERIFIED against real macOS databases.

* date: nanoseconds (macOS 10.13+) or seconds since 2001-01-01 UTC.
* attributedBody: an NSKeyedArchiver-less 'typedstream' blob. Newer macOS leaves message.text NULL and puts the text
  only here. We look for the NSString class marker, then the 0x01 '+' string tag followed by a length (1 byte, or
  0x81 + 2 bytes LE, or 0x82 + 4 bytes LE) and UTF-8 bytes. Anything that does not fit returns None, never raises."""
APPLE_EPOCH = 978307200


def apple_time_to_unix(value):
    if value is None or isinstance(value, bool):
        return None
    try:
        v = float(value)
    except (TypeError, ValueError):
        return None
    if v == 0:
        return None
    if abs(v) > 1e11:       # nanoseconds
        v /= 1e9
    return int(v + APPLE_EPOCH)


def decode_attributed_body(blob, max_bytes=262144):
    if not isinstance(blob, (bytes, bytearray)) or not blob or len(blob) > max_bytes:
        return None
    b = bytes(blob)
    i = b.find(b"NSString")
    if i < 0:
        return None
    j = b.find(b"\x01+", i + 8, i + 8 + 24)
    if j < 0:
        return None
    k = j + 2
    if k >= len(b):
        return None
    n = b[k]
    k += 1
    if n == 0x81:
        if k + 2 > len(b):
            return None
        n, k = int.from_bytes(b[k:k + 2], "little"), k + 2
    elif n == 0x82:
        if k + 4 > len(b):
            return None
        n, k = int.from_bytes(b[k:k + 4], "little"), k + 4
    elif n >= 0x80:
        return None
    if n <= 0 or k + n > len(b):
        return None
    try:
        text = b[k:k + n].decode("utf-8")
    except UnicodeDecodeError:
        return None
    return text.replace("\ufffc", "") or None


def message_text(text, blob, max_bytes=262144):
    """Return (text, source) with source 'text' | 'attributedBody' | 'none'."""
    if isinstance(text, str) and text.strip():
        return text, "text"
    t = decode_attributed_body(blob, max_bytes)
    if t:
        return t, "attributedBody"
    return "", "none"
