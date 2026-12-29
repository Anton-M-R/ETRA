# Engineering Trace in an existing repository

If your team adopts Engineering Trace, copy the relevant lines below into `AGENTS.md`. Set the project root, selected configuration and trusted integration base there. Keep local approval rules. Installation and `init` never edit agent instructions.

## Engineering changes

- Start at the engineering index and `.engtrace/project.json`. Without a register, inventory the native sources, generators, outputs and checks. Agree on coverage before initialization or migration.
- Before edits, trace the need with `engtrace why ID --config CONFIG`. Use `SCHEMATIC:REF` for a position. Inspect `engtrace impact ID_OR_PATH` across configurations. Use `check` to locate existing gaps and `review CONFIG` for decisions or evidence when relevant.
- Separate functions, measurable qualities, constraints, preferences and assumptions. For a consequential choice, explain what fails without it, whether existing work suffices and whether a simpler solution removes the need.
- Read values from the controlling source. Share a reason across equivalent items. Keep distinct positions, roles, pins and critical limits. Leave incidental geometry in the model.
- Propose drafts. Preserve `base` from `edit` and pin exact inputs. Reconcile concurrent edits. Only a configuration selects a proposal through a decision. Never rewrite saved records or assume review authority.
- Revise a changed requirement at its source. Revisit affected designs, selections and evidence. Inspect commands before execution. Bind indirect inputs. Repeat affected checks, including both sides of a fit.
- Before committing, inspect the native and register diffs. Run project checks and `engtrace check --base BASE`. For a release candidate, add `engtrace check --config CONFIG@REV --base BASE`. During adoption, use `engtrace check --incremental --base BASE`. Deferred gaps remain unapproved.
- Report the selection, evidence, failed or skipped checks and remaining physical verification. Keep secrets out of recorded arguments and captured text.
