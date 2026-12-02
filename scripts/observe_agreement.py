#!/usr/bin/env python3
"""Audit the observe metrics against the artifacts they claim to measure (W-0063).

For a sample of done work items, compare two independent views:

- **artifact audit** — the latest verifier receipt in any run whose `result.md` names the item;
- **metric view** — the latest receipt-bound `verifier.result` event in the observe store.

Agreement means both views classify the item the same way (`pass`, `fail`, or `none`). The audit
reads files directly and never trusts the metric's own output.
"""

from __future__ import annotations

import argparse
import hashlib
import json
import re
import sys
from pathlib import Path

WORK = re.compile(r"\bW-\d{4}\b")


def frontmatter(path: Path) -> dict[str, str]:
    text = path.read_text(encoding="utf-8")
    if not text.startswith("---"):
        return {}
    body = text.split("---", 1)[1]
    fields: dict[str, str] = {}
    for line in body.splitlines():
        if ":" in line and not line.startswith(" "):
            key, value = line.split(":", 1)
            fields[key.strip()] = value.strip()
    return fields


def sha256(path: Path) -> str:
    return hashlib.sha256(path.read_bytes()).hexdigest()


def bound_digests(root: Path) -> set[str]:
    digests: set[str] = set()
    for run in (root / ".base/runs").glob("*"):
        for directory in (run / "evidence/verifications", run / "approvals"):
            for path in directory.glob("*"):
                if path.is_file() and not path.name.endswith(".request"):
                    digests.add(sha256(path))
    return digests


def artifact_view(root: Path, item: str) -> str:
    best: tuple[str, str] | None = None
    for run in sorted((root / ".base/runs").glob("*")):
        result = run / "result.md"
        if not result.is_file():
            continue
        text = result.read_text(encoding="utf-8", errors="replace")
        if item not in WORK.findall(text):
            continue
        for receipt in (run / "evidence/verifications").glob("*.json"):
            if receipt.name.endswith(".dsse.json"):
                continue
            try:
                payload = json.loads(receipt.read_text(encoding="utf-8"))
            except json.JSONDecodeError:
                continue
            finished = payload.get("finished_at", "")
            verdict = payload.get("verdict", "none")
            if best is None or finished > best[0]:
                best = (finished, verdict)
    return best[1] if best else "none"


def metric_view(root: Path, item: str, digests: set[str]) -> str:
    best: tuple[str, str] | None = None
    for partition in (root / ".base/observe/events").glob("*.jsonl"):
        for line in partition.read_text(encoding="utf-8").splitlines():
            try:
                event = json.loads(line)
            except json.JSONDecodeError:
                continue
            if event.get("type") != "verifier.result" or event.get("work_item") != item:
                continue
            receipt = event.get("attrs", {}).get("receipt_sha256", "")
            receipt = receipt.removeprefix("sha256:")
            if receipt not in digests:
                continue
            ts = event.get("ts", "")
            if best is None or ts > best[0]:
                best = (ts, event.get("attrs", {}).get("outcome", "none"))
    return best[1] if best else "none"


def main() -> int:
    parser = argparse.ArgumentParser()
    parser.add_argument("--root", default=".")
    parser.add_argument("--sample", type=int, default=20)
    args = parser.parse_args()
    root = Path(args.root).resolve()

    digests = bound_digests(root)
    items: list[tuple[str, str]] = []
    for item_file in sorted((root / ".base/work").glob("W-*/item.md")):
        fields = frontmatter(item_file)
        if fields.get("status") != "done":
            continue
        items.append((fields.get("id") or item_file.parent.name[:6], fields.get("verdict", "?")))

    # Stratified sample: every item that has an artifact, then fill to the requested size. A sample
    # of only "no evidence" rows would agree trivially and prove nothing.
    with_evidence = []
    without_evidence = []
    for item_id, verdict in items:
        artifact = artifact_view(root, item_id)
        if artifact == "none":
            without_evidence.append((item_id, verdict))
        else:
            with_evidence.append((item_id, verdict))
    sample = with_evidence + without_evidence[: max(0, args.sample - len(with_evidence))]
    sample = sample[: args.sample]

    rows = []
    agree = 0
    for item_id, verdict in sample:
        artifact = artifact_view(root, item_id)
        metric = metric_view(root, item_id, digests)
        matches = artifact == metric
        agree += int(matches)
        rows.append((item_id, verdict, artifact, metric, "yes" if matches else "NO"))

    print(f"# Observe agreement sample - {len(sample)} done items")
    print()
    print(f"Stratified: {len(with_evidence)} item(s) with receipts, filled with items without.")
    print()
    print("| Item | Verdict | Artifact audit | Metric view | Agree |")
    print("|---|---|---|---|---|")
    for row in rows:
        print("| " + " | ".join(row) + " |")
    print()
    print(f"Agreement: {agree}/{len(rows)} ({agree / len(rows) * 100:.0f}%)" if rows else "No items.")
    print()
    print(
        "The artifact audit reads `result.md` + `evidence/verifications/*.json` directly; the metric "
        "view reads digest-bound `verifier.result` events. Disagreement means the pipeline lost or "
        "invented evidence."
    )
    return 0 if agree == len(rows) else 1


if __name__ == "__main__":
    sys.exit(main())
