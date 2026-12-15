# Security Policy

## Supported versions

Vela is pre-1.0. Security fixes are applied to the `main` branch and the latest published pre-release, if any.

## Reporting a vulnerability

Please do not open a public issue for a suspected vulnerability.

Use GitHub's private vulnerability reporting:

1. Open the repository's **Security** tab.
2. Choose **Report a vulnerability**.
3. Include a minimal reproduction, affected commit/version, impact, and any suggested fix.

If private reporting is unavailable, email the maintainer at `gpm.pontes@gmail.com` with the subject `Vela security report`.

Please allow time for triage before public disclosure. We will acknowledge reports as soon as possible and coordinate a fix and disclosure timeline with you.

## Scope

The compiler, language server, playground server, and generated-code toolchain are in scope. Vulnerabilities in third-party dependencies should be reported upstream as well; we will track and update affected dependencies.
