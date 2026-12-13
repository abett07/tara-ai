"""Run the Mac relay:  python3 -m tara_imessage   (on the Mac; configuration comes from TARA_IMESSAGE_* env vars).
Refuses to start unless TARA_IMESSAGE_ENABLED=1 and a token source is set. Never prints the token."""
import sys

from .chatdb import ChatDB
from .config import RelayConfig
from .relay import RelayService
from .server import serve


def main(argv=None, environ=None, serve_fn=serve, out=sys.stderr):
    cfg = RelayConfig.from_env(environ)
    if not cfg.enabled:
        print("tara_imessage relay: disabled (set TARA_IMESSAGE_ENABLED=1)", file=out)
        return 2
    if not callable(cfg.token_provider):
        print("tara_imessage relay: no token source configured", file=out)
        return 2
    svc = RelayService(cfg, ChatDB(cfg))
    srv = serve_fn(svc)
    print("tara_imessage relay listening on %s:%s (writes %s)" % (
        cfg.bind_host, cfg.port, "ON" if cfg.writes_enabled else "off"), file=out)
    try:
        srv.serve_forever()
    except KeyboardInterrupt:
        pass
    finally:
        srv.server_close()
        svc.db.close()
    return 0


if __name__ == "__main__":
    sys.exit(main())
