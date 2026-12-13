"""Two optional interfaces, both OFF: an Android companion and an SMS fallback.

Why there is no on-device sender: there is no public, supported API that lets a third-party app send RCS as the user
from their own phone number. Google Messages exposes no RCS send/read API to other apps. The only routes are
(1) driving the Messages app UI with accessibility automation or a reverse-engineered client, which breaks the
Terms of Service, is fragile, and means handing a bot control of the user's real messages, or (2) a Samsung
Messages / Google Messages private integration, which is not available to us. T.A.R.A. therefore does not build it.
The AndroidCompanion class exists only so callers get a clear, typed refusal instead of a silent no-op."""
from .errors import FeatureDisabled

COMPANION_REASON = ("on-device RCS sending is not built: no public API lets an app send RCS as the user from their own "
                    "number (Google Messages has none); use the sanctioned Google RCS Business Messaging (RBM) agent "
                    "route instead, which needs a launched brand agent, carrier approval and recipient opt-in")


class AndroidCompanion:
    """Interface stub. Every method raises FeatureDisabled. Subclass only if a sanctioned API ever appears."""

    reason = COMPANION_REASON

    def is_available(self):
        return False

    def send_as_user(self, number, text):
        raise FeatureDisabled(COMPANION_REASON)

    def read_threads(self, limit=20):
        raise FeatureDisabled(COMPANION_REASON)

    def read_thread(self, number, limit=20):
        raise FeatureDisabled(COMPANION_REASON)


class SmsFallback:
    """Interface for the optional SMS fallback. send() must return an opaque id string (or raise). The package
    ships no real implementation: SMS goes through a carrier or gateway the user chooses and wires in themselves
    (privacy: the text and number then also reach that provider)."""

    def send(self, number, text):
        raise FeatureDisabled("no SMS provider is configured")


class NullSmsFallback(SmsFallback):
    pass
