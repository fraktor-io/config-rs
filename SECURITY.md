# Security Policy

## Supported versions

No version has been released yet. Until the first release, only the latest commit on `main` is supported. After it, only the latest release gets security fixes.

## Report a vulnerability

Report vulnerabilities only through GitHub's [private vulnerability reporting](https://github.com/fraktor-io/config-rs/security/advisories/new). Do not disclose them in public issues or pull requests.

Please include:

- The affected crate, its version or commit, and the enabled features.
- A minimal configuration text or program that triggers the issue.
- The impact, for example a panic on untrusted input, unbounded memory use, or an include that escapes its sandbox directory.

## Response

The project is maintained by an individual, so responses are best effort. We aim to acknowledge a report within 7 days.

## Disclosure

We follow coordinated disclosure. Please keep the details private until a fix is available, for up to 90 days from the report as a guideline. After the fix, we publish a GitHub Security Advisory and credit the reporter if they wish. Once the crates are on crates.io, we also register the advisory with [RustSec](https://rustsec.org/).

## Out of scope

- Misuse of the library in an application.
- Vulnerabilities that exist only in development tools, such as Quint, Lean, or the fuzzing library. Report these to the upstream project.
- An error that the library returns because the input reached a documented limit, such as the nesting depth.

There is no bug bounty program.
