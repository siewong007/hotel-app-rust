# Security Policy

## Supported Versions

This repository backs a live hotel property management deployment (`saliminn.my`) as well as desktop installations handling real guest personal data (governed by Malaysia's Personal Data Protection Act 2010, as amended in 2024), identity documents, and payment records. Security fixes are supported on the active `master` branch.

| Version | Supported |
| --- | --- |
| `master` | Yes |
| Older commits or forks | No formal support |

## Reporting a Vulnerability

Please do not disclose suspected vulnerabilities publicly before they can be reviewed.

**Report privately through GitHub:** [open a security advisory](https://github.com/siewong007/hotel-app-rust/security/advisories/new). Private vulnerability reporting is enabled on this repository, so the report stays visible only to you and the maintainer until a fix ships. Do not open a public issue for a vulnerability.

Include:

- A clear description of the issue.
- Steps to reproduce or proof-of-concept details.
- Affected component: backend, frontend, desktop app, Android app, database, CI, or documentation.
- Potential impact and any known mitigations.
- Your contact information for follow-up.

## Security Scope

Relevant reports include, but are not limited to:

- Authentication or authorization bypass.
- RBAC permission errors.
- SQL injection or unsafe query construction.
- Exposure of secrets, tokens, logs, or uploaded identity documents.
- Unsafe file upload or path traversal behavior.
- Cross-site scripting or unsafe frontend rendering.
- Insecure desktop sidecar or bundled database behavior.
- Bypass of Android staff-only guard, Keystore cookie encryption, biometric cold lock, or cleartext restriction.

## Out of Scope

- Issues requiring unrealistic physical access without a practical exploit path.
- Denial-of-service reports without a clear security impact.
- Missing production hardening that is already documented as a limitation.
- Reports against dependencies without a demonstrated impact on this project.

## Maintainer Response

The maintainer will make a best-effort review, confirm whether the issue is valid, and prioritize a fix based on severity and project scope. This project does not currently offer a bug bounty or guaranteed response time.

## Security Notes for Contributors

- Never commit real `.env` files, credentials, tokens, private keys, or local database files.
- Keep SQL parameterized.
- Use existing auth, RBAC, validation, and sanitization helpers.
- Return generic client-facing errors for sensitive failures while logging useful internal details.
- Treat eKYC uploads and guest data as sensitive.
- Multi-replica deployments share rate limits, cache invalidation, and scheduler leadership through PostgreSQL, but still require sticky sessions for staged upload files, import-job polling, and WebSocket connections (see `docs/guides/deployment.md`).
- Set `TRUST_PROXY_HEADERS=true` only behind a trusted TLS-terminating proxy that overwrites `X-Forwarded-For` and `X-Real-IP` (`deploy/Caddyfile` enforces `trusted_proxies_strict` with Cloudflare CIDRs, and the backend resolves `X-Forwarded-For` right-to-left).
- The desktop bundle stores its generated local PostgreSQL credential in the app data directory with restrictive file permissions; do not expose or sync that directory to untrusted users. The local sidecar enforces a loopback `Host` allowlist and a per-launch `X-Desktop-Client-Token` header on local API requests.
- The Android release build enforces `ALLOW_CLEARTEXT=false`, rejects `localhost`/`.local`/IP-literal server URLs (`ServerUrlNormalizer`), keeps JWT access tokens in memory, stores refresh cookies via Android Keystore (`EncryptedCookieJar`), enables `FLAG_SECURE`, keeps recent searches in memory only, rejects guest-only logins (`isGuestOnlyAccount`), and enforces backend `<resource>:<action>` permissions across screens/deep links ([docs/guides/android.md](docs/guides/android.md), [docs/security.md](docs/security.md)).
