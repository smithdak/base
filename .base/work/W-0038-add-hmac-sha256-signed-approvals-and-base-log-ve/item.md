---
id: W-0038
title: Add HMAC-SHA256 signed approvals and base log --verify
status: done
verdict: pass
created: 2026-11-29
tags: []
---

# Add HMAC-SHA256 signed approvals and base log --verify

## Acceptance Criteria

- [x] base approve --sign produces RFC 2104 HMAC-SHA256 signatures verifiable via BASE_SIGNING_KEY or --key-file
- [x] base log --verify catches tampered requests, evidence, signatures, malformed history, or missing signatures with --require-signed
