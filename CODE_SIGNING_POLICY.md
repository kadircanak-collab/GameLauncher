# Code Signing Policy

Free code signing provided by [SignPath.io](https://signpath.io/), certificate by [SignPath Foundation](https://signpath.org/).

## Project & Build Integrity
- **Repository:** https://github.com/kadircanak-collab/GameLauncher
- **License:** MIT License (OSI-approved, 100% open-source, zero proprietary modules).
- **Build Environment:** All signed release binaries (`GameLauncher_*_x64-setup.exe`, `GameLauncher_*_x64_en-US.msi`, `GameLauncher_x64_portable.exe`) are built strictly from this public repository on GitHub-hosted `windows-latest` runners via `.github/workflows/release.yml`.
- **Reproducibility & Verification:** Unsigned build artifacts are uploaded via GitHub Actions and submitted directly to SignPath via `signpath/github-action-submit-signing-request` together with `SHA256SUMS.txt`.

## Team Roles
- **Committer & Approver:** [@kadircanak-collab](https://github.com/kadircanak-collab)
- Only tagged releases (`v*`) built from verified commits on `main` are eligible for release signing.

## Privacy Policy
GameLauncher is a 100% local Windows desktop application:
- **Zero Telemetry & Zero Analytics:** GameLauncher does not collect, track, or transmit personal data, usage metrics, or game libraries to any developer-operated server.
- **Local Storage Only:** Library metadata, disk sizes, playtime history, and cached artwork are stored exclusively on the user's own PC (`%APPDATA%\GameLauncher`).
- **Zero-Password Authentication:** Optional Steam (OpenID 2.0), Epic Games (OAuth2), and GOG (OAuth2) sign-ins occur inside isolated incognito WebView windows directly on official provider domains. Passwords and 2FA codes never pass through GameLauncher.
- **Encrypted Credential Storage:** OAuth tokens and optional API keys (SteamGridDB, IGDB) are encrypted locally using **Windows Credential Manager (DPAPI)** and deleted immediately upon disconnect.
