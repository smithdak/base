#!/usr/bin/env python3
"""Release readiness check for Base v3.0 (W-0084).

Evaluates the S1-S10 release gates. S5 (live DSH end-to-end) is blocking and is *not* provable in
this environment; the script exists so nobody can tag v3.0.0 by accident while that is true.

Usage:
    python scripts/release_check.py [--binary PATH] [--out PATH] [--strict-clean]
"""

import argparse
import json
import subprocess
import sys
from pathlib import Path

REPO = Path(__file__).resolve().parent.parent
RUN = "2026-12-02-release-rc"


def latest_verifier_evidence():
    evidence = REPO / ".base/runs" / RUN / "evidence/verifications"
    if not evidence.is_dir():
        return None
    files = sorted(evidence.glob("*.json"))
    return files[-1] if files else None


def read_json(path):
    try:
        return json.loads(Path(path).read_text(encoding="utf-8"))
    except (OSError, json.JSONDecodeError):
        return None


def find_live_dsh_proof():
    runs = REPO / ".base/runs"
    if not runs.is_dir():
        return None, "no run folders"
    for marker in sorted(runs.glob("*/dsh-live.json")):
        data = read_json(marker)
        if not data:
            return None, f"{marker} is not valid JSON"
        if data.get("mode") != "live" or data.get("outcome") != "completed":
            return None, f"{marker} does not record a completed live run"
        receipt = read_json(marker.parent / "run.json")
        if not receipt or receipt.get("outcome") != "completed":
            return None, f"{marker.parent}/run.json is missing or not completed"
        return data, f"{marker.relative_to(REPO)}"
    return None, "no dsh-live.json marker found"


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--binary", default=str(REPO / "target/debug/base.exe"))
    parser.add_argument(
        "--out", default=str(REPO / ".base/runs" / RUN / "release.json")
    )
    parser.add_argument(
        "--strict-clean",
        action="store_true",
        help="treat a dirty working tree as blocking (use at tag time)",
    )
    args = parser.parse_args()

    checks = []

    def add(check_id, name, status, detail, blocking=False):
        checks.append(
            {
                "id": check_id,
                "name": name,
                "status": status,
                "blocking": blocking,
                "detail": detail,
            }
        )

    # S1 — full verifier evidence.
    evidence = latest_verifier_evidence()
    if evidence:
        report = read_json(evidence)
        verdict = report.get("verdict") if report else None
        add(
            "S1",
            "Full verifier",
            "pass" if verdict == "pass" else "fail",
            f"{evidence.relative_to(REPO)} verdict={verdict}",
            blocking=True,
        )
    else:
        add("S1", "Full verifier", "fail", "no verifier evidence in the run folder", True)

    # S2 — documents.
    required = {
        "docs/SPEC.md": "v3.0",
        "docs/RUN.md": "base.runner/v1",
        "docs/REGISTRY.md": "base.pack/v2",
        "docs/UPGRADING.md": "v3.0",
    }
    missing = [
        f"{path} (missing `{needle}`)"
        for path, needle in required.items()
        if not (REPO / path).is_file()
        or needle not in (REPO / path).read_text(encoding="utf-8", errors="ignore")
    ]
    add(
        "S2",
        "Documentation",
        "pass" if not missing else "fail",
        "; ".join(missing) if missing else ", ".join(required),
        blocking=True,
    )

    # S3 — action resolves v3 without breaking v2.
    action = (REPO / "action.yml").read_text(encoding="utf-8", errors="ignore")
    add(
        "S3",
        "GitHub Action accepts v3",
        "pass" if "v[23]" in action or "v3" in action else "fail",
        "action.yml latest-resolution includes v3",
        blocking=True,
    )

    # S4 — clean tree.
    status = subprocess.run(
        ["git", "status", "--porcelain"],
        cwd=REPO,
        capture_output=True,
        text=True,
    )
    dirty = [line for line in status.stdout.splitlines() if line.strip()]
    add(
        "S4",
        "Clean working tree",
        "pass" if not dirty else ("fail" if args.strict_clean else "warn"),
        f"{len(dirty)} changed path(s)" if dirty else "clean",
        blocking=args.strict_clean,
    )

    # S5 — live DSH end-to-end (the gate that is actually open).
    proof, detail = find_live_dsh_proof()
    add(
        "S5",
        "Live DSH end-to-end delivery",
        "pass" if proof else "fail",
        detail,
        blocking=True,
    )

    # S6 — scale evidence.
    scale = read_json(REPO / ".base/runs/2026-12-02-scale/scale.json")
    ok = (
        scale is not None
        and scale.get("fleet", {}).get("repos", 0) >= 1000
        and scale.get("observe", {}).get("events", 0) >= 1_000_000
        and scale.get("sync", {}).get("second_written") == 0
    )
    add(
        "S6",
        "Scale evidence",
        "pass" if ok else "fail",
        "fleet 1k, observe 1M, incremental sync recorded"
        if ok
        else "scale.json missing or below thresholds",
        blocking=True,
    )

    # S7 — audit.
    audit = REPO / ".base/runs/2026-12-02-audit-2/audit.md"
    ok = audit.is_file() and "Residual risk" in audit.read_text(encoding="utf-8")
    add("S7", "Adversarial audit #2", "pass" if ok else "fail", str(audit), blocking=True)

    # S8 — changelog.
    changelog = (REPO / "CHANGELOG.md").read_text(encoding="utf-8", errors="ignore")
    add(
        "S8",
        "Changelog 3.0.0",
        "pass" if "## [3.0.0]" in changelog else "fail",
        "3.0.0 section present",
        blocking=True,
    )

    # S9 — backlog posture (informational).
    work = REPO / ".base/work"
    open_items = 0
    for item in work.glob("*/item.md") if work.is_dir() else []:
        text = item.read_text(encoding="utf-8", errors="ignore")
        if "status: todo" in text or "status: doing" in text:
            open_items += 1
    add(
        "S9",
        "Backlog posture",
        "warn" if open_items else "pass",
        f"{open_items} item(s) still todo/doing",
        blocking=False,
    )

    # S10 — three-OS CI is configured; it runs on the tag.
    ci = (REPO / ".github/workflows/ci.yml").read_text(encoding="utf-8", errors="ignore")
    configured = all(os_name in ci for os_name in ("ubuntu", "macos", "windows"))
    add(
        "S10",
        "Three-OS CI",
        "configured" if configured else "fail",
        "matrix configured; verification happens when the tag runs CI"
        if configured
        else "os matrix missing",
        blocking=False,
    )

    tag_proc = subprocess.run(
        ["git", "describe", "--tags", "--exact-match"],
        cwd=REPO,
        capture_output=True,
        text=True,
    )
    tagged = tag_proc.returncode == 0 and tag_proc.stdout.strip() == "v3.0.0"

    blocking_failures = [
        check["id"] for check in checks if check["blocking"] and check["status"] != "pass"
    ]
    report = {
        "schema": "base.release.check/v1",
        "version": "3.0.0",
        "tag": "v3.0.0",
        "tagged": tagged,
        "status": "release-blocked" if blocking_failures else "ready",
        "blocking_failures": blocking_failures,
        "checks": checks,
    }
    out = Path(args.out)
    out.parent.mkdir(parents=True, exist_ok=True)
    out.write_text(json.dumps(report, indent=2) + "\n", encoding="utf-8")
    print(json.dumps(report, indent=2))
    if blocking_failures:
        print(
            f"release blocked by: {', '.join(blocking_failures)}; tag not created",
            file=sys.stderr,
        )
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main())
