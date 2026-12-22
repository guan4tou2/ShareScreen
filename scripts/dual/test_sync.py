import sys
import unittest
from unittest.mock import patch
from contextlib import redirect_stderr
from io import StringIO
import sync


class Signals(unittest.TestCase):
    def test_encoding(self):
        for enc in ("utf-8", "utf-8-sig", "utf-16"):
            for state in sync.STATES:
                self.assertEqual(sync.parse_state((state + "\r\n").encode(enc)), state)
        self.assertEqual(sync.parse_state(b"READY_BAD"), "UNKNOWN")

    def test_reject_out_of_order(self):
        with patch.object(sys, "argv", ["sync", "--windows", "user@host", "--send", "INPUT_ZH"]), \
             patch.object(sync.subprocess, "check_output", return_value=b"READY"), \
             patch.object(sync.subprocess, "run") as send, redirect_stderr(StringIO()):
            with self.assertRaises(SystemExit):
                sync.main()
            send.assert_not_called()

    def test_ready_to_connected(self):
        with patch.object(sys, "argv", ["sync", "--windows", "user@host", "--send", "START", "--wait", "CONNECTED"]), \
             patch.object(sync.subprocess, "check_output", side_effect=[b"READY", b"CONNECTED"]), \
             patch.object(sync.subprocess, "run") as send:
            self.assertEqual(sync.main(), 0)
            self.assertIn("WriteAllText", send.call_args.args[0][-1])
            self.assertIn("'START'", send.call_args.args[0][-1])
