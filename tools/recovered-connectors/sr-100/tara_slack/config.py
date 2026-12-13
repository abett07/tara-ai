"""Local-only token providers. The token comes from the environment or a private local file; it is never
logged, never sent anywhere except the Authorization header to slack.com, and never written by this package."""
import os
import stat

from .errors import AuthRequired


def env_token_provider(var="TARA_SLACK_TOKEN", environ=None):
    """Return provider() reading os.environ[var] at call time."""
    def provider(refresh=False):
        tok = (environ if environ is not None else os.environ).get(var, "")
        if not tok.strip():
            raise AuthRequired("environment variable %s is not set" % var)
        return tok.strip()
    return provider


def file_token_provider(path):
    """Return provider() reading a one-line token file. On POSIX the file must not be group/world accessible."""
    path = os.path.expanduser(str(path))

    def provider(refresh=False):
        try:
            st = os.stat(path)
        except OSError:
            raise AuthRequired("token file not readable") from None
        if os.name == "posix" and stat.S_IMODE(st.st_mode) & 0o077:
            raise AuthRequired("token file permissions too open (chmod 600)")
        try:
            with open(path, "r", encoding="utf-8") as f:
                tok = f.readline().strip()
        except (OSError, UnicodeDecodeError):
            raise AuthRequired("token file not readable") from None
        if not tok:
            raise AuthRequired("token file is empty")
        return tok
    return provider
