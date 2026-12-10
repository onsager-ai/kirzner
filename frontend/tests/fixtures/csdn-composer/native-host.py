#!/usr/bin/env python3
"""Offline browser fixture. The fixture key and account are synthetic."""
import hashlib
import hmac
import json
from pathlib import Path
import secrets
import sqlite3
import struct
import sys
import time

FIXTURE = Path(__file__).resolve().parent
EXTENSION = json.loads((FIXTURE / "extension-key.json").read_text())["id"]
DESTINATION = "https://kirzner-csdn-fixture.invalid/md/"
TITLE = "Synthetic CSDN article"
BODY = "## Synthetic Markdown\n\nFixture body."
ACCOUNT = "synthetic-account"
ASSETS = [hashlib.sha256(b"synthetic asset").hexdigest()]


def canonical(value):
    return json.dumps(value, sort_keys=True, separators=(",", ":")).encode()


def digest(value):
    return hashlib.sha256(canonical(value)).hexdigest()


def sign(key, scope):
    return hmac.digest(key, b"kirzner.csdn.synthetic.fill.v1\0" + canonical(scope), "sha256")


def now():
    return time.time_ns() // 1_000_000


def seed(db, scenario):
    source = {
        "action": "csdn.fill",
        "account": ACCOUNT,
        "origin": "https://kirzner-csdn-fixture.invalid",
        "destination": DESTINATION,
        "attempt": "synthetic-attempt",
        "version": 1,
        "review_hash": digest({"title": TITLE, "body": BODY}),
        "package_digest": digest({"title": TITLE, "body": BODY, "assets": ASSETS}),
        "asset_digests": ASSETS,
    }
    grant = {
        **source,
        "expires_at": now() + (120_000 if scenario != "expired" else -1),
        "grant": secrets.token_hex(16),
    }
    key = secrets.token_bytes(32)
    signature = sign(key, grant)
    if scenario == "tampered":
        grant["version"] += 1
    if scenario == "stale":
        source["asset_digests"] = []
    active_account = {
        "missing_account": None,
        "wrong_account": "different-fixture-account",
    }.get(scenario, ACCOUNT)
    outcome = scenario if scenario in ("unknown", "cancelled") else "unused"
    with db:
        db.execute("""CREATE TABLE IF NOT EXISTS fixture (
                      slot INTEGER PRIMARY KEY CHECK (slot = 1),
                      source TEXT, active_account TEXT, scope TEXT, key BLOB,
                      signature BLOB, outcome TEXT)""")
        db.execute(
            "INSERT OR REPLACE INTO fixture VALUES (1, ?, ?, ?, ?, ?, ?)",
            (canonical(source), active_account, canonical(grant), key, signature, outcome),
        )


def handle(db, request):
    if request == {"command": "status"}:
        return "ready", {}
    db.execute("BEGIN IMMEDIATE")
    with db:
        raw_source, account, raw_grant, key, signature, outcome = db.execute(
            "SELECT source, active_account, scope, key, signature, outcome FROM fixture"
        ).fetchone()
        grant = json.loads(raw_grant)
        binding = {name: value for name, value in grant.items()
                   if name not in ("expires_at", "grant")}
        if (not hmac.compare_digest(sign(key, grant), signature)
                or binding != json.loads(raw_source)
                or grant["account"] != account
                or grant["expires_at"] <= now()):
            return "rejected", {}
        if request == {"command": "claim"}:
            if outcome != "unused":
                return ("unknown" if outcome == "unknown" else "rejected"), {}
            db.execute("UPDATE fixture SET outcome = 'unknown' WHERE slot = 1")
            return "claimed", {
                "title": TITLE, "body": BODY, "destination": DESTINATION,
                "grant": grant["grant"], "expires_at": grant["expires_at"],
            }
        for result in ("prepared", "not_filled", "unknown"):
            if request != {"command": "receipt", "grant": grant["grant"], "outcome": result}:
                continue
            if outcome == "unknown":
                db.execute("UPDATE fixture SET outcome = ? WHERE slot = 1", (result,))
                return result, {}
            if outcome == result:
                return outcome, {}
        return "rejected", {}


def serve(db, caller):
    if caller != f"chrome-extension://{EXTENSION}/":
        return
    header = sys.stdin.buffer.read(4)
    if len(header) != 4:
        return
    size, = struct.unpack("=I", header)
    if not 0 < size <= 1024:
        return
    raw_request = sys.stdin.buffer.read(size)
    state, fields = handle(db, json.loads(raw_request))
    response = canonical({"state": state, **fields})
    sys.stdout.buffer.write(struct.pack("=I", len(response)) + response)
    sys.stdout.buffer.flush()


if __name__ == "__main__":
    with sqlite3.connect(sys.argv[1]) as db:
        if len(sys.argv) == 4 and sys.argv[2] == "seed":
            seed(db, sys.argv[3])
        elif sys.argv[2:] == ["outcome"]:
            print(db.execute("SELECT outcome FROM fixture").fetchone()[0])
        elif len(sys.argv) == 3:
            serve(db, sys.argv[2])
