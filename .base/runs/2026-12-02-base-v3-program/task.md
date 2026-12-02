# Task — Base v3.0 program

## Request

> "create a plan that allows you and a team of expert agents to swarm this and build a world class v3"

## Baseline

`main` @ `17d68aa`, Base `2.0.0`: 19 verbs, six adapters, schema v3, unified Ed25519/DSSE proof
graph, 177 passing tests, 48 decisions, 49 work items, 20 retained runs.

## Why v3.0

v2.0 answers *"did the agent follow the process?"* It cannot answer *"did the process work, what did
it cost, and is it getting better?"* Every artifact Base produces today is a conformance artifact.
The next major version adds the missing feedback loop — outcome telemetry, an org-level control
plane, a supervised runtime, and a signed pack registry — without giving up the properties that
make Base trustworthy: Git as the substrate, harness neutrality, honest evidence, and no required
hosted dependency.

## Constraints

- `plan-approval` gate: no implementation begins before explicit human approval of `plan.md`.
- Git remains the database. No required server, no proprietary store, no vendor lock-in.
- Base never owns model inference; harnesses own the loop (supervisor mode may amend D-006).
- Backwards compatible: every v2.0 repository upgrades with `base upgrade` and zero manual edits.
- Every work item lands with rerunnable evidence and an independent reviewer verdict.
- The program governs itself with Base: work items, runs, gates, approvals, and attestations.

## Deliverable

`plan.md` in this folder: product scope, architecture delta, proposed decisions, swarm topology,
work breakdown, phases, verification model, gates, budget, risks, and release criteria.
