#!/usr/bin/env python3
"""Run a real DSH delivery and record the S5 proof (W-0084).

Requires DEEPSEEK_API_KEY in the environment and a `dsh` CLI (or --dsh path). Creates a throwaway
project, initializes Base, runs the DSH adapter live under a budget, verifies the delivered file, and
copies the run into `.base/runs/<slug>/` with a `dsh-live.json` marker for `release_check.py`.
"""

import argparse
import json
import os
import shutil
import subprocess
import sys
import tempfile
from pathlib import Path

REPO = Path(__file__).resolve().parent.parent
TASK = (
    "Create a file named base-e2e.txt in the current directory containing exactly "
    "BASE_DSH_E2E and nothing else. Do not modify any other file."
)


def run(cmd, cwd, env, timeout=900):
    proc = subprocess.run(cmd, cwd=str(cwd), env=env, capture_output=True, text=True, timeout=timeout)
    return proc


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--base", default=str(REPO / "target/debug/base.exe"))
    parser.add_argument("--dsh", default="dsh")
    parser.add_argument("--budget", default="5")
    parser.add_argument("--marker", default=None)
    args = parser.parse_args()

    if not os.environ.get("DEEPSEEK_API_KEY"):
        print("DEEPSEEK_API_KEY is not set; the live DSH run cannot start", file=sys.stderr)
        return 2

    base = str(Path(args.base).resolve()).replace("\\", "/")
    runner = str(REPO / "integrations/dsh/runner.py").replace("\\", "/")
    dsh = str(args.dsh).replace("\\", "/")
    python = str(sys.executable).replace("\\", "/")
    project = Path(tempfile.mkdtemp(prefix="base-dsh-e2e-"))
    home = Path(tempfile.mkdtemp(prefix="base-dsh-home-"))
    env = os.environ.copy()
    env["BASE_HOME"] = str(home)
    env.pop("BASE_SESSION", None)
    try:
        for step in (["init", "--project"], ["sync"]):
            proc = run([base, "--directory", str(project), *step], project, env)
            if proc.returncode != 0:
                print(proc.stdout + proc.stderr, file=sys.stderr)
                return 1
        (project / ".base/runners").mkdir(parents=True, exist_ok=True)
        (project / ".base/runners/dsh.toml").write_text(
            """schema = "base.runner/v1"
name = "dsh"
command = "%s"
args = ["%s", "--work-item", "{work_item}", "--event-file", "{event_file}", "--canon-file", "{run_dir}/canon.json", "--base", "%s", "--dsh", "%s", "--live", "--task", %s, "--transcript", "{run_dir}/dsh.jsonl"]
cwd = "{repo}"
event-source = "file"
event-file = "{run_dir}/session.jsonl"
heartbeat-seconds = 120
capabilities = ["fs.read", "fs.write", "shell.exec"]
"""
            % (python, runner, base, dsh, json.dumps(TASK)),
            encoding="utf-8",
        )
        created = run([base, "--directory", str(project), "work", "new", "DSH live proof", "--json"], project, env)
        if created.returncode != 0:
            print(created.stdout + created.stderr, file=sys.stderr)
            return 1
        item = json.loads(created.stdout)["id"]

        started = run(
            [
                base,
                "--directory",
                str(project),
                "run",
                "start",
                item,
                "--runner",
                "dsh",
                "--budget",
                args.budget,
                "--max-wall-minutes",
                "10",
                "--json",
            ],
            project,
            env,
        )
        print(started.stdout)
        if started.returncode != 0:
            print(started.stderr, file=sys.stderr)
            return 1
        receipt = json.loads(started.stdout)
        delivered = project / "base-e2e.txt"
        if not delivered.is_file() or delivered.read_text(encoding="utf-8").strip() != "BASE_DSH_E2E":
            print("the live run did not deliver the expected file", file=sys.stderr)
            return 1

        source = project / ".base/runs" / receipt["run"]
        target = REPO / ".base/runs" / receipt["run"]
        if target.exists():
            shutil.rmtree(target)
        shutil.copytree(source, target)
        marker = {
            "schema": "base.dsh.live/v1",
            "mode": "live",
            "harness": "dsh",
            "outcome": "completed",
            "run": receipt["run"],
            "evidence": f".base/runs/{receipt['run']}/dsh.jsonl",
            "delivered": "base-e2e.txt",
            "task": TASK,
        }
        marker_path = Path(args.marker) if args.marker else target / "dsh-live.json"
        marker_path.write_text(json.dumps(marker, indent=2) + "\n", encoding="utf-8")
        print(json.dumps(marker, indent=2))
        return 0
    finally:
        shutil.rmtree(project, ignore_errors=True)
        shutil.rmtree(home, ignore_errors=True)


if __name__ == "__main__":
    sys.exit(main())
