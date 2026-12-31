"""Bounded gateway admission with priority for tool follow-ups."""

import threading
from collections import deque


class GatewayGate:
    """Serialize requests and bound queued work without a native dependency."""

    def __init__(self, waiting):
        self.local = threading.local()
        self.condition = threading.Condition()
        self.issued = 0
        self.serving = 0
        self.capacity = waiting + 1
        self.peak = 0
        self.rejected = 0
        self.busy = False
        self.stopping = False
        self.ordinary = deque()
        self.followups = deque()
        self.consecutive_followups = 0

    def shutdown(self):
        with self.condition:
            self.stopping = True
            self.condition.notify_all()

    def pause_if_idle(self):
        """Close admission atomically when a restart can preserve every request."""
        with self.condition:
            if self.stopping or self.issued != self.serving:
                return False
            self.stopping = True
            return True

    def resume(self):
        """Reopen the original backend if a replacement could not be prepared."""
        with self.condition:
            self.stopping = False
            self.condition.notify_all()

    def wait_idle(self, timeout):
        with self.condition:
            return self.condition.wait_for(
                lambda: self.issued == self.serving, timeout
            )

    def outstanding(self):
        with self.condition:
            return self.issued - self.serving

    def statistics(self):
        with self.condition:
            return dict(
                admission_capacity=self.capacity,
                admission_peak=self.peak,
                admission_rejected=self.rejected,
            )

    def _next(self):
        if self.followups and (
            not self.ordinary or self.consecutive_followups < 2
        ):
            return self.followups
        return self.ordinary

    def acquire_for(self, payload):
        messages = (
            payload.get("messages") if isinstance(payload, dict) else None
        )
        followup = (
            isinstance(messages, list)
            and bool(messages)
            and isinstance(messages[-1], dict)
            and messages[-1].get("role") == "tool"
        )
        return self.acquire(followup=followup)

    def acquire(self, blocking=False, *, followup=False):
        with self.condition:
            if self.stopping:
                return False
            permit = self.issued - self.serving < self.capacity
            if not permit:
                self.rejected += 1
                return False
            ticket = self.issued
            self.issued += 1
            self.peak = max(self.peak, self.issued - self.serving)
            queue = self.followups if followup else self.ordinary
            queue.append(ticket)
            try:
                self.condition.wait_for(
                    lambda: (
                        self.stopping
                        or (not self.busy and self._next()[0] == ticket)
                    )
                )
                if self.stopping:
                    queue.remove(ticket)
                    self.serving += 1
                    self.condition.notify_all()
                    return False
            except BaseException:
                queue.remove(ticket)
                self.serving += 1
                self.condition.notify_all()
                raise
            queue.popleft()
            self.busy = True
            self.local.permit = permit
            self.consecutive_followups = (
                self.consecutive_followups + 1 if followup else 0
            )
            return True

    def release(self):
        with self.condition:
            del self.local.permit
            self.busy = False
            self.serving += 1
            self.condition.notify_all()


# Historical evidence readers import this name. No native library is loaded.
FusedGate = GatewayGate
