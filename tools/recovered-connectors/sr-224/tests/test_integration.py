import unittest

from tara_salesforce import AuthRequired, DisallowedRequest, OAuthClient, OAuthTokenProvider
from tests.helpers import FakeTransport, INSTANCE, V, err, make, ok, rec, recs

TOK1 = "00DFAKE00000000000!FIRSTACCESS.fakefakefake"
TOK2 = "00DFAKE00000000000!SECONDACCESS.fakefakefake"


def oauth(script):
    tr = FakeTransport(script)
    c = OAuthClient("FAKECLIENTID12345", "http://localhost:8080/cb", tr)
    return OAuthTokenProvider(c, refresh_token="5AepFAKEREFRESH12345"), tr


def tok(access):
    return ok({"access_token": access, "instance_url": INSTANCE})


class TestOAuthWithHttp(unittest.TestCase):
    def test_401_triggers_oauth_refresh_then_retry(self):
        p, otr = oauth([tok(TOK1), tok(TOK2)])
        e = make([err(401, "INVALID_SESSION_ID"), ok(recs(rec("Account", "001000000000001AAA", Name="A")))], token_provider=p)
        r = e.tools.query("Account", fields=["Name"])
        self.assertEqual(r["count"], 1)
        self.assertEqual([c["headers"]["Authorization"] for c in e.tr.calls], ["Bearer " + TOK1, "Bearer " + TOK2])
        self.assertEqual(len(otr.calls), 2)
        for c in e.tr.calls:
            self.assertNotIn("FAKE", c["url"])

    def test_token_for_a_different_instance_is_never_sent(self):
        tr = FakeTransport([ok({"access_token": TOK1, "instance_url": "https://other.my.salesforce.com"})])
        p = OAuthTokenProvider(OAuthClient("FAKECLIENTID12345", "http://localhost:8080/cb", tr), refresh_token="5AepFAKEREFRESH12345")
        e = make([ok(recs())], token_provider=p)
        with self.assertRaises(DisallowedRequest):
            e.tools.query("Account", fields=["Name"])
        self.assertEqual(e.tr.calls, [])

    def test_failed_refresh_means_sign_in_again_and_no_leak(self):
        p, otr = oauth([tok(TOK1), (400, {}, {"error": "invalid_grant", "error_description": "expired " + TOK1})])
        e = make([err(401)], token_provider=p)
        with self.assertRaises(AuthRequired) as cm:
            e.tools.query("Account", fields=["Name"])
        self.assertNotIn(TOK1, str(cm.exception))
        self.assertEqual(len(e.tr.calls), 1)


if __name__ == "__main__":
    unittest.main()
