#!/usr/bin/env python3
"""Scripted Base runner (W-0074): emits a fixed base.event/v1 stream, no model or network."""

import argparse
import json
import sys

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

lines = [json.dumps(event, separators=(",", ":")) for event in events]
if args.event_file:
    with open(args.event_file, "w", encoding="utf-8") as handle:
        handle.write("\n".join(lines) + "\n")
else:
    print("\n".join(lines))

if args.scenario == "budget":
    sys.exit(20)
if args.scenario == "denied":
    sys.exit(10)
sys.exit(0)
