#!/usr/bin/env python3
"""Scripted Base runner (W-0074/W-0076): fixed base.event/v1 stream, no model or network."""

import argparse
import json
import os
import sys
import time

parser = argparse.ArgumentParser()
parser.add_argument("--work-item", required=True)
parser.add_argument("--scenario", default="ok")
parser.add_argument("--event-file")
args = parser.parse_args()

work_item = args.work_item
events = [
    {
        "schema": "base.event/v1",
        "ts": "2026-12-02T12:00:00.000Z",
        "type": "run.start",
        "run": "scripted-run",
        "work_item": work_item,
        "attrs": {"pipeline": "delivery"},
    },
    {
        "schema": "base.event/v1",
        "ts": "2026-12-02T12:00:01.000Z",
        "type": "session.tool",
        "attrs": {
            "tool": "Bash",
            "capability": "shell.exec",
            "decision": "allow",
        },
    },
    {
        "schema": "base.event/v1",
        "ts": "2026-12-02T12:00:02.000Z",
        "type": "verifier.result",
        "run": "scripted-run",
        "work_item": work_item,
        "attrs": {
            "suite": "base",
            "outcome": "pass",
            "checks_total": 1,
            "checks_failed": 0,
            "duration_ms": 5,
        },
    },
    {
        "schema": "base.event/v1",
        "ts": "2026-12-02T12:00:03.000Z",
        "type": "run.end",
        "run": "scripted-run",
        "work_item": work_item,
        "attrs": {"outcome": "completed", "duration_ms": 10},
    },
]

if args.scenario == "crash":
    events = events[:1]

if args.scenario in ("spend", "tokens"):
    cost = {
        "schema": "base.event/v1",
        "ts": "2026-12-02T12:00:01.500Z",
        "type": "cost.tick",
        "run": "scripted-run",
        "work_item": work_item,
        "attrs": {
            "tokens_in": 1000,
            "tokens_out": 500,
            "model": "scripted",
            "source": "measured",
        },
    }
    if args.scenario == "spend":
        cost["attrs"]["usd"] = 6.0
    events.insert(1, cost)

lines = [json.dumps(event, separators=(",", ":")) for event in events]
if args.event_file:
    mode = "a" if os.environ.get("BASE_RESUME") == "1" else "w"
    with open(args.event_file, mode, encoding="utf-8") as handle:
        handle.write("\n".join(lines) + "\n")
else:
    print("\n".join(lines))

if args.scenario == "crash":
    sys.exit(30)
if args.scenario == "spend":
    time.sleep(30)
if args.scenario == "budget":
    sys.exit(20)
if args.scenario == "denied":
    sys.exit(10)
sys.exit(0)
