#!/usr/bin/env python3
"""Base runner adapter for DeepSeek Harness (W-0079/W-0084).

Probe mode (default) proves canon export and the event protocol without a model. Live mode runs
`dsh headless --json <task>` and translates its NDJSON into base.event/v1.
"""

import argparse
import hashlib
import json
import os
import shutil
import subprocess
import sys
from datetime import datetime, timezone
from pathlib import Path

parser = argparse.ArgumentParser()
parser.add_argument("--work-item", required=True)
parser.add_argument("--event-file")
parser.add_argument("--canon-file")
parser.add_argument("--base", default="base")
parser.add_argument("--dsh", default="dsh")
parser.add_argument("--task", default="")
parser.add_argument("--transcript")
parser.add_argument("--permission-mode", default="workspace-write")
parser.add_argument("--approval-policy", default="never")
parser.add_argument("--live", action="store_true")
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


def event(kind, attrs):
    return {
        "schema": "base.event/v1",
        "ts": now(),
        "type": kind,
        "run": RUN,
        "work_item": args.work_item,
        "attrs": attrs,
    }


def write_events(events):
    mode = "a" if os.environ.get("BASE_RESUME") == "1" else "w"
    with open(EVENT_FILE, mode, encoding="utf-8") as handle:
        for item in events:
            handle.write(json.dumps(item, separators=(",", ":")) + "\n")


def run_live(task):
    executable = shutil.which(args.dsh) or (args.dsh if os.path.isfile(args.dsh) else None)
    if executable is None:
        return None, "dsh CLI not found; live DSH runs are unavailable in this environment"
    tail = [
        "headless",
        "--json",
        "--permission-mode",
        args.permission_mode,
        "--approval-policy",
        args.approval_policy,
        task,
    ]
    if str(executable).lower().endswith((".cmd", ".bat")):
        # Desktop shim: bypass cmd.exe quoting by invoking the Electron node entry directly.
        launcher = Path(executable)
        resources = launcher.parents[3]
        electron = resources.parent / "DeepSeek Harness.exe"
        cli_js = (
            resources
            / "app.asar/dsh/node_modules/@deepseek-ai/dsh-desktop-host/lib/cli.js"
        )
        if electron.is_file():
            child_env = os.environ.copy()
            child_env["ELECTRON_RUN_AS_NODE"] = "1"
            proc = subprocess.run(
                [str(electron), "--expose-internals", str(cli_js), *tail],
                cwd=REPO,
                capture_output=True,
                text=True,
                env=child_env,
            )
        else:
            line = "cmd /c " + subprocess.list2cmdline([executable, *tail])
            proc = subprocess.run(line, cwd=REPO, capture_output=True, text=True, shell=True)
    else:
        proc = subprocess.run([executable, *tail], cwd=REPO, capture_output=True, text=True)
    if args.transcript:
        with open(args.transcript, "w", encoding="utf-8") as handle:
            handle.write(proc.stdout)
            if proc.stderr:
                handle.write("\n# stderr\n" + proc.stderr)
    final = None
    for line in proc.stdout.splitlines():
        try:
            record = json.loads(line)
        except json.JSONDecodeError:
            continue
        if record.get("type") == "final":
            final = record
    if proc.returncode != 0:
        reason = ""
        if final and isinstance(final.get("reason"), dict):
            reason = final["reason"].get("error", {}).get("message", "")
        return None, reason or proc.stderr.strip() or f"dsh exited {proc.returncode}"
    return final, None


data, error = export_canon()
if error:
    write_events([event("run.end", {"outcome": "failed"})])
    print(error, file=sys.stderr)
    sys.exit(30)

canon_bytes = json.dumps(data, sort_keys=True).encode()
canon_sha = hashlib.sha256(canon_bytes).hexdigest()
if args.canon_file:
    with open(args.canon_file, "wb") as handle:
        handle.write(canon_bytes)

events = [event("run.start", {"pipeline": "dsh", "runner": "dsh"})]
outcome = "completed"
reason = None

if args.live:
    task = args.task or f"Deliver work item {args.work_item} following the loaded canon."
    _, error = run_live(task)
    if error:
        outcome = "failed"
        reason = error
    events.append(
        event(
            "session.tool",
            {
                "tool": "dsh",
                "capability": "fs.write",
                "decision": "allow",
            },
        )
    )
else:
    events.append(
        event(
            "session.tool",
            {"tool": "dsh", "capability": "fs.read", "decision": "allow"},
        )
    )

events.append(event("run.end", {"outcome": outcome}))
write_events(events)
if reason:
    print(reason, file=sys.stderr)
if outcome != "completed":
    sys.exit(30)
