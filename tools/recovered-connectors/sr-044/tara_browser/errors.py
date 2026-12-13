"""Exception types. Messages never contain secrets, typed text or full URLs with query strings."""


class BrowserError(Exception):
    code = "browser_error"
    uncertain = False       # True: the outcome of a state-changing call is unknown; never auto-retry


class FeatureDisabled(BrowserError):
    code = "feature_disabled"


class WritesDisabled(BrowserError):
    code = "writes_disabled"


class InvalidUrl(BrowserError):
    code = "invalid_url"


class DomainNotAllowed(BrowserError):
    code = "domain_not_allowed"


class PrivateHostBlocked(BrowserError):
    code = "private_host_blocked"


class TabNotFound(BrowserError):
    code = "tab_not_found"


class TabOffAllowList(BrowserError):
    code = "tab_off_allow_list"


class TooManyTabs(BrowserError):
    code = "too_many_tabs"


class ElementNotFound(BrowserError):
    code = "element_not_found"


class StaleElement(BrowserError):
    code = "stale_element"


class SensitiveField(BrowserError):
    code = "sensitive_field"


class RefusedAction(BrowserError):
    code = "refused_action"


class ApprovalRequired(BrowserError):
    code = "approval_required"


class DraftNotFound(BrowserError):
    code = "draft_not_found"


class DraftStateError(BrowserError):
    code = "draft_state"


class RateLimited(BrowserError):
    code = "rate_limited"


class TooLarge(BrowserError):
    code = "too_large"


class WebSocketError(BrowserError):
    code = "websocket_error"


class CDPError(BrowserError):
    code = "cdp_error"


class CDPTimeout(CDPError):
    code = "cdp_timeout"
    uncertain = True


class MethodNotAllowed(CDPError):
    code = "cdp_method_not_allowed"


class NavigationError(BrowserError):
    code = "navigation_error"


class EvalError(BrowserError):
    code = "eval_error"


class LauncherError(BrowserError):
    code = "launcher_error"
