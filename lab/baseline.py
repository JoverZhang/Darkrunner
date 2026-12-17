"""Check the operator's independent sample list against a single Darkrunner archive."""

from collections import Counter
from decimal import Decimal, InvalidOperation
import re
from typing import NamedTuple


class Sample(NamedTuple):
    kind: str
    sender: str
    type: str
    value: str  # Exact text or the linked image's SHA-256 digest.


def verify_baseline(db, *, platform, account, peers, since, until, required):
    """Check a stable archive snapshot and return extra message counts by chat.

    The caller supplies the exact authorized peers by kind, the half-open time
    interval and canonical sender IDs from an independent ledger. Source-side
    scope enforcement and verification of the image bytes are separate checks.
    """
    sizes = {"direct": 7, "group": 5}
    if (platform not in ("wechat", "qq") or not account or not peers or peers.keys() - sizes.keys()
            or not all(peers.values()) or len(set(peers.values())) != len(peers) or since >= until):
        raise ValueError("invalid baseline scope")
    required = list(required)
    counts = Counter((s.kind, s.type) for s in required)
    senders = {s.sender for s in required}
    if (len(senders) != 2 or not all(senders) or len(required) != sum(sizes[k] for k in peers)
            or any(counts[k, "image"] != 1 or counts[k, "text"] != sizes[k] - 1 for k in peers)
            or any({s.sender for s in required if s.kind == k} != senders for k in peers)):
        raise ValueError("incomplete baseline ledger")

    seen = set()
    remaining = Counter(required)
    extras = dict.fromkeys(peers, 0)
    rows = db.execute("""
        SELECT m.source, m.account, m.kind, m.peer, m.sender, m.source_id, m.timestamp_exact,
               m.type, m.text, i.status, i.sha256, e.seq, (SELECT count(*) FROM v_events)
        FROM v_messages m
        LEFT JOIN v_events e USING (message_key)
        LEFT JOIN v_media i USING (message_key)
    """)
    event_count = 0
    for source, owner, kind, peer, sender, uid, stamp, category, text, state, digest, seq, event_count in rows:
        try:
            timestamp = Decimal(stamp)
        except InvalidOperation:
            raise ValueError("invalid timestamp") from None
        if (source != platform or owner != account or peers.get(kind) != peer or sender not in senders
                or not timestamp.is_finite() or not since <= timestamp < until):
            raise ValueError("message outside authorized scope")
        identity = (kind, uid)
        if not uid or uid == "0" or identity in seen or seq is None:
            raise ValueError("missing or duplicate identity or creation event")
        seen.add(identity)
        if category == "text" and text is not None and state is None:
            value = text
        elif category == "image" and state == "available" and re.fullmatch("[0-9a-f]{64}", digest or ""):
            value = digest
        else:
            raise ValueError("unsupported message or invalid media link")
        sample = Sample(kind, sender, category, value)
        if remaining[sample]:
            remaining[sample] -= 1
        else:
            extras[kind] += 1
    if any(remaining.values()):
        raise ValueError("missing required samples")
    if event_count != len(seen):
        raise ValueError("unexpected creation events")
    return extras
