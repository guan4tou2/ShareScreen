import unittest
from rule import command


class TestRule(unittest.TestCase):
    def setUp(self):
        self.args = ["ShareScreen-Test-1234567890abcdef", "paired_hosts-1234.exe",
                     "169.254.1.1", "169.254.1.2", 49232]

    def test_scope(self):
        s = command(*self.args)
        for text in ("-Program $path", "-RemoteAddress '169.254.1.2'", "-LocalPort 49232",
                     "-LocalAddress '169.254.1.1'", "-InterfaceAlias $adapter.Name",
                     "-PolicyStore ActiveStore", "finally", "Remove-NetFirewallRule", "WaitForExit(20000)"):
            self.assertIn(text, s)

    def test_denied(self):
        for index, value in [(0,"../other"), (1,"ShareScreenAgent.exe"), (2,"127.0.0.1"),
                             (3,"169.254.1.1"),(4,53001),(4,80),(4,65536)]:
            values = self.args.copy()
            values[index] = value
            with self.subTest(index=index,value=value), self.assertRaises(ValueError):
                command(*values)
