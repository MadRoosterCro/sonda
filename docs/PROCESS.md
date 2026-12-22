# Process

This document holds how work on Sonda is done. If it disagrees with `PROJECT.md` about
process, this document wins.

## Scope

- Do not invent requirements. If something is undefined, ask, or record the assumption
  with its reason.
- Ask only questions that block the work. Decide the rest with a sensible default and
  record it.
- A new dependency needs explicit approval and an update of `PROJECT.md`.
- Stop and ask before changing: the allowlist, the output file formats, the public API
  of `sonda-core`, the architecture, the build, or anything that touches privacy.
- Name the trigger before changing code that falls under the previous point.

## Safety

- Anything new that talks to the car goes through `Car::request`.
- Nothing is concluded about a car without checking it on the car or in a test.
- Do not describe known security holes in code, tests, commits or documents.
- Do not copy or log secrets. Do not put real car data in the repository.

## Code

- Simple and direct. No layers for future needs.
- New code that replaces existing code behaves the same.
- Shared code lives in one place. No copies; where a second copy would appear, the
  first is moved to where both can use it.
- No bare numbers or strings with a meaning. A limit, threshold, identifier or name
  used by the logic is a named constant, with a short note on where the value comes
  from when that is not obvious.
- No empty stubs or placeholders. A function either does its work or is not there.
- No unused variables, constants, parameters, imports or functions, on any system
  the code is built for. What only one system needs is limited to that system.
- No dead code: nothing commented out, nothing unreachable, nothing kept for later.

## Tests

- A test earns its place only if it can fail for a reason the code does not make
  obvious. Do not test the language or a library.
- Test behaviour, not implementation.
- Prove a new test: break the line it covers and check that the test fails.
- Never delete the only cover of a real decision. Replace it with a stronger one.

## Verification

- Take the commands from `PROJECT.md`.
- Every change ends with check, lint and tests, then the formatter.
- Never claim something passes without running it.
- A green test suite says nothing about a real car. Confirm on the car and say so.

## Git

- Commit only when a person asks.
- Never `git add -A`. Name the paths.
- Commit message: `<type>(<slug>): <summary>`, one line, types feat, fix, test, docs,
  chore.
- Small commits. Finished history is not rewritten.
- Never commit secrets or local settings.

## Checkpoint

Work ends with: changed paths, commands run and their results, deviations, and open
decisions.
