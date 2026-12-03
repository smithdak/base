#!/usr/bin/env python3
"""Enforce a mutation-score floor from a cargo-mutants output directory or JSON report.

Mutation score = caught / (caught + missed + timeout). Unviable mutants are excluded: they do not
compile, so they say nothing about test strength. Unknown outcome summaries count as missed
(conservative) and are reported.

Usage:
    cargo mutants --timeout 120 --output mutants.out
    python3 scripts/mutation_gate.py mutants.out --min-score 0.80

Exit codes: 0 when the score meets the floor, 1 when it does not or the report is unusable.
"""

from __future__ import annotations

import argparse
import json
import os
import sys

CAUGHT = {"CaughtMutant", "caught", "Caught"}
MISSED = {"MissedMutant", "missed", "Missed", "Success", "survived"}
TIMEOUT = {"Timeout", "timeout", "TimedOut"}
UNVIABLE = {"Unviable", "unviable", "UnviableMutant"}


def read_lines(path: str) -> list[str]:
    if not os.path.isfile(path):
        return []
    with open(path, encoding="utf-8") as handle:
        return [line.strip() for line in handle if line.strip()]


def from_directory(path: str) -> tuple[int, int, int, int, list[str]]:
    caught = len(read_lines(os.path.join(path, "caught.txt")))
    missed = read_lines(os.path.join(path, "missed.txt"))
    timeouts = read_lines(os.path.join(path, "timeout.txt"))
    unviable = len(read_lines(os.path.join(path, "unviable.txt")))
    survivors = [f"missed   {line}" for line in missed] + [
        f"timeout  {line}" for line in timeouts
    ]
    return caught, len(missed), len(timeouts), unviable, survivors


def load_json_outcomes(path: str) -> list[dict]:
    with open(path, encoding="utf-8") as handle:
        text = handle.read().strip()
    if not text:
        return []
    try:
        data = json.loads(text)
    except json.JSONDecodeError:
        return [json.loads(line) for line in text.splitlines() if line.strip()]
    if isinstance(data, list):
        return data
    if isinstance(data, dict):
        for key in ("mutants", "outcomes", "results"):
            if isinstance(data.get(key), list):
                return data[key]
    return []


def summary_of(outcome: dict) -> str:
    for key in ("summary", "outcome", "result"):
        value = outcome.get(key)
        if isinstance(value, str):
            return value
    return "unknown"


def location_of(outcome: dict) -> str:
    scenario = outcome.get("scenario") or {}
    if isinstance(scenario, dict):
        file = scenario.get("file") or scenario.get("path") or "?"
        line = scenario.get("line") or scenario.get("start_line") or "?"
        name = scenario.get("mutator") or scenario.get("name") or "mutant"
        return f"{file}:{line} ({name})"
    return "?"


def from_json(path: str) -> tuple[int, int, int, int, list[str]]:
    caught = missed = timeout = unviable = unknown = 0
    survivors: list[str] = []
    for outcome in load_json_outcomes(path):
        summary = summary_of(outcome)
        if summary in CAUGHT:
            caught += 1
        elif summary in TIMEOUT:
            timeout += 1
            survivors.append(f"timeout  {location_of(outcome)}")
        elif summary in UNVIABLE:
            unviable += 1
        elif summary in MISSED:
            missed += 1
            survivors.append(f"missed   {location_of(outcome)}")
        else:
            unknown += 1
            missed += 1
            survivors.append(f"unknown  {location_of(outcome)} summary={summary}")
    if unknown:
        print(f"warning: {unknown} outcomes had an unknown summary", file=sys.stderr)
    return caught, missed, timeout, unviable, survivors


def main() -> int:
    parser = argparse.ArgumentParser()
    parser.add_argument("report", help="cargo-mutants output directory or JSON report")
    parser.add_argument("--min-score", type=float, default=0.80)
    args = parser.parse_args()

    if os.path.isdir(args.report):
        caught, missed, timeout, unviable, survivors = from_directory(args.report)
    elif os.path.isfile(args.report):
        caught, missed, timeout, unviable, survivors = from_json(args.report)
    else:
        print(f"inconclusive: no such report {args.report}", file=sys.stderr)
        return 1

    denominator = caught + missed + timeout
    if denominator == 0:
        print("inconclusive: no viable mutants to score", file=sys.stderr)
        return 1

    score = caught / denominator
    print(
        f"mutation score {score:.3f} ({caught} caught / {denominator} viable; "
        f"{missed} missed, {timeout} timeout, {unviable} unviable)"
    )
    if score + 1e-9 < args.min_score:
        print(f"FAIL: below the {args.min_score:.2f} floor", file=sys.stderr)
        for survivor in survivors[:50]:
            print(f"  {survivor}", file=sys.stderr)
        return 1
    print(f"PASS: at or above the {args.min_score:.2f} floor")
    return 0


if __name__ == "__main__":
    sys.exit(main())
