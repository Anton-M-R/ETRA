# Inspect a project in a browser

Run the command from the project root. For example, use the [reader project](../README.md#try-a-complete-project).

```sh
engtrace report kit --activity --output ../reader.html
```

Open the file directly in a modern browser with JavaScript enabled. The file includes the data, script and styles. It needs no server or network connection.

The JSON reply gives the configuration pin, snapshot ID, counts and findings. An exit code of 1 still writes a report. An exit code of 2 means the command could not complete. Check the error before using an older file.

## Read the snapshot

**Review** shows the result of `check --config kit`. Start at a blocker or a requirement. Expand a group of findings to inspect each affected revision. Select a result to inspect its recorded outcome, subjects and inputs. A recorded pass can be stale. Use the matrix to see which passes apply. Select a stale result to see its causes. Follow an affected record to its direct consumers and further impact in this selection.

[Review challenges](reasoning.md#leave-an-objection-for-the-next-reviewer) show objections and their status. Follow the question to its original target, the current revision, the proposed or reviewed answer and its supporting results. An open or reopened reviewed challenge holds a new release. Draft questions and prompts for engineering judgment can appear even when the trace check passes. Compare the stated test inputs and credited claims with the actual procedure.

An explicit `replaces` link carries the question to the replacement. If the selection includes both designs, check the review status and applied results for each. **Previous selection** identifies a question from an earlier reviewed configuration. **Previous design** identifies a question linked by a trial without that earlier selection. Follow the links to the earlier subject and the possible replacement. Decide whether the objection still applies.

**Tested designs** lists the implementations reached through the subjects, including members of a tested assembly. A linked design can still lack a passing result for a particular requirement.

Follow **Conflicting evidence** from a blocked pass to the result that contradicts it. Use **Tested on** to inspect the original drawing when a revision or part number changed. Inspect the test and any rejected repeats even if the configuration omits them. A draft repeat stays outside the selection until the team selects it or it becomes an applicable reviewed repeat.

Check **Separate roles** beside the verdict. The check treated two designs that share a source or a member as independent. Follow the links to the result, earlier part, configuration and any named replacements. Compare the designs before relying on that distinction.

An **earlier trial** alert means an earlier test covered a target outside this selection. Open the alert even if the trace check passed. Follow the earlier result, its targets and any later recorded pass. Compare the designs, including members of a disassembled unit. Decide whether the original limit still applies.

Open **Repeated checks** to compare earlier failures and accepted repeats. From a passing repeat, follow **Earlier failures** to see what failed and which procedure the team used. Follow **Repeated by** to return to the accepted result. A repeat can address a failure without earning credit for a requirement.

Open **Recorded results** to distinguish a command run from an attestation. The default HTML omits the reviewer fields on results and title corrections. Names in free text remain visible. For a private review, add `--evidence-details` to include saved observations, uncertainties, command arguments, tool and reviewer names. Compare the command and observations with the procedure. A successful process can run the wrong check. A linked report can describe different conditions.

Select a decision to see the chosen proposal, alternatives and rationale. Check the answers about removal, existing work and simpler designs. An unanswered question on a selected decision blocks release. A human must judge the answers.

Check **Critical omissions** and **Export reminders** even when the trace check passes. Follow an omitted position to its coupled positions and calculation. Check that the selected variant still meets the requirement.

**BOM** shows installed quantities along each path. Open a branch to see its children. Each subtotal includes the parent quantities. Costs stay in the quoted currencies. Missing prices leave partial totals. Alternative parts stay out of the totals.

A partial purchase total can be zero when every part still needed lacks a price. Check **Missing prices** in the report or `unpriced` in the CLI result. Get the missing quotes before using the total.

Select a position to inspect its purpose, nets, limits and evidence. Select a part to see its placements. The detail panel focuses on results for the linked design and the assemblies that contain it. Use **All subjects** or select the requirement to see results for other designs. For a shared role such as a fastener, the inherited evidence applies to the assembly.

Use `--stock PIN` to apply a stock observation. Read its origin beside the totals. Confirm that this count applies to this order. A note that reserves stock for service cannot prevent its use in an estimate. Open the count to see the relevant items. Follow each alternative to its offer and the paths where it could be used. An alternative needs separate review before substitution.

The summary marks a draft stock count or build. Select the notice beside the trace status to inspect that observation. **Counted** shows the recorded quantity and links to the counted revision if only the commercial offer differs. Check **Purchase** for the quantity that remains after allocation.

**Purchase** applies pack sizes after stock. It marks an unlisted part as `0 assumed`. Without a stock observation, it plans the whole purchase. The totals at the top use the pinned offers. When a newer reviewed offer applies, **Latest reviewed offers** shows a second calculation with the same stock, as in `bom CONFIG --stock PIN --reprice`. Check the currency, pack size and source. The comparison leaves the design and any frozen bill unchanged.

Add `--built PIN` to compare an observed build with this exact configuration. The design can pass its trace check even when a unit differs. Select the **As built** warning beside the result to see deviations, extra items and paths with no observation. Select the build and actual part numbers to inspect the records. A missing bill or an incomplete selection can leave some details unavailable.

Check the file before sharing it. A bill can expose supplier terms, alternative prices and project source names. Stock and build options can include count origins, serial numbers and lots even without `--evidence-details`.

**Activity** is optional. With `--activity` the report includes up to 50 recent check, run, release and verification attempts across this checkout. Issue counts use the retained history. A later comparable check can resolve an issue. Missing history limits the comparison. See [activity](activity.md) for what the CLI records.

Press `/` or use the search control to find a pin, title, part number, net, position or source path. Press Enter to open the first match. In a narrow window, close the details panel with Escape or the close button.

## Refresh and share

Choose **Snapshot** for the SHA-256 ID of the embedded data and a command that keeps the exact pins. Set the output path to the previous file and rerun the command. Reload the tab. Use a bare ID to follow the latest configuration revision. The ID changes with the displayed data. It does not certify the checkout or identify a release.

For an adoption review, omit the configuration. Use `engtrace report --base HEAD --incremental --output ../coverage.html` to list unchanged legacy gaps separately. For a configuration review, `--base COMMIT` checks history and policy against a trusted commit. The report neither runs tests nor creates a baseline. Use `release` and `verify` for the committed design.

Keep the HTML outside controlled paths and Git metadata. Use a new filename or an existing report. Treat the entire file as project data. It can contain design details, prices, review notes, source paths and build identities. The activity summary omits actors, command arguments and private output. The separate `--evidence-details` option reads the versioned records, including any text saved with `--capture-stdout`. It never adds local activity logs. Review the file before sharing it. Open only HTML from a source you trust.
