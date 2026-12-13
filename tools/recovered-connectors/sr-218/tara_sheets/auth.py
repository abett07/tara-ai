"""Token providers. Tokens come ONLY from an environment variable or a chmod-600 local file (or any callable the
host supplies). Providers are callables: provider(refresh=False) -> access token string. Error messages never
include token text or file contents."""
import os
import stat

from .errors import AuthRequired

SHEETS_READONLY_SCOPE = "https://www.googleapis.com/auth/spreadsheets.readonly"
SHEETS_SCOPE = "https://www.googleapis.com/auth/spreadsheets"
MAX_TOKEN_FILE = 8192


class EnvTokenProvider:
    def __init__(self, var_name, environ=None):
        if not isinstance(var_name, str) or not var_name:
            raise ValueError("var_name required")
        self.var_name, self._environ = var_name, environ if environ is not None else os.environ

    def __call__(self, refresh=False):
        tok = self._environ.get(self.var_name, "")
        if not isinstance(tok, str) or not tok.strip():
            raise AuthRequired("environment variable %s is not set" % self.var_name)
        return tok.strip()


class FileTokenProvider:
    """Reads a token file that must be a regular file (not a symlink), owned by this user, with no group/other
    permission bits (chmod 600). Re-read on every call, so an external refresher can rotate it."""

    def __init__(self, path):
        self.path = os.fspath(path)

    def __call__(self, refresh=False):
        try:
            st = os.lstat(self.path)
        except OSError:
            raise AuthRequired("token file is not readable") from None
        if not stat.S_ISREG(st.st_mode):
            raise AuthRequired("token file must be a regular file (symlinks are refused)")
        if st.st_mode & 0o077:
            raise AuthRequired("token file permissions too open; run chmod 600")
        if hasattr(os, "getuid") and st.st_uid != os.getuid():
            raise AuthRequired("token file is not owned by the current user")
        if st.st_size > MAX_TOKEN_FILE:
            raise AuthRequired("token file too large")
        try:
            with open(self.path, "r", encoding="utf-8") as f:
                tok = f.read(MAX_TOKEN_FILE).strip()
        except (OSError, UnicodeDecodeError):
            raise AuthRequired("token file is not readable") from None
        if not tok:
            raise AuthRequired("token file is empty")
        return tok
