# Security Policy

## Supported versions

vitapmate is actively maintained on `main`. Security fixes ship to the latest Google Play release (`com.vitap_pal.app`), the `nightly` APK release, the `extension-latest` browser extension build and the live server (`vmate.aster0.dev`).

Older app versions—including the retired Flutter app—do not receive security backports. Please check whether an issue reproduces on the latest release or `main` before reporting.

## Reporting a vulnerability

Please report security issues privately using [GitHub Security Advisories](https://github.com/itsAster0/vitap-mate/security/advisories/new) (Private Vulnerability Reporting).

**Do not** open a public GitHub issue, pull request or discussion with vulnerability or exploit details.

When reporting, it helps a lot to include:

- Which component is affected (Android app, Rust core, Convex backend, `vtop-engine`, `vtop-verifier`, `mail` or `proxy` Cloudflare Worker, browser extension, or MCP OAuth/server)
- The app version / build number or commit SHA
- Clear steps to reproduce or a minimal proof of concept
- What an attacker could read, forge or do, and any fix ideas if you have them

Please never send your real VTOP password, live `JSESSIONID` cookies or another student's personal data in a report.

### Response expectations

vitapmate is maintained independently by students, so there is no formal SLA, but security reports are prioritized:

- **Triage**: best effort, typically within a few days
- **Fixes**: worked on as quickly as practical depending on severity
- **Disclosure**: coordinated after a fix or mitigation is deployed and users have a path to update

## Scope

**In scope**
- Android app (`app/`, `core/`, `design/`, `widgets/`, `features/`) and Rust core (`rust/vmate-*`, `rust/vtop-*`, `rust/convex-client`)
- Burn-After-Proving TLS 1.2 protocol and verifier (`rust/vtop-proof`, `rust/vtop-verifier`)
- Server infrastructure (`backend/`, `rust/vtop-engine`, `rust/vtop-mcp`, `mail/`, `proxy/`, `packages/edge-kit/`)
- Chrome and Firefox browser extension (`extension/`)

**Out of scope**
- VIT-AP University's own portal (`vtop.vitap.ac.in`) or campus infrastructure
- Third-party platforms (Google, Firebase, Cloudflare, GitHub)
- Attacks that require physical access to an unlocked or rooted phone, or require the user to manually enable **Developer → Inspect traffic** (which intentionally trusts user-installed CAs and the Wi-Fi proxy for local debugging)
- Social engineering or brute-force/denial-of-service testing against the live production server (`vmate.aster0.dev`)

---

## Security architecture & trust model

Because vitapmate handles university credentials and academic records, it is built to keep data on the phone by default and make every trust boundary explicit when a student turns on optional server features.

### 1. On the phone

- **Keystore-sealed credentials (`AndroidSecretPort`)**: Your VTOP password (`files/account.json`) and optional Gmail BYOK OAuth credentials (`files/gmail.sealed`) are sealed with `AES/GCM/NoPadding` (random 12-byte IV, 128-bit tag) using keys in `AndroidKeyStore`. Those keys never leave the device and do not survive an uninstall or transfer to another phone.
- **Backup & transfer exclusion**: Android cloud backups and device-to-device transfers (`app/res/xml/data_extraction_rules.xml`, `app/res/xml/backup_rules.xml`) allowlist **only** `sharedpref/settings.xml`. Passwords, device keys (`device.json`), cookies (`vtop_cookies.v1`), session files, Gmail tokens and cached VTOP pages are excluded.
- **App-private storage & clean teardown**: Cookies, session metadata, cached VTOP pages and the device's Ed25519/X25519 keys live in Android's private app storage using atomic write + `fsync` + rename (`RealFs::write_atomic`). Cookies are kept in a lightweight jar and synced lazily to WebView `CookieManager` only when you open the in-app VTOP browser. Signing out or switching students wipes all student files, cookies and cached pages.
- **Biometric / device-lock gate**: Viewing your saved VTOP password or approving sensitive account/pairing actions requires platform `BiometricPrompt` or device credentials.
- **TLS policy**: Connections trust Android's system CAs plus VTOP's missing Sectigo DV R36 intermediate certificate (`app/res/raw/vtop_intermediate_ca.pem`, added strictly as an intermediate, never a root). Cleartext traffic is blocked, and user-installed CAs and Wi-Fi proxies are ignored (`Proxy.NO_PROXY`) unless the user explicitly enables **Developer → Inspect traffic**.
- **In-memory redaction & local logs**: Secrets in Rust use `SecretString` (redacts `Debug`/`Display` to `[REDACTED]` and zeroes bytes on `Drop`). Logs stay on the phone (`cache/logs/app.jsonl`, never uploaded automatically), release builds compile with `-Zfmt-debug=shallow` to strip derived `Debug` fields, and the logging pipeline (`rust/vmate-core/src/obs.rs`) automatically redacts fields matching `cookie`, `password`, `otp`, `csrf`, `token`, `key`, `secret`, `sealed`, `session`, and `*_code`.

### 2. Consent & network boundaries

- **Direct-to-VTOP by default**: Routine VTOP sign-in and page fetches go directly from your phone to `https://vtop.vitap.ac.in`. Vitap Mate servers are not in the path.
- **Registration number sharing gate (`rust/vmate-core/src/remote/regno.rs`)**: No server identity, proof, push token, mail forwarding or Connected App action runs until you explicitly choose to share your registration number. Turning sharing off revokes the device's server session (`auth:signOut`); deleting the server account marks sharing as declined so it is never recreated silently.
- **Cookie & password consent gate (`rust/vmate-core/src/remote/consent.rs`)**: Every code path that sends a VTOP session or saved password off the phone must pass `consent::allowed` or `consent::allowed_handover`. This is enforced at lint time via `disallowed-methods` in `rust/vmate-core/clippy.toml`. Background/unattended flows, missing UI state or a backgrounded app always fail closed (`ConsentDenied`). Consent and handover approval sheets enable `filterTouchesWhenObscured` to defend against tapjacking.

### 3. Burn-After-Proving account verification

To prove to `vmate.aster0.dev` which VTOP registration number a phone owns **without sending a VTOP password or a live VTOP session**, the app uses a 4-step Burn-After-Proving protocol (`rust/vtop-proof/`, `rust/vtop-verifier/`, `rust/vmate-core/src/remote/account_proof.rs`):

1. **Ticket & binding**: The phone signs `auth:proveStart` with its Ed25519 device key to get a single-use 128-bit ticket (120 s TTL) and opens `wss://vmate.aster0.dev/proof/v2?ticket=...`. `vtop-verifier` redeems the ticket with Convex before dialing VTOP (preventing unauthenticated dial amplification) and both sides bind the request path to `SHA-256("vitapmate-proof-v2:{ticket}:{device}")`.
2. **Relayed pinned TLS 1.2 fetch**: `vtop-verifier` dials `vtop.vitap.ac.in:443` directly and relays raw encrypted TLS 1.2 bytes while recording the transcript (capped at 8 KiB client / 256 KiB server). The phone runs `rustls` pinned to TLS 1.2, `secp256r1` (P-256), `TLS_ECDHE_RSA_WITH_AES_128_GCM_SHA256`, mandatory RFC 7627 Extended Master Secret and no resumption, capturing its single-use ephemeral P-256 scalar `x` in zeroizing memory and fetching `GET /vtop/content?n=<binding>`. The verifier cannot decrypt anything during the relay.
3. **Fail-closed Direct-first burn**: Before revealing `x`, the phone logs out that exact `JSESSIONID` directly against VTOP (bypassing the proxy Worker whenever possible), affirmatively verifies VTOP invalidated the session (`confirm_logged_out_session`) and removes local `session.json`. If logout fails or is unconfirmed, the phone closes the socket and drops/zeroizes `x` without ever revealing it.
4. **Scalar reveal & `<1 ms` verification**: Only after confirmed logout does the phone send `x`. `vtop-verifier` verifies `g^x == X` in constant time, validates VTOP's certificate chain against Mozilla WebPKI roots + Sectigo intermediate, verifies the `ServerKeyExchange` signature and `Finished` MACs, decrypts the transcript, checks strict HTTP framing and body-byte-0 page structure to extract the registration number, and reports the verdict to Convex.

*Trust assumption*: Because the prover knows `x` (and therefore the session keys), `vtop-verifier`'s direct TCP/DNS egress to `vtop.vitap.ac.in:443` must remain trusted; it never accepts transcripts from an untrusted third-party relay.

### 4. What each server component sees (and does not see)

Optional server features split responsibilities so no single component holds everything:

| Component | What it holds / sees | What it never holds / sees |
|---|---|---|
| **Convex backend** (`vmate.aster0.dev`) | Account registration number & keyed `ownerHash`, device public keys (`Ed25519`, `X25519`), SHA-256 hashes of refresh tokens / access keys / OAuth codes, encrypted blobs (`sealedVault`, `sealedSession`, `otpInbox`), and transient handover requests. Sees forwarded OTPs briefly in memory inside `/internal/mail` in order to seal them per device (or complete an active opt-in server login). | Never holds `VAULT_KEY` (cannot decrypt vault or cached sessions), never stores raw access keys or refresh tokens, and never stores academic pages (timetable, attendance, marks, grades, exams, outings, profile, biometric, docs or mess menu). |
| **`vtop-engine`** | Holds `VAULT_KEY` (AES-256-GCM with per-account AAD) to seal/open the opt-in server vault and cached sessions, plus an evictable in-memory cache for active MCP calls. | Stateless on disk. Phone VTOP fetches never route through it. Does not log headers, cookies or bodies. |
| **`vtop-verifier`** | Holds only `VERIFIER_TOKEN` (scoped strictly to `/internal/proof-ticket` and `/internal/proof-done`). | Never holds `VAULT_KEY`, `INTERNAL_TOKEN`, passwords or live VTOP sessions. |
| **Mail Worker** (`mail/`) | Stateless Cloudflare Email Worker holding `MAIL_TOKEN` (scoped to `/internal/mail`). Checks Cloudflare's `Authentication-Results` (DKIM/SPF for `vitap.ac.in` or `google.com`), extracts only OTPs or Gmail forwarding confirmations and drops everything else. Queue retries expire after 10 minutes. | Stores no mail and logs no mail content. |
| **Data saver Proxy Worker** (`proxy/`) | **Opt-in only.** Stateless Cloudflare Worker that forwards only `GET`/`POST`/`HEAD` on `/vtop/*` to `https://vtop.vitap.ac.in` to compress VTOP's uncompressed responses. Because TLS terminates at Cloudflare, VTOP headers, cookies and form bodies pass through the Worker in flight (file downloads always stay Direct). | Keeps zero state and logs no request headers, cookies or bodies. |

Additional server controls:
- **Device auth & revocation**: Signed device calls use Ed25519 (`vm1`, ±120 s skew window). Access JWTs are ES256 (7-day phone TTL; 24-hour key-scoped JWT for the extension), and every Convex call checks live device linkage so unlinking a phone revokes access immediately. Refresh tokens (`vrt_…`) rotate on use; reuse revokes the chain and unlinks the device.
- **OTP sealing**: Forwarded OTPs are sealed per device with ephemeral-static X25519 + HKDF-SHA256 + AES-256-GCM (`AAD = mailbox_id`) and expire after 5 minutes. FCM push payloads carry only sealed boxes or wake-up metadata—never plaintext OTPs, cookies or passwords.
- **Opt-in server storage**: Disabled by default (`cacheSession = false`). Handover cookies on pending requests are scrubbed after 30 seconds when caching is off. Turning storage off or deleting your server account immediately wipes `sealedVault`, `sealedSession`, active logins and evicts `vtop-engine`'s MCP RAM caches.
- **Connected apps & MCP**: Access keys (`vtm_…`, max 10/account) are stored as SHA-256 hashes only. OAuth 2.1 enforces PKCE `S256`, validates redirect URIs (blocking `javascript:`, `data:`, `file:` and fragments), rate-limits per IP and globally, and serves `/authorize` with a nonce-based CSP and `X-Frame-Options: DENY`. Per-key `outings` (requiring two-step confirmation) and `session` (`get_session`) permissions default to off.

### 5. Code, dependency & build hardening

- **Memory safety**: 10 of 13 Rust crates enforce unconditional `#![forbid(unsafe_code)]`; `vtop-analytics` and `vmate-domain` enforce it whenever `ffi` is off (checked in CI). The only `unsafe` code in the workspace is 3 documented Android NDK log/trace C calls in `rust/vmate-ffi/src/android_log.rs`.
- **Static checks & fuzzing**: Phone-shipping crates deny `unwrap`, `expect`, indexing/slicing and `panic` in non-test code; pure crates ban filesystem, network and wall-clock APIs via `clippy.toml`. `cargo-fuzz` targets cover all 26 VTOP parsers (`rust/vtop-proto/fuzz`) and 4 `vtop-proof` parsing/verification surfaces (`rust/vtop-proof/fuzz`, with regression corpora replayed in `cargo test`).
- **Supply chain & CI**: `cargo deny check` runs on every Rust PR against RustSec advisories, yanked crates, registries (crates.io only) and license allowlists (`rust/deny.toml`). All GitHub Actions are SHA-pinned and audited by `zizmor`, checkout steps disable persisted credentials, and Google Play release builds (`android-release.yml`) run with all CI caches disabled.
