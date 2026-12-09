# Security policy

## Supported versions

Security fixes go into the latest release. Please upgrade before reporting.

## Reporting a vulnerability

Please do not open a public issue for security problems.

Use GitHub's private reporting instead: open the repository's **Security** tab and choose
**Report a vulnerability**. Include the Drivik version, how to reproduce the problem, and what an attacker could do
with it.

You will get an answer within a week. Once a fix is released, the advisory is published with credit to you, unless
you prefer otherwise.

## Scope

In scope: the Drivik server, its web app, the container image and the deployment files in this repository.

Out of scope: problems that need an admin account (admins can read every file by design), a compromised host, or
a leaked `master.key`.
