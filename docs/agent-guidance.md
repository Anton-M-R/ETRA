# Engineering Trace in an existing repository

If your team adopts Engineering Trace, copy the relevant lines below into `AGENTS.md`. Specify the project root, how to identify a released configuration and the trusted integration base. Keep local approval rules. Installation and `init` never edit agent instructions. See the [briefing guide](context.md).

## Engineering changes

- Start at the engineering index and `.engtrace/project.json` if present. Use `engtrace scan [PATH ...]` before initialization or to extend coverage. Check `facts` at their sources. Confirm each `inferred` owner, dependency, generator and output. Inspect `omitted` and `gaps`. Agree on coverage before initialization or migration.
- Before edits, check the working tree. Preserve unrelated work. Use `engtrace find WORDS` for candidate records and configurations. Check `engtrace releases` and verify the relevant baseline with `engtrace verify NAME`. A newer revision can be a draft.
- Read `engtrace --compact context KEY --config ID@REV`. Use `SCHEMATIC@REV:REF` for a position. Inspect diagnostics, `omitted` counts and earlier trials in `outside`. Resolve ambiguous targets before edits.
- Check `engtrace work --config ID@REV` for open questions and overlapping investigations. Share early intent on shared work with a draft `proposal`. Give it a distinct ID, a public `investigator` label and exact targets in `changes`. Commit only when authorized.
- Check the controlling sources and evidence. Use `show PIN` for missing details. Follow `outside.configurations[].impact` for other selections. Unscoped `impact` follows the working heads. A missing link leaves the effect unknown.
- For cost, add `--cost` and use `--stock PIN` only for an applicable count. Trace an alternative back to the installed position. Use `bom CONFIG --stock PIN --reprice` for current offers. A shared SKU alone cannot establish equivalence.
- Challenge the need, each derived limit and the chosen solution. Distinguish imposed constraints from preferences and assumptions. For a consequential choice, explain what fails without it, whether existing work suffices and whether a simpler solution removes the need.
- Read `prompts` and compare `checks[].credited_for` with actual observations, conditions and load cases. Use `--evidence-details` with care. Verify the method and basis of critical limits. A recorded pass cannot establish necessity.
- Use `critical` for consequential numeric limits and `joint` for combined limits. Read `challenges`. Record unknowns on your draft in `open`. For a consequential objection to an existing claim, save an independent `challenge` draft with a question in `title`, the exact `target` and a `reason`. Preserve dissent and failed evidence.
- Read values from the controlling source. Share a reason across equivalent items. Keep distinct positions, roles, pins and critical limits. Leave incidental geometry in the model.
- Preview linked drafts together with `save FILE --dry-run`. Use an array in dependency order, one revision per ID. Check `coverage` and the resolved pins. A batch cannot approve work.
- Propose drafts. Preserve `base` from `edit` and pin exact inputs. Check `outside.current_drafts`. Keep unrelated drafts at the head of their IDs. Reconcile concurrent edits or isolate the proposal. Only a configuration selects a proposal through a decision. Never rewrite saved records or assume review authority.
- Revise a changed requirement at its source. Revisit affected designs, selections and evidence. Inspect commands before execution. Bind indirect inputs. Repeat affected checks, including both sides of a fit.
- Before committing, inspect the native and register diffs. Run project checks and `engtrace check --base BASE`. For a release candidate, add `engtrace check --config CONFIG@REV --base BASE`. During adoption, use `engtrace check --incremental --base BASE`. Deferred gaps remain unapproved.
- Recheck the baseline and unrelated work. Report the selection, affected consumers, evidence to repeat, failed or skipped checks and remaining physical verification. Keep secrets out of recorded arguments and captured text.
