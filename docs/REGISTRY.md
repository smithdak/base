# Packs and the registry

A pack is a versioned directory of canonical definitions. Base pins its bytes, optionally signs it,
and can publish it to a git-backed registry that verifies fully offline.

## Manifest v2

```yaml
---
schema: base.pack/v2
id: software-delivery
version: 1.2.0
description: Reusable evidence-led software delivery operating model.
requires-base: ">=3.0.0, <4.0.0"
capabilities:
  hooks: true
  verifiers: true
  commands: [base]
  network: false
dependencies: []
checksum: sha256:…
---
```

`checksum` covers the canonical tree: sorted relative paths and file digests, with the manifest's own
`checksum:` line excluded. Write it with:

```console
base pack seal <path>          # write or refresh the checksum
base pack check <path>         # validate manifest, capabilities, tree, checksum, signature
```

`base pack seal <path> --to-v2` upgrades a legacy manifest (adds `schema`, a `requires-base` floor,
and empty `dependencies`) before sealing. The upgrade is idempotent. `base pack new <id>` scaffolds a
sealed v2 pack. Base re-seals automatically when it edits a v2 pack itself (`canon new --pack`).

Legacy v1 manifests (no `schema`) remain readable and unchecksummed; the bundled pack is v2.

## Index format

```text
index.json        # {schema:"base.registry/v1", index_version, updated_at, packs:[…]}
index.json.dsse   # detached DSSE over the exact index.json bytes
packs/<id>/<version>/…
```

Each version entry carries `version`, `path`, `digest`, and `requires_base`. `path` **must** equal
`packs/<id>/<version>`; anything else is rejected.

## Vendor and verify offline

```console
base registry index --from <checkout-or-dir>          # vendor index.json(.dsse) + packs/
base registry index --verify [--public-key <key>]     # fully offline
```

Verification checks the schema, every pack digest via the canonical tree checksum, each manifest's
own `requires-base` (not only the index's copy), and the DSSE signature when keys are supplied.
Unsigned indexes report `unsigned`, never `verified`.

`--verify` always reads the project's vendored `.base/registry/index`. If `publish --index <dir>`
wrote somewhere else, vendor it with `registry index --from <dir>` first. The `--directory` passed to
`--from` or `--verify` must already exist.

`.base/registry/index.lock` records the high-water mark. A lower `index_version` is rejected as a
rollback; the same version with different bytes is rejected as an unpinned mutation; identical bytes
are idempotent. An unparseable lock is an error — it is never treated as "no lock".

## Publish

```console
base registry publish --pack <path> --key-file <key> [--index <dir>] [--dry-run]
```

Publishing requires a sealed v2 pack, vendors the tree, bumps `index_version`, and signs the **exact**
serialized index bytes with Ed25519 DSSE. `--dry-run` prints the change and writes nothing.

Verify the result with `base registry index --verify --public-key <key.pub>`; tampering with the
signed index fails payload coverage.

## Trust

`[trust].require-signed-packs` is the source of truth for pack signatures.
`[registry].require-signed` may only narrow it. `base pack sign` writes `pack.dsse.json`;
`base pack check --require-signed --public-key <key>` enforces it.

## Residual risk

- `.base/registry` or `index.lock` as a symlink/junction can redirect control-plane writes outside the
  checkout. Pack and observe paths reject reparse points; the registry path does not yet. This is
  recorded in the audit report rather than silently accepted.
- `base pack check` and `base adopt` parse `requires-base` but do not yet refuse an unsatisfied
  requirement; `registry index --verify` does enforce it.
