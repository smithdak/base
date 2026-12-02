#!/usr/bin/env python3
"""Backfill `base.event/v1` events from retained Base artifacts (W-0062).

Only real evidence becomes an event:

- `verifier.result` from `.base/runs/*/evidence/verifications/*.json`, bound to the receipt digest;
- `approval.decision` from `.base/runs/*/approvals/*.md` with an `at:` timestamp and digest;
- `work.move` to `done` from `item.md` frontmatter, dated by the last commit touching the item.

Runs with no `W-NNNN` reference in `result.md` produce no metric-bearing events and are reported as
skipped. No `run.start`, `cost.tick`, or `approval.request` events are invented: their absence must
surface as `inconclusive` in the metrics.
"""

from __future__ import annotations

import argparse
import hashlib
import json
import re
import subprocess
import sys
from datetime import datetime, timezone
from pathlib import Path

WORK_ITEM = re.compile(r"\bW-\d{4}\b")


def to_utc(value: str) -> str | None:
    try:
        parsed = datetime.fromisoformat(value.replace("Z", "+00:00"))
    except ValueError:
        return None
    if parsed.tzinfo is None:
        parsed = parsed.replace(tzinfo=timezone.utc)
    return parsed.astimezone(timezone.utc).strftime("%Y-%m-%dT%H:%M:%S.") + f"{parsed.microsecond // 1000:03d}Z"


def sha256(path: Path) -> str:
    return hashlib.sha256(path.read_bytes()).hexdigest()


def git_time(root: Path, relative: str) -> str | None:
    result = subprocess.run(
        ["git", "-C", str(root), "log", "-1", "--format=%cI", "--", relative],
        capture_output=True,
        text=True,
        check=False,
    )
    value = result.stdout.strip()
    return to_utc(value) if value else None


def work_item_of(run_dir: Path) -> str | None:
    result = run_dir / "result.md"
    if not result.is_file():
        return None
    match = WORK_ITEM.search(result.read_text(encoding="utf-8"))
    return match.group(0) if match else None


def parse_frontmatter(text: str) -> dict[str, str]:
    if not text.startswith("---"):
        return {}
    _, body = text.split("---", 1)[0], text.split("---", 1)[1]
    fields: dict[str, str] = {}
    for line in body.splitlines():
        if ":" in line:
            key, value = line.split(":", 1)
            fields[key.strip()] = value.strip()
    return fields


def parse_approval(text: str) -> dict[str, str]:
    fields: dict[str, str] = {}
    for line in text.splitlines():
        line = line.strip()
        if line.startswith("- ") and ":" in line:
            key, value = line[2:].split(":", 1)
            fields[key.strip()] = value.strip()
    return fields


def event(kind: str, ts: str, attrs: dict, run: str | None, item: str | None, harness: str | None) -> dict:
    payload = {"schema": "base.event/v1", "ts": ts, "type": kind, "session": "backfill", "attrs": attrs}
    if run:
        payload["run"] = run
    if item:
        payload["work_item"] = item
    if harness:
        payload["harness"] = harness
    return payload


