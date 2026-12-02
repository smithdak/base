#!/usr/bin/env python3
"""Base runner adapter for DeepSeek Harness (W-0079).

Probe mode (default) proves canon export and the event protocol without a model. Live mode invokes
the `dsh` CLI when it is available; there is no `dsh` executable on PATH in the reference workspace,
so live mode reports a runner failure instead of pretending to work.
"""

import argparse
import hashlib
import json
import os
import shutil
import subprocess
import sys
from datetime import datetime, timezone

parser = argparse.ArgumentParser()
parser.add_argument("--work-item", required=True)
parser.add_argument("--event-file")
parser.add_argument("--canon-file")
parser.add_argument("--base", default="base")
parser.add_argument("--live", action="store_true")
parser.add_argument("--prompt", default="")
args = parser.parse_args()


def now():
    stamp = datetime.now(timezone.utc).strftime("%Y-%m-%dT%H:%M:%S.%f")
    return stamp[:-3] + "Z"


RUN = os.environ.get("BASE_RUN_ID", "dsh-run")
REPO = os.getcwd()
EVENT_FILE = args.event_file or os.path.join(
    os.environ.get("BASE_RUN_DIR", "."), "session.jsonl"
)
MODE = "live" if args.live else "probe"


def export_canon():
    proc = subprocess.run(
        [args.base, "canon", "export", "--json"],
        cwd=REPO,
        capture_output=True,
        text=True,
    )
    if proc.returncode != 0:
        return None, proc.stderr.strip() or "canon export failed"
    try:
        data = json.loads(proc.stdout)
    except json.JSONDecodeError as error:
        return None, f"invalid canon export: {error}"
    schema = data.get("schema", "")
    if not str(schema).startswith("base.canon"):
        return None, f"unexpected canon schema {schema!r}"
    return data, None


def event(kind, attrs, **extra):
    payload = {
        "schema": "base.event/v1",
        "ts": now(),
        "type": kind,
        "run": RUN,
        "work_item": args.work_item,
        "attrs": attrs,
    }
    payload.update(extra)
    return payload


def write_events(events):
    mode = "a" if os.environ.get("BASE_RESUME") == "1" else "w"
    with open(EVENT_FILE, mode, encoding="utf-8") as handle:
        for item in events:
            handle.write(json.dumps(item, separators=(",", ":")) + "\n")


data, error = export_canon()
if error:
    write_events([event("run.end", {"outcome": "failed", "reason": error})])
    print(error, file=sys.stderr)
    sys.exit(30)

canon_bytes = json.dumps(data, sort_keys=True).encode()
canon_sha = hashlib.sha256(canon_bytes).hexdigest()
if args.canon_file:
    with open(args.canon_file, "wb") as handle:
        handle.write(canon_bytes)

if args.live and shutil.which("dsh") is None:
    reason = "dsh CLI not found on PATH; live DSH runs are unavailable in this environment"
    write_events([event("run.end", {"outcome": "failed"})])
    print(reason, file=sys.stderr)
    sys.exit(30)

events = [
    event("run.start", {"pipeline": "dsh", "runner": "dsh"}),
    event(
        "session.tool",
        {
            "tool": "dsh",
            "capability": "fs.read",
            "decision": "allow",
        },
    ),
]

outcome = "completed"
reason = None
if args.live:
    prompt = args.prompt or f"Deliver work item {args.work_item} following the loaded canon."
    proc = subprocess.run(["dsh", "exec", prompt], cwd=REPO)
    if proc.returncode != 0:
        outcome = "failed"
        reason = f"dsh exited {proc.returncode}"

end_attrs = {"outcome": outcome}
if reason:
    print(reason, file=sys.stderr)
events.append(event("run.end", end_attrs))
write_events(events)
if outcome != "completed":
    sys.exit(30)
