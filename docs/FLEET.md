# Fleet governance

Base can read organization-wide posture without a hosted service: `base fleet scan` talks to the
GitHub API through the `gh` CLI, snapshots are committed, and `base fleet report` renders the trend.

> [!IMPORTANT]
> The live GitHub path is **implemented but unverified** by this program: no organization token was
> available, so the transport and the workflow below are covered structurally (unit, fixture, and
> template tests), not by a real org run. Offline scans with `--offline <dir>` are fully verified.

## What the workflow does

[`templates/fleet/fleet.yml`](../templates/fleet/fleet.yml) runs weekly (and on demand):

1. installs a pinned Base release;
2. `base fleet scan --org "$ORG" --json` — paginated repo list plus each repo's `.base/base.toml`;
3. `base fleet policy --check --json` — fails the job when the committed policy finds a
   non-compliant repo;
4. `base fleet report --format html --out fleet-report.html` — posture and the delta since the
   previous scan;
5. uploads `fleet-scan.json`, `fleet-policy.json`, and `fleet-report.html` as artifacts.

Commit the generated `.base/fleet/snapshots/*.json` back to the repository if you want a durable
trend; the workflow does not push by default.

## Authentication

Prefer a **GitHub App** installed on the organization:

| Permission | Access |
|---|---|
| Metadata | read |
| Contents | read |

Mint an installation token and store it as the `BASE_FLEET_TOKEN` secret. A read-only fine-grained
personal access token works as a fallback with the same two permissions. Never use a write-scoped
token: `fleet scan` and `fleet policy` are read-only, and `fleet remediate --apply` works only on
local `--offline` checkouts in this release.

The workflow declares `permissions: contents: read` and takes the token only from
`${{ secrets.BASE_FLEET_TOKEN }}`. Base never writes the token to disk or into a report.

## Organization policy

Commit `.base/fleet/policy.toml` in the scheduling repository:

```toml
schema = "base.fleet.policy/v1"
id = "org-baseline"
version = "1.0.0"
min-schema = 3
required-targets = ["claude", "codex"]
required-packs = ["software-delivery"]
```

`fleet policy --check` binds its report to the SHA-256 of those exact bytes; `--rollout` produces a
plan-only artifact naming the upgrade/configure/adopt action per repository.

## Air-gapped or local fleets

```console
base fleet scan --org acme --offline ~/src --incremental --json
base fleet report --format html --out fleet.html
```

Each immediate child directory of `--offline` is treated as a checkout. This path is fully verified
by fixtures, including a 100-repository scale test.

## Limits

- The GitHub transport needs `gh` on `PATH` and a token in the environment; a missing token fails
  loudly rather than reporting an empty organization.
- Live rate limits and App installation flows are the provider's concern; Base paginates and does not
  retry aggressively.
- Snapshots are point-in-time; trend quality depends on running the schedule consistently.
