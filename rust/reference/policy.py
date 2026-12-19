"""Window-based lifecycle decisions, independent of KDE and Waydroid."""
from dataclasses import dataclass, field


def android_window(row):
    return any(str(value).lower() == 'waydroid' or
               str(value).lower().startswith('waydroid.')
               for value in row)


@dataclass
class Policy:
    grace: float = 15
    windows: set = field(default_factory=set)
    pending: dict = field(default_factory=dict)
    last_snapshot: float | None = None
    idle_since: float | None = None
    seen_window: bool = False

    def launch(self, package, now):
        self.pending[package] = now + 180
        self.idle_since = None

    def snapshot(self, rows, now):
        self.last_snapshot = now
        self.windows = {str(row[0]) for row in rows if android_window(row[1:])}
        if self.windows:
            self.seen_window = True
            self.idle_since = None
        for package in list(self.pending):
            if any(any(str(v).lower() == 'waydroid.' + package.lower()
                       for v in row[1:]) for row in rows):
                del self.pending[package]
        if not self.windows and not self.pending and self.idle_since is None:
            self.idle_since = now

    def tick(self, now, busy=False):
        expired = [p for p, deadline in self.pending.items() if now >= deadline]
        for package in expired:
            del self.pending[package]
        healthy = self.last_snapshot is not None and now - self.last_snapshot < 12
        if not healthy or busy or self.windows or self.pending:
            self.idle_since = None
            return False, expired
        if self.idle_since is None:
            self.idle_since = now
        return now - self.idle_since >= self.grace, expired