def main() -> int:
    parser = argparse.ArgumentParser()
    parser.add_argument("--root", default=".", help="repository root")
    parser.add_argument("--spool", help="output spool file (default .base/observe/spool/backfill.jsonl)")
    parser.add_argument("--dry-run", action="store_true")
    args = parser.parse_args()

    root = Path(args.root).resolve()
    spool = Path(args.spool) if args.spool else root / ".base/observe/spool/backfill.jsonl"

    harnesses: dict[str, str] = {}
    history = root / ".base/history.jsonl"
    if history.is_file():
        for line in history.read_text(encoding="utf-8").splitlines():
            try:
                record = json.loads(line)
            except json.JSONDecodeError:
                continue
            if record.get("slug"):
                harnesses[record["slug"]] = record.get("harness", "")

    events: list[dict] = []
    counts = {"verifier": 0, "approval": 0, "work_move": 0, "skipped": 0}

    runs = sorted((root / ".base/runs").glob("*")) if (root / ".base/runs").is_dir() else []
    for run_dir in runs:
        if not run_dir.is_dir():
            continue
        slug = run_dir.name
        harness = harnesses.get(slug) or None
        item = work_item_of(run_dir)
        if item is None:
            counts["skipped"] += 1
            # Still count receipts? They cannot be attributed to an item, so they are not emitted.
            continue

        for receipt in sorted((run_dir / "evidence/verifications").glob("*.json")):
            if receipt.name.endswith(".dsse.json"):
                continue
            try:
                payload = json.loads(receipt.read_text(encoding="utf-8"))
            except json.JSONDecodeError:
                counts["skipped"] += 1
                continue
            ts = to_utc(payload.get("finished_at", ""))
            if not ts:
                counts["skipped"] += 1
                continue
            checks = payload.get("checks") or []
            verdict = payload.get("verdict", "inconclusive")
            if verdict not in ("pass", "fail"):
                verdict = "inconclusive"
            started = payload.get("started_at")
            duration = 0
            if started:
                try:
                    duration = int(
                        (
                            datetime.fromisoformat(payload["finished_at"].replace("Z", "+00:00"))
                            - datetime.fromisoformat(started.replace("Z", "+00:00"))
                        ).total_seconds()
                        * 1000
                    )
                except ValueError:
                    duration = 0
            events.append(
                event(
                    "verifier.result",
                    ts,
                    {
                        "suite": payload.get("suite", "unknown"),
                        "outcome": verdict,
                        "checks_total": len(checks),
                        "checks_failed": sum(1 for check in checks if check.get("verdict") != "pass"),
                        "duration_ms": max(duration, 0),
                        "receipt_sha256": sha256(receipt),
                    },
                    slug,
                    item,
                    harness,
                )
            )
            counts["verifier"] += 1

        for approval in sorted((run_dir / "approvals").glob("*.md")):
            if approval.name.endswith(".request"):
                continue
            fields = parse_approval(approval.read_text(encoding="utf-8"))
            ts = to_utc(fields.get("at", ""))
            verdict = fields.get("verdict", "")
            if not ts or verdict not in ("approved", "denied"):
                counts["skipped"] += 1
                continue
            events.append(
                event(
                    "approval.decision",
                    ts,
                    {
                        "gate": fields.get("gate", "unknown"),
                        "verdict": verdict,
                        "actor": "human",
                        "receipt_sha256": sha256(approval),
                    },
                    slug,
                    item,
                    harness,
                )
            )
            counts["approval"] += 1

    for item_file in sorted((root / ".base/work").glob("W-*/item.md")):
        fields = parse_frontmatter(item_file.read_text(encoding="utf-8"))
        if fields.get("status") != "done" or fields.get("verdict") not in ("pass", "fail"):
            continue
        relative = item_file.relative_to(root).as_posix()
        ts = git_time(root, relative)
        if not ts:
            counts["skipped"] += 1
            continue
        events.append(
            event(
                "work.move",
                ts,
                {"from": "review", "to": "done", "verdict": fields["verdict"]},
                None,
                fields.get("id") or item_file.parent.name[:6],
                None,
            )
        )
        counts["work_move"] += 1

    events.sort(key=lambda item: (item["ts"], item["type"], item.get("work_item") or ""))
    if args.dry_run:
        print(json.dumps({"events": len(events), "counts": counts}, indent=2))
        return 0

    spool.parent.mkdir(parents=True, exist_ok=True)
    with spool.open("w", encoding="utf-8") as handle:
        for item in events:
            handle.write(json.dumps(item, separators=(",", ":")) + "\n")
    print(json.dumps({"spool": str(spool), "events": len(events), "counts": counts}, indent=2))
    return 0


if __name__ == "__main__":
    sys.exit(main())
