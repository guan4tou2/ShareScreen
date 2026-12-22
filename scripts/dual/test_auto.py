import unittest
import auto


class Addresses(unittest.TestCase):
    def test_unique(self):
        self.assertEqual(auto.unique_link("169.254.1.3\r\n169.254.1.3"), "169.254.1.3")

    def test_refuses_ambiguity_or_invalid(self):
        for data in ("", "192.168.1.3", "169.254.1.3 169.254.2.4", "169.254.256.2"):
            with self.subTest(data=data), self.assertRaises(ValueError):
                auto.unique_link(data)
