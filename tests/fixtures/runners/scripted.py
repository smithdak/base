#!/usr/bin/env python3
"""Scripted Base runner (W-0074/W-0076): fixed base.event/v1 stream, no model or network."""

import argparse
import json
import os
import subprocess
import sys
import time

parser = argparse.ArgumentParser()
parser.add_argument("--work-item", required=True)
parser.add_argument("--scenario", default="ok")
parser.add_argument("--event-file")
parser.add_argument("--marker")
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

if args.scenario in ("spend", "tokens", "tree"):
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
    if args.scenario in ("spend", "tree"):
        cost["attrs"]["usd"] = 6.0
    events.insert(1, cost)

if args.scenario == "usd4":
    events.insert(
        1,
        {
            "schema": "base.event/v1",
            "ts": "2026-12-02T12:00:01.500Z",
            "type": "cost.tick",
            "run": "scripted-run",
            "work_item": work_item,
            "attrs": {"usd": 4.0, "source": "measured"},
        },
    )

if args.scenario == "negative":
    events.insert(
        1,
        {
            "schema": "base.event/v1",
            "ts": "2026-12-02T12:00:01.500Z",
            "type": "cost.tick",
            "run": "scripted-run",
            "work_item": work_item,
            "attrs": {"usd": -1000.0, "source": "measured"},
        },
    )

if args.scenario == "overflow":
    for offset in range(2):
        events.insert(
            1 + offset,
            {
                "schema": "base.event/v1",
                "ts": "2026-12-02T12:00:01.500Z",
                "type": "cost.tick",
                "run": "scripted-run",
                "work_item": work_item,
                "attrs": {"tokens_in": 18446744073709551615, "source": "measured"},
            },
        )

lines = [json.dumps(event, separators=(",", ":")) for event in events]
if args.event_file:
    mode = "a" if os.environ.get("BASE_RESUME") == "1" else "w"
    with open(args.event_file, mode, encoding="utf-8") as handle:
        handle.write("\n".join(lines) + "\n")
else:
    print("\n".join(lines))

if args.scenario in ("crash", "usd4"):
    sys.exit(30)
if args.scenario == "tree":
    # A descendant that outlives the direct child: the supervisor must kill the whole tree.
    if args.marker:
        subprocess.Popen(
            [
                sys.executable,
                "-c",
                "import time; time.sleep(5); open(r'%s','w').write('survived')"
                % args.marker,
            ]
        )
    time.sleep(30)
if args.scenario == "sleepy":
    time.sleep(8)
if args.scenario == "spend":
    time.sleep(30)
if args.scenario == "budget":
    sys.exit(20)
if args.scenario == "denied":
    sys.exit(10)
sys.exit(0)
