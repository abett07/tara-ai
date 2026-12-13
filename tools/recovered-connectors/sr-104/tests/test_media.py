import hashlib
import os
import stat
import tempfile
import unittest

from tara_whatsapp import BadRequest, MediaDisabled, NotFound, PayloadError, TargetNotAllowed, DisallowedRequest

from .helpers import NOW, NUM, OTHER, Base, make_stack, err

URL = "https://lookaside.fbsbx.com/whatsapp_business/attachments/?mid=111"
DATA = b"\x89PNG fake image bytes"


def meta(**kw):
    d = {"url": URL, "mime_type": "image/png", "sha256": hashlib.sha256(DATA).hexdigest(),
         "file_size": len(DATA), "id": "123456789", "messaging_product": "whatsapp"}
    d.update(kw)
    return d


class MediaBase(Base):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self.tmp.cleanup)
        self.dir = os.path.join(self.tmp.name, "media")
        self.s = make_stack(self, media_download_enabled=True, media_dir=self.dir)
        self.s.store.add_message("wamid.MEDIA1", NUM, "in", "image", "cap", NOW, "", "123456789", "image/png")


class MediaTests(MediaBase):
    def test_off_by_default(self):
        s = make_stack(self, media_dir=self.dir)
        s.store.add_message("wamid.MEDIA1", NUM, "in", "image", "", NOW, "", "123456789", "image/png")
        with self.assertRaises(MediaDisabled):
            s.tools.download_media("wamid.MEDIA1")
        self.assertEqual(s.transport.calls, [])
        self.assertFalse(os.path.exists(self.dir))

    def test_needs_media_dir(self):
        s = make_stack(self, media_download_enabled=True)
        with self.assertRaises(MediaDisabled):
            s.tools.download_media("wamid.MEDIA1")

    def test_media_flag_must_be_literal_true(self):
        s = make_stack(self, media_download_enabled="1", media_dir=self.dir)
        with self.assertRaises(MediaDisabled):
            s.tools.download_media("wamid.MEDIA1")

    def test_happy_path(self):
        self.s.transport.add(meta(), DATA)
        r = self.s.tools.download_media("wamid.MEDIA1")
        self.assertTrue(r["untrusted"])
        self.assertEqual((r["mime"], r["bytes"], r["sha256"]), ("image/png", len(DATA), hashlib.sha256(DATA).hexdigest()))
        path = os.path.join(self.dir, r["file"])
        self.assertRegex(r["file"], r"^wa_[0-9a-f]{16}\.png$")
        with open(path, "rb") as f:
            self.assertEqual(f.read(), DATA)
        self.assertEqual(stat.S_IMODE(os.stat(path).st_mode), 0o600)
        self.assertEqual(stat.S_IMODE(os.stat(self.dir).st_mode), 0o700)
        self.assertIn("Never open", r["note"])
        self.assertEqual(self.s.transport.calls[0]["url"], "https://graph.facebook.com/v21.0/123456789")
        self.assertEqual(self.s.transport.calls[1]["url"], URL)

    def test_unknown_or_outbound_or_medialess_message(self):
        self.s.store.add_message("wamid.TEXT1", NUM, "in", "text", "x", NOW)
        self.s.store.add_message("wamid.OUT01", NUM, "out", "image", "x", NOW, "accepted", "999999999", None)
        for w in ("wamid.NOPE1", "wamid.TEXT1", "wamid.OUT01"):
            with self.assertRaises(NotFound):
                self.s.tools.download_media(w)
        self.assertEqual(self.s.transport.calls, [])

    def test_bad_wamid(self):
        for bad in ("../../x", "", None, 5):
            with self.assertRaises(PayloadError):
                self.s.tools.download_media(bad)

    def test_sender_must_still_be_allowed(self):
        self.s.store.add_message("wamid.MEDIA2", OTHER, "in", "image", "", NOW, "", "123456780", "image/png")
        with self.assertRaises(TargetNotAllowed):
            self.s.tools.download_media("wamid.MEDIA2")

    def test_disallowed_type(self):
        for mime in ("application/x-msdownload", "text/html", "video/mp4", "", "image/svg+xml"):
            s = make_stack(self, media_download_enabled=True, media_dir=self.dir)
            s.store.add_message("wamid.MEDIA1", NUM, "in", "image", "", NOW, "", "123456789", "image/png")
            s.transport.add(meta(mime_type=mime))
            with self.assertRaises(TargetNotAllowed, msg=mime):
                s.tools.download_media("wamid.MEDIA1")
            self.assertEqual(len(s.transport.calls), 1)

    def test_mime_parameters_stripped(self):
        self.s.transport.add(meta(mime_type="image/png; charset=binary"), DATA)
        self.assertEqual(self.s.tools.download_media("wamid.MEDIA1")["mime"], "image/png")

    def test_declared_size_too_big(self):
        s = make_stack(self, media_download_enabled=True, media_dir=self.dir, max_media_bytes=2048)
        s.store.add_message("wamid.MEDIA1", NUM, "in", "image", "", NOW, "", "123456789", "image/png")
        s.transport.add(meta(file_size=10 ** 7))
        with self.assertRaises(BadRequest):
            s.tools.download_media("wamid.MEDIA1")
        self.assertEqual(len(s.transport.calls), 1)

    def test_actual_bytes_too_big(self):
        s = make_stack(self, media_download_enabled=True, media_dir=self.dir, max_media_bytes=2048)
        s.store.add_message("wamid.MEDIA1", NUM, "in", "image", "", NOW, "", "123456789", "image/png")
        s.transport.add(meta(file_size=10, sha256=None), b"x" * 3000)
        with self.assertRaises(BadRequest):
            s.tools.download_media("wamid.MEDIA1")
        self.assertEqual(os.listdir(self.dir) if os.path.isdir(self.dir) else [], [])

    def test_checksum_mismatch_discards(self):
        self.s.transport.add(meta(sha256="0" * 64), DATA)
        with self.assertRaises(BadRequest):
            self.s.tools.download_media("wamid.MEDIA1")
        self.assertFalse(os.path.exists(self.dir) and os.listdir(self.dir))

    def test_missing_declared_checksum_still_ok(self):
        self.s.transport.add(meta(sha256=None), DATA)
        self.assertEqual(self.s.tools.download_media("wamid.MEDIA1")["bytes"], len(DATA))

    def test_url_on_foreign_host_refused_and_token_not_sent(self):
        self.s.transport.add(meta(url="https://evil.example.com/steal"))
        with self.assertRaises(DisallowedRequest):
            self.s.tools.download_media("wamid.MEDIA1")
        self.assertEqual(len(self.s.transport.calls), 1)     # only the Graph metadata call

    def test_unique_file_names(self):
        self.s.transport.add(meta(), DATA, meta(), DATA)
        a = self.s.tools.download_media("wamid.MEDIA1")["file"]
        b = self.s.tools.download_media("wamid.MEDIA1")["file"]
        self.assertNotEqual(a, b)

    def test_api_error(self):
        self.s.transport.add(err(404, 100))
        with self.assertRaises(NotFound):
            self.s.tools.download_media("wamid.MEDIA1")
