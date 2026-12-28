---
trigger: always_on
description: Wire new local macOS apps with shared dev code signing, /Applications installation, and --run restart.
---
# macOS App Signing & Bundling

- When creating a new local macOS app project (SwiftPM or script-built), include a `scripts/bundle.sh` script that:
  - Builds the `.app` bundle,
  - Signs it via `~/.dotfiles/bin/sign-dev-app "$APP_BUNDLE"` when executable (falling back to `codesign --force --deep --sign - "$APP_BUNDLE"` and `codesign --verify --deep --strict "$APP_BUNDLE"`),
  - Stops any running instance, replaces `/Applications/<App>.app`, and verifies the installed bundle,
  - Relaunches from `/Applications/<App>.app` when `--run` is passed or if the app was already running.
- Never create per-app self-signed certificates when `~/.dotfiles/bin/setup-dev-signing` (`"Greg Dev"`) is available; reuse the shared identity so Accessibility permissions persist across rebuilds.
- For new Xcode macOS apps, prefer selecting the `"Greg Dev"` signing identity in Signing & Capabilities (or calling `~/.dotfiles/bin/sign-dev-app` in a post-build phase).
