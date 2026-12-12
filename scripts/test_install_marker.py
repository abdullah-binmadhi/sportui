import unittest

from install_marker import valid_marker_contents


class InstallMarkerTests(unittest.TestCase):
    def test_accepts_exact_installer_tags(self):
        self.assertTrue(valid_marker_contents(b"rolling\n"))
        self.assertTrue(valid_marker_contents(b"v0.0.0\n"))
        self.assertTrue(valid_marker_contents(b"v1.20.300\n"))
        self.assertTrue(valid_marker_contents(b"v18446744073709551615.0.0"))

    def test_rejects_noncanonical_or_unsupported_tags(self):
        for marker in (
            b"rolling\n\n",
            b" rolling\n",
            b"v01.2.3\n",
            b"v1.2\n",
            b"v1.2.3-rc.1\n",
            b"v18446744073709551616.0.0\n",
            b"v1.2.3\r\n",
            b"sportui-installer-v1\n",
        ):
            with self.subTest(marker=marker):
                self.assertFalse(valid_marker_contents(marker))


if __name__ == "__main__":
    unittest.main()
