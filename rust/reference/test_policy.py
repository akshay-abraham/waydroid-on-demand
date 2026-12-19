import unittest
from policy import Policy


def window(number, package):
    return [str(number), 'waydroid.' + package, '', '']


class LifecycleTests(unittest.TestCase):
    def test_two_apps_closing_one_keeps_android(self):
        p = Policy()
        p.launch('com.economist.lamarr', 0)
        p.snapshot([window(1, 'com.economist.lamarr'), window(2, 'com.audible.application')], 2)
        p.snapshot([window(2, 'com.audible.application')], 20)
        self.assertFalse(p.tick(21)[0])

    def test_last_close_waits_then_stops(self):
        p = Policy()
        p.snapshot([window(1, 'com.economist.lamarr')], 0)
        p.snapshot([], 5)
        p.snapshot([], 15)
        self.assertFalse(p.tick(19)[0])
        self.assertTrue(p.tick(20)[0])

    def test_reopen_cancels_shutdown(self):
        p = Policy()
        p.snapshot([], 0)
        p.launch('com.audible.application', 14)
        p.snapshot([], 20)
        self.assertFalse(p.tick(21)[0])

    def test_minimized_window_still_counts(self):
        p = Policy()
        # KWin windowList includes minimized and other-workspace windows.
        p.snapshot([window(1, 'com.audible.application')], 100)
        self.assertFalse(p.tick(101)[0])

    def test_missing_monitor_never_stops(self):
        p = Policy()
        self.assertFalse(p.tick(1000)[0])
        p.snapshot([], 0)
        self.assertFalse(p.tick(20)[0])
        p.snapshot([], 21)
        self.assertFalse(p.tick(22)[0])

    def test_slow_startup_and_timeout(self):
        p = Policy()
        p.launch('com.economist.lamarr', 0)
        p.snapshot([], 100)
        self.assertFalse(p.tick(101)[0])
        p.snapshot([], 179)
        stop, expired = p.tick(180)
        self.assertFalse(stop)
        self.assertEqual(expired, ['com.economist.lamarr'])
        p.snapshot([], 193)
        self.assertTrue(p.tick(195)[0])

    def test_unrelated_linux_windows_do_not_keep_android_alive(self):
        p = Policy()
        p.snapshot([['1', 'firefox', '', 'org.mozilla.firefox']], 0)
        p.snapshot([['1', 'firefox', '', 'org.mozilla.firefox']], 14)
        self.assertTrue(p.tick(15)[0])

    def test_multiple_windows_of_same_app(self):
        p = Policy()
        p.snapshot([window(1, 'com.economist.lamarr'), window(2, 'com.economist.lamarr')], 0)
        p.snapshot([window(2, 'com.economist.lamarr')], 20)
        self.assertFalse(p.tick(21)[0])

    def test_launches_and_busy_work_block_shutdown(self):
        p = Policy()
        p.snapshot([], 0)
        p.snapshot([], 14)
        self.assertFalse(p.tick(15, busy=True)[0])

    def test_recognizes_shared_waydroid_window(self):
        p = Policy()
        p.snapshot([['1', 'Waydroid', '', '']], 0)
        self.assertEqual(p.windows, {'1'})
        self.assertFalse(p.tick(1)[0])


if __name__ == '__main__':
    unittest.main()
