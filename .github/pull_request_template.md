## What and why

<!-- What this changes, and the problem or issue it addresses ("Fixes #123"). -->

## How it was tested

<!-- The checks you ran and what you saw; for UI changes, the OS and a screenshot. -->

## Checklist

- [ ] `bun run check` and `bun run test` pass.
- [ ] New or changed behavior has tests ([CONTRIBUTING.md](https://github.com/asingingbird/picos/blob/main/CONTRIBUTING.md#tests)).
- [ ] New UI strings are in both `app/src/lib/i18n/en.ts` and `zh-CN.ts`.
- [ ] `docs/DESIGN.md` describes what changed, and the Mac or Linux check lists have a row for anything only those systems can show.
- [ ] A new Rust dependency is under `[workspace.dependencies]`, has an acceptable license (`cargo deny check`), and has a row in DESIGN.md §11.
- [ ] Commit messages follow [the format](https://github.com/asingingbird/picos/blob/main/CONTRIBUTING.md#commit-messages).
