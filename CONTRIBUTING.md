# Contributing to Boltty

Thank you for wanting to help. Boltty is a small project with one maintainer, so these rules exist to keep review
time for the work that is worth it. A pull request that does not follow them is closed without review.

## Before you write code

- **Bug fixes and small changes** (a few dozen lines, one file or two): open a pull request directly.
- **Anything bigger** (a new feature, a new setting, a refactor, a new dependency, a change to the socket API or the
  config): open an issue first, say what you want to change and why, and wait for a yes. A large pull request that
  arrives without one is closed, however good it is.
- **Security problems**: do not open an issue. Report them privately through GitHub's "Report a vulnerability" on
  the Security tab.

## What every pull request needs

- **One change.** No reformatting, renames or clean-ups of code you did not otherwise need to touch.
- **A check that proves it.** Boltty is built against gates: checks whose expected result is worked out before the
  code is written. A fix comes with a test or gate check that fails without it and passes with it; a feature comes
  with the checks that show it works, including bad input. Never weaken an existing expected value to make a check
  pass.
- **Real results.** Run `cargo fmt --check`, `cargo clippy --workspace --all-targets -- -D warnings` and the tests or
  gates your change touches, and paste their actual output in the pull request.
- **Documentation in the same change.** If behaviour a user can see changes, update `docs/`, the README and
  `CHANGELOG.md` with it.
- **Dependencies** only with a permissive licence (MIT, Apache-2.0, BSD, ISC, Zlib and the like), each named with its
  licence in the pull request. Copyleft and source-available licences are not accepted.
- **Plain commit messages** that say what changed and why, each signed off (see below).

## AI tools

You may use AI coding tools. You may not hand your responsibility to them.

- **You understand every line you submit** and can explain and defend it in review yourself. "The tool wrote it" is
  not an answer, and a pull request whose author cannot explain it is closed.
- **Say what you used.** The pull request description states whether AI tools wrote or changed any of the code,
  tests or text, and which parts.
- **You ran it.** Code that was generated and never built, run or tested by you is not a contribution. Neither are
  tests written to match the code's output rather than the expected behaviour.
- **No unattended agents.** Pull requests, issues and review comments must come from a person who read what they
  post. Accounts that open pull requests or file issues automatically are blocked.
- **No mass changes.** Sweeping edits across many files (style passes, "modernising", invented features, mass
  comment or doc rewrites) are closed unless an issue asked for them.
- **Keep the tool out of the repository.** No tool or model names, generated-by lines or tool trailers in commits,
  code, comments or docs, and no tool instruction files or settings folders.

Repeated pull requests that ignore these rules get the account blocked from the repository.

## Licence of contributions

Boltty is licensed under either [MIT](LICENSE-MIT) or [Apache-2.0](LICENSE-APACHE), at your option.

Unless you explicitly state otherwise, any contribution intentionally submitted for inclusion in the work by you, as
defined in the Apache-2.0 license, shall be dual licensed as above, without any additional terms or conditions.

## Sign-off

Every commit carries a `Signed-off-by:` line with your real name and e-mail (`git commit -s`). With it you certify
the [Developer Certificate of Origin 1.1](https://developercertificate.org/): that you wrote the change or otherwise
have the right to submit it under the project's licence, for example that it does not belong to your employer.
Pull requests with unsigned commits are not merged.

The name Boltty and its logo are trademarks of Servorra LLC and are not licensed with the code: a fork needs its own
name and logo.
