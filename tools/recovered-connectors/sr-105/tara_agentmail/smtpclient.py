"""SMTP sender: implicit TLS (SMTP_SSL) or STARTTLS, never plain. After STARTTLS the connection is re-identified and login
only happens on the encrypted channel; if the server lacks STARTTLS the send is refused (no fallback). This module is only
called by apply.py after the approval gate. It never retries: a server that definitely refused gives SendRefused
(certain, needs a NEW approval); anything that breaks after the message data may have been transmitted is "unknown"."""
import smtplib
import socket
import ssl

from .errors import AgentMailError, AuthRequired, ConfigError, SendRefused, TlsRequired, TransportError


def default_smtp_factory(security, host, port, timeout, ctx):
    if security == "ssl":
        return smtplib.SMTP_SSL(host, port, timeout=timeout, context=ctx)
    return smtplib.SMTP(host, port, timeout=timeout)


class UnknownOutcome(AgentMailError):
    """The connection broke after the message may have reached the server: it may or may not be delivered."""
    code = "outcome_unknown"
    uncertain = True


class SmtpSender:
    def __init__(self, cfg, factory=None):
        self.cfg, self.factory = cfg, factory or default_smtp_factory

    def send(self, message, envelope_from, recipients):
        c = self.cfg
        if not c.smtp_host:
            raise ConfigError("smtp_host is not configured")
        if not callable(c.credential_provider):
            raise AuthRequired("no credential provider configured")
        user, secret = c.credential_provider()
        stage, conn = "connect", None
        try:
            conn = self.factory(c.smtp_security, c.smtp_host, c.smtp_port, c.timeout, c.context())
            secure = c.smtp_security == "ssl"
            if not secure:
                stage = "tls"
                conn.ehlo()
                conn.starttls(context=c.context())
                conn.ehlo()
                secure = True
            if not secure:
                raise TlsRequired("refusing to log in without TLS")
            stage = "auth"
            conn.login(user, secret)
            stage = "send"
            refused = conn.send_message(message, from_addr=envelope_from, to_addrs=list(recipients))
            return {"accepted": len(recipients) - len(refused or {}), "refused": len(refused or {})}
        except AgentMailError:
            raise
        except ssl.SSLError:
            raise TlsRequired("TLS failed while talking to the SMTP server") from None
        except smtplib.SMTPNotSupportedError:
            raise TlsRequired("SMTP server does not offer STARTTLS or AUTH; refusing to continue") from None
        except smtplib.SMTPAuthenticationError:
            raise AuthRequired("SMTP login rejected") from None
        except smtplib.SMTPResponseException as e:
            err = SendRefused("SMTP server refused the message (code %s)" % getattr(e, "smtp_code", "?"))
            err.retryable = 400 <= int(getattr(e, "smtp_code", 0) or 0) < 500
            raise err from None
        except smtplib.SMTPRecipientsRefused:
            raise SendRefused("SMTP server refused every recipient") from None
        except (smtplib.SMTPException, OSError, socket.timeout):
            if stage == "send":
                raise UnknownOutcome("connection failed while sending; the message may or may not have been delivered") from None
            raise TransportError("SMTP server unreachable or connection failed before sending") from None
        finally:
            if conn is not None:
                try:
                    conn.quit()
                except Exception:
                    pass
