import socket
import unittest
from mediator import checked_pin, Denied

class PinTests(unittest.TestCase):
    def test_exact_fixture_pin(self):
        self.assertEqual(checked_pin("172.30.0.2", [(socket.AF_INET,"172.30.0.2")]),"172.30.0.2")
    def test_denied_addresses(self):
        for value in ("127.0.0.1","169.254.169.254","0.0.0.0","224.0.0.1","192.0.2.1",
                      "100.64.0.1","::1","::ffff:172.30.0.2","2001:db8::1","8.8.8.8"):
            with self.subTest(value=value),self.assertRaises(Denied):
                checked_pin(value, [(socket.AF_INET,value)])
    def test_rebinding_and_mixed_answers(self):
        for answers in ([],[(socket.AF_INET,"172.30.0.3")],
                        [(socket.AF_INET,"172.30.0.2"),(socket.AF_INET,"172.30.0.3")],
                        [(socket.AF_INET,"172.30.0.2"),(socket.AF_INET6,"::ffff:172.30.0.2")]):
            with self.subTest(answers=answers),self.assertRaises(Denied):
                checked_pin("172.30.0.2",answers)
if __name__=="__main__":
    unittest.main()
