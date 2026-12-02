#!/usr/bin/env python3
"""Scale harness for Base v3.0 (W-0080).

Generates synthetic fixtures, runs the release binary, asserts counts, and records timings. This is a
single-machine offline measurement, not a hosted benchmark.
"""

import argparse
import json
import os
import shutil
import subprocess
import sys
import tempfile
import time
from datetime import datetime, timedelta, timezone
from pathlib import Path

REPO = Path(__file__).resolve().parent.parent


def run(binary, cwd, home, args, timeout=3600):
    env = os.environ.copy()
    env["BASE_HOME"] = str(home)
    env.pop("BASE_SESSION", None)
    started = time.perf_counter()
    proc = subprocess.run(
        [str(binary), *args],
        cwd=str(cwd),
        env=env,
        capture_output=True,
        text=True,
        timeout=timeout,
    )
    elapsed = time.perf_counter() - started
    if proc.returncode != 0:
        sys.stderr.write(proc.stdout[-2000:] + "\n" + proc.stderr[-4000:] + "\n")
        raise SystemExit(f"command failed: {' '.join(args)}")
    return proc, elapsed


def write_repo(root, name, version, lock):
    base = root / name / ".base"
    base.mkdir(parents=True)
    (base / "base.toml").write_text(
        f'version = {version}\ntargets = ["claude"]\ndefault_branch = "main"\n',
        encoding="utf-8",
    )
    if lock:
        (base / "base.lock").write_text("version = 1\n", encoding="utf-8")


def fleet_section(binary, home, repos):
    root = Path(tempfile.mkdtemp(prefix="base-scale-fleet-"))
    try:
        governed = int(repos * 0.8)
        legacy = int(repos * 0.15)
        unmanaged = repos - governed - legacy
        for index in range(governed):
            write_repo(root, f"governed-{index:04d}", 3, True)
        for index in range(legacy):
            write_repo(root, f"legacy-{index:04d}", 2, False)
        for index in range(unmanaged):
            (root / f"unmanaged-{index:04d}").mkdir(parents=True)

        proc, cold = run(
            binary,
            root,
            home,
            [
                "--directory", str(root), "fleet", "scan",
                "--org", "scale", "--offline", str(root), "--json",
            ],
        )
        data = json.loads(proc.stdout)
        assert data["summary"]["total"] == repos, data["summary"]
        assert data["summary"]["governed"] == governed, data["summary"]
        assert data["summary"]["legacy"] == legacy, data["summary"]
        assert data["summary"]["unmanaged"] == unmanaged, data["summary"]
        assert data["summary"]["errors"] == 0, data["summary"]
        assert data["cache"]["misses"] == repos, data["cache"]

        proc, warm = run(
            binary,
            root,
            home,
            [
                "--directory", str(root), "fleet", "scan",
                "--org", "scale", "--offline", str(root), "--incremental", "--json",
            ],
        )
        cached = json.loads(proc.stdout)
        assert cached["cache"]["hits"] == repos, cached["cache"]
        assert cached["cache"]["misses"] == 0, cached["cache"]
        return {
            "repos": repos,
            "cold_seconds": round(cold, 3),
            "warm_seconds": round(warm, 3),
            "cold_misses": data["cache"]["misses"],
            "warm_hits": cached["cache"]["hits"],
        }
    finally:
        shutil.rmtree(root, ignore_errors=True)


def observe_section(binary, home, events):
    project = Path(tempfile.mkdtemp(prefix="base-scale-observe-"))
    try:
        run(binary, project, home, ["--directory", str(project), "init", "--project"])
        spool = project / ".base/observe/spool"
        spool.mkdir(parents=True)
        base_time = datetime.now(timezone.utc) - timedelta(days=1)
        path = spool / "scale.jsonl"
        with path.open("w", encoding="utf-8") as handle:
            for index in range(events):
                stamp = base_time - timedelta(seconds=index % (86400 * 10))
                event = {
                    "schema": "base.event/v1",
                    "id": f"scale-{index:012d}",
                    "ts": stamp.strftime("%Y-%m-%dT%H:%M:%S.%f")[:-3] + "Z",
                    "type": "session.tool",
                    "attrs": {
                        "tool": "Bash",
                        "capability": "shell.exec",
                        "decision": "allow",
                        "path": f"src/scaled/file-{index:08d}.rs",
                        "duration_ms": index % 1000,
                    },
                }
                handle.write(json.dumps(event, separators=(",", ":")) + "\n")
        size_mb = round(path.stat().st_size / (1024 * 1024), 1)

        proc, elapsed = run(
            binary,
            project,
            home,
            ["--directory", str(project), "observe", "ingest", "--json"],
        )
        data = json.loads(proc.stdout)
        assert data["committed"] >= events, data
        assert data["dropped"] == 0, data
        assert data["malformed"] == 0, data
        assert data["rejected"] == 0, data
        return {
            "events": events,
            "spool_mb": size_mb,
            "ingest_seconds": round(elapsed, 3),
            "committed": data["committed"],
            "duplicates": data["duplicates"],
        }
    finally:
        shutil.rmtree(project, ignore_errors=True)


def sync_section(binary, home):
    project = Path(tempfile.mkdtemp(prefix="base-scale-sync-"))
    try:
        run(binary, project, home, ["--directory", str(project), "init", "--project"])
        first_proc, first = run(
            binary,
            project,
            home,
            ["--directory", str(project), "sync", "--json"],
        )
        first_data = json.loads(first_proc.stdout)
        assert len(first_data["written"]) > 0, first_data
        agents = project / "AGENTS.md"
        before = agents.stat().st_mtime_ns
        before_bytes = agents.read_bytes()

        time.sleep(1.05)
        second_proc, second = run(
            binary,
            project,
            home,
            ["--directory", str(project), "sync", "--json"],
        )
        second_data = json.loads(second_proc.stdout)
        assert second_data["written"] == [], second_data
        assert len(second_data["unchanged"]) == len(first_data["written"]), second_data
        after = agents.stat().st_mtime_ns
        assert before == after, "the second sync rewrote an unchanged file"
        assert before_bytes == agents.read_bytes()
        return {
            "first_written": len(first_data["written"]),
            "second_written": len(second_data["written"]),
            "second_unchanged": len(second_data["unchanged"]),
            "first_seconds": round(first, 3),
            "second_seconds": round(second, 3),
        }
    finally:
        shutil.rmtree(project, ignore_errors=True)


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--binary", default=str(REPO / "target/release/base.exe"))
    parser.add_argument("--repos", type=int, default=1000)
    parser.add_argument("--events", type=int, default=1_000_000)
    parser.add_argument("--skip-fleet", action="store_true")
    parser.add_argument("--skip-observe", action="store_true")
    parser.add_argument("--skip-sync", action="store_true")
    parser.add_argument("--out")
    args = parser.parse_args()

    binary = Path(args.binary)
    if not binary.is_file():
        raise SystemExit(f"binary not found: {binary}; run `cargo build --release`")
    home = Path(tempfile.mkdtemp(prefix="base-scale-home-"))
    try:
        summary = {"binary": str(binary), "host": os.name}
        if not args.skip_fleet:
            summary["fleet"] = fleet_section(binary, home, args.repos)
        if not args.skip_observe:
            summary["observe"] = observe_section(binary, home, args.events)
        if not args.skip_sync:
            summary["sync"] = sync_section(binary, home)
        text = json.dumps(summary, indent=2)
        print(text)
        if args.out:
            Path(args.out).write_text(text + "\n", encoding="utf-8")
    finally:
        shutil.rmtree(home, ignore_errors=True)


if __name__ == "__main__":
    main()
