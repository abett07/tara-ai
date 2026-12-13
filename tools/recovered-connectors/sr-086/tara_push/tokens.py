"""Token loading: environment variable or a chmod-600 regular file. Never logged, never stored on the config."""
import os
import stat

from .errors import SecretError


def load_token(cfg, environ=None, required=False):
    env = os.environ if environ is None else environ
    tok = env.get(cfg.token_env) if cfg.token_env else None
    if tok:
        tok = tok.strip()
    if not tok and cfg.token_file:
        tok = _read_file(cfg.token_file)
    if not tok:
        if required:
            raise SecretError("no token configured (set %s or token_file)" % (cfg.token_env or "token_file"))
        return None
    if len(tok) > 512 or any(ord(c) < 33 or ord(c) > 126 for c in tok):
        raise SecretError("token has an invalid format")
    return tok


def _read_file(path):
    try:
        fd = os.open(path, os.O_RDONLY | getattr(os, "O_NOFOLLOW", 0))
    except OSError:
        raise SecretError("token file cannot be opened") from None
    try:
        st = os.fstat(fd)
        if not stat.S_ISREG(st.st_mode):
            raise SecretError("token file must be a regular file")
        if st.st_mode & 0o077:
            raise SecretError("token file must be chmod 600 (no group/other access)")
        if st.st_size > 4096:
            raise SecretError("token file too large")
        return os.read(fd, 4096).decode("utf-8", "replace").strip()
    finally:
        os.close(fd)
