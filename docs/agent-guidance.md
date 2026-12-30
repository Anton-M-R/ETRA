# Engineering Trace in an existing repository

Opt in by copying relevant instructions into `AGENTS.md`. Set the project root, releases, trusted Git base and approval rules. Installation and `init` never edit your instructions. See [briefings](context.md).

## Engineering changes

- Start at the engineering index. Check the working tree and `.engtrace/project.json`. Preserve unrelated work. To extend coverage, use `engtrace scan [PATH ...]`. Check `facts`, `omitted` and `gaps`. Confirm `inferred` owners and dependencies. Agree on scope before migration.
- Use `engtrace find WORDS` and `engtrace releases`. Verify the baseline with `engtrace verify NAME`. Read `engtrace --compact context KEY --config ID@REV`. Use `SCHEMATIC@REV:REF` for a position. Resolve ambiguity. Inspect diagnostics and omissions. Check `outside` for drafts, earlier trials and other configurations.
- For `--cost`, use only applicable `--stock PIN` counts. Trace alternatives to positions. Use `engtrace bom ID@REV --stock PIN --reprice` for current offers. A shared SKU cannot establish equivalence.
- Check `engtrace work --config ID@REV` for questions and investigations. Share intent early. Give each draft `proposal` a unique ID, a public `investigator` and exact targets in `changes`. Compare shared Git refs with repeated `--with REF`. Check `divergent_pins` and `repeat_together`. Test shared limits on the combination even after a clean merge.
- Challenge the need, derived limits and selected design. Distinguish external constraints from preferences and assumptions. For consequential choices, explain what fails without them, whether existing work suffices and whether a simpler solution works. State when to reconsider.
- Follow `prompts`. Compare `checks[].credited_for` with actual methods, observations and operating conditions. Justify bounds. `--evidence-details` can disclose private data. A recorded pass cannot establish necessity. A missing link leaves the effect unknown.
- Read values from their controlling sources. Use `critical` for consequential numeric limits and `joint` for combined limits. Share reasons across equivalent items. Keep positions, roles and limits distinct.
- Keep design IDs stable across file moves. If you change a number, set `replaces` to the exact predecessor. Keep the link through review. Check earlier trials and questions before release.
- Leave a reviewable draft. Preserve `base` from `edit` and pin exact inputs. Record unknowns in `open`. To dispute a claim, save a `challenge` with a question in `title`, an exact `target` and a `reason`. Preserve dissent, failed trials and other drafts. Never rewrite saved records or assume review authority.
- Preview related drafts with `engtrace save FILE --dry-run`. Use an array in dependency order. Check pins and `coverage`. A configuration selects a proposal through a decision.
- Revise a changed requirement at its source. Preview affected drafts with `engtrace repin --config ID@REV --replace OLD=NEW --dry-run`. Review `manual`, copied reasons and the exact pins in `apply`. Inspect commands before execution. Bind indirect inputs. Repeat affected checks, including both sides of a fit.
- Before committing, review native and register diffs. Run project checks and `engtrace check --base BASE`. During adoption, use `--incremental` and report deferred gaps. For release, also check `--config ID@REV --base BASE`. Recheck the baseline and unrelated work.
- Leave the decision, reasons, affected pins and tests in the project. Report what still needs human judgment or physical verification. Exclude secrets from arguments and captured text.
