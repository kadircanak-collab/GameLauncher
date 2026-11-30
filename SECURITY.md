# Security Policy

## Architecture & Data Protection
- **Strict Content Security Policy (CSP):** External script execution is blocked in the Tauri WebView.
- **Restricted Asset Scope:** Tauri's `asset://` protocol is restricted exclusively to the application's own media cache directory (`$DATA/GameLauncher/**`, `$APPDATA/**`).
- **Isolated OAuth / OpenID Popups:** Sign-in windows for Steam, Epic Games, and GOG run in `incognito(true)` mode with `WebviewUrl::External` (zero Tauri IPC privileges), wiping session cookies upon close.
- **Windows DPAPI Storage:** All OAuth tokens and API keys are stored encrypted inside Windows Credential Manager (with automatic chunking for long JWT tokens). Plaintext credentials are never written to SQLite or log files.

## Reporting a Vulnerability
If you discover a security issue, please open a private security advisory on GitHub at:
https://github.com/kadircanak-collab/GameLauncher/security/advisories/new
