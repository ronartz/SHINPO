# Security policy

SHINPO is not claimed to be unhackable or completely secure. The local desktop vault uses SQLCipher with a password/recovery-wrapped data key. The React frontend is treated as untrusted at native IPC boundaries, and the production Tauri WebView uses a restrictive content security policy.

## Reporting

Report suspected vulnerabilities privately to the repository owner through the repository's configured private security contact. Do not include real vaults, passwords, recovery keys, API keys, browser profiles, or personal task data in a report. Use a disposable profile to reproduce issues.

## Current limitations

The strict Rust dependency audit currently tracks documented upstream exceptions (`RUSTSEC-2024-0429` and informational unmaintained notices) in [`deny.toml`](deny.toml) and [`osv-scanner.toml`](osv-scanner.toml). Focus Guardian behavior is consent-gated and mode-dependent; Windows runtime qualification and encrypted backup/restore are not established by source tests alone. Consult [`docs/KNOWN_LIMITS.md`](docs/KNOWN_LIMITS.md) and [`docs/qa/latest-release-gate.md`](docs/qa/latest-release-gate.md) before relying on these capabilities.
