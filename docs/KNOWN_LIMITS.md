# SHINPO — Known Limits & Beta Characteristics

This document records current boundaries, safety constraints, and platform verification status for SHINPO desktop releases.

---

## 1. Focus Protection (Guardian)

- **Consent-gated observation:** Guardian only inspects running processes when enabled for the session and displays warnings when distracting applications appear during active focus blocks.
- **Mode behavior:** Guided and Standard modes are warning-only. Strict mode supports consent-gated, process-identity-checked closure for explicitly blocked applications on supported Linux systems. Test Strict mode only with disposable apps first; closing an app can discard unsaved work.
- **Platform qualification:** Windows runtime behavior, installation, and Strict process intervention have not been qualified on a physical Windows desktop.

---

## 2. Release Qualification & Browser Companion

- **Installer qualification:** Automated CI and unit/E2E checks verify builds and core contracts, not full clean-machine OS installation or end-to-end desktop workflows.
- **Unpacked browser builds:** Chromium and Firefox Browser Companion packages are unpacked developer builds (`chrome://extensions` Developer Mode / Firefox `about:debugging`).
- **Live pairing requirement:** Website policy enforcement depends on an active local native-messaging session between SHINPO Desktop and `shinpo-browser-host`. Do not rely on website restrictions unless SHINPO reports a live connected state.

---

## 3. Local Vault, OS Keyring & Backups

- **Encryption:** All user data is stored locally in SQLCipher (`AES-256`) with Argon2id key derivation and NFKC normalization.
- **Keyring fallback:** On Linux desktops without an active D-Bus Secret Service (`libsecret`) daemon, SHINPO falls back safely to in-session handling. Unlocking after cold launch always requires the master passphrase.
- **Backups:** Your 24-word recovery key recovers vault passphrase access; it is not a data backup. Until encrypted export/restore is added, close SHINPO completely before backing up the OS application-data directory (`~/.local/share/com.shinpo.app` on Linux, `%LOCALAPPDATA%\com.shinpo.app` on Windows).

---

## 4. EONPAI AI Assistant

- **Offline default:** Deterministic task decomposition and planning work 100% offline with zero external network calls.
- **Optional endpoints:** Users may opt into a local Ollama server (`127.0.0.1:11434`) or custom OpenAI-compatible API endpoint in Settings.

---

## 5. Security Advisories

- **Documented RustSec / OSV exceptions:** Upstream `RUSTSEC-2024-0429` (`glib v0.18.5` transitive GTK dependency pinned by Tauri 2.12.x, unreachable in SHINPO) and informational unmaintained crate notices remain documented in [deny.toml](../deny.toml) and [osv-scanner.toml](../osv-scanner.toml).

---

## 6. Supported Platforms & Display Notes

- **Linux (`x86_64`):** `.rpm`, `.deb`, `.AppImage`, and portable `.tar.gz`.
- **Windows 10/11 (`x64`):** Per-user NSIS installer (`SHINPO_<version>_windows_x64_setup.exe.zip`) with WebView2 rendering; runtime verification on Windows hardware remains pending.
- **macOS:** Out of scope.
- **Wayland multi-monitor geometry:** Some Linux Wayland compositors may reopen the window centered on the primary display rather than restoring secondary monitor coordinates.
- **Audio & notifications:** Focus chimes and alerts require active OS notification permissions and system audio output.
