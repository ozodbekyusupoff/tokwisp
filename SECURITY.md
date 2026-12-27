# Security policy

## Supported versions

Only the newest release gets security fixes.

## Report a vulnerability

Please do not open a public issue. Use [private vulnerability reporting](https://github.com/ozodbekyusupoff/tokwisp/security/advisories/new) on GitHub.

Include the version (`tokwisp --version`), your system, the agent, the steps, and what an attacker gains. Replace real secrets in samples.

You will get an answer as soon as the maintainer has read the report. This is a small free project, so there is no guaranteed response time and no paid reward. You will be named in the release notes if you wish.

## In scope

- A repository, web page or tool output that makes TokWisp run code, read files outside the project, or change files
- A way to reach the dashboard from another site or computer
- Credentials written to disk although `redact` is on and the format is supported
- `init` or `uninstall` damaging a settings file
- A hook that approves a command for the user or hides it from a deny or ask rule
- Installing or updating a program whose checksum does not match

## Out of scope

- A program that already runs as your user and reads your files
- Secrets in a format that redaction does not know. Please report the format as a normal issue
- Hostile text in tool output that reaches the model with or without TokWisp

How TokWisp is built to limit damage is described in the [security model](docs/guide/security-model.md).
