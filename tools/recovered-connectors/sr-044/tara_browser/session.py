"""Wire a launcher, a websocket and a CDP driver into BrowserTools. Everything is injectable."""
from .cdp import CDPClient, CDPDriver
from .launcher import BrowserLauncher
from .tools import BrowserTools
from .ws import WebSocketClient


class BrowserSession:
    def __init__(self, tools, launcher):
        self.tools, self.launcher = tools, launcher

    def close(self):
        try:
            self.tools.close()
        finally:
            self.launcher.stop()


def launch(config, launcher=None, connect=WebSocketClient.connect):
    """Start the dedicated-profile browser and return a BrowserSession. Raises FeatureDisabled-style
    errors only when tools are used: launching itself is refused unless config.enabled is True."""
    from .errors import FeatureDisabled
    if config.enabled is not True:
        raise FeatureDisabled("browser tools are disabled (opt-in: enabled=True)")
    launcher = launcher or BrowserLauncher(config)
    url = launcher.start()
    try:
        ws = connect(url, timeout=config.cdp_timeout, max_message=config.max_ws_message_bytes)
        tools = BrowserTools(config, CDPDriver(CDPClient(ws, timeout=config.cdp_timeout), config))
    except Exception:
        launcher.stop()
        raise
    return BrowserSession(tools, launcher)
