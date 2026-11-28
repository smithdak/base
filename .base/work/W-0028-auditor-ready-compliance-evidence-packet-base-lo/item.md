---
id: W-0028
title: Auditor-ready compliance evidence packet (base log --export)
status: done
verdict: pass
created: 2026-11-28
tags:
- compliance
- audit
- log
- integrity
---

# Auditor-ready compliance evidence packet (base log --export)

## Acceptance Criteria

- [ ] base log --export verifies pack and generated-surface SHA-256 digests, pending approvals, work verdicts, and verifier outcomes
- [ ] AuditPacket produces a deterministic root_digest over canonical sorted manifest digests
- [ ] Exports HTML, Markdown, and JSON audit packets with honest verified vs attention-required posture
