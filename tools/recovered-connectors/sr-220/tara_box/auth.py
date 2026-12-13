"""Token providers. OAuth 2.0 itself (consent, code exchange, refresh) happens OUTSIDE this package; the package only
asks a provider for a bearer access token. A provider is any callable provider(refresh=False) -> str.
Tokens come from an env var or a chmod-600 file; they are never logged and never put in repr()."""
import os
import stat


class EnvTokenProvider:
    def __init__(self, var="TARA_BOX_ACCESS_TOKEN", environ=None):
        self.var, self._env = var, os.environ if environ is None else environ

    def __call__(self, refresh=False):
        tok = (self._env.get(self.var) or "").strip()
        if not tok:
            raise RuntimeError("environment variable %s is not set" % self.var)
        return tok

    def __repr__(self):
        return "EnvTokenProvider(var=%r)" % self.var


class FileTokenProvider:
    """Reads a token file that an external OAuth helper keeps fresh. Refuses symlinks and group/world access."""

    def __init__(self, path):
        self.path = path

    def __call__(self, refresh=False):
        st = os.lstat(self.path)
        if not stat.S_ISREG(st.st_mode) or st.st_mode & 0o077:
            raise RuntimeError("token file must be a regular file with mode 600")
        with open(self.path, "r", encoding="utf-8") as fh:
            tok = fh.read(8192).strip()
        if not tok:
            raise RuntimeError("token file is empty")
        return tok

    def __repr__(self):
        return "FileTokenProvider(path=%r)" % self.path
