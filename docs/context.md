# Start from an engineering question

A new agent should be able to work from a short assignment without the previous conversation. The project holds the decisions, inputs and evidence. The briefing reads those same records at query time. It does not write a second summary, run a test or contact a service.

To [challenge a requirement or decision](reasoning.md), compare `prompts`, `checks` and the actual observations. Follow `next.evidence_details` or add `--evidence-details` for observations, uncertainties, reviewer names and commands. This can expose private data. Draft questions on related inputs appear under `outside.current_drafts`.

## Find the right design

In the [example reader](../README.md#try-a-complete-project), start with a request to reduce the cover holes to 3.4 mm.

```sh
engtrace find cover hole
engtrace find mechanical/interface.json
engtrace context cover --config kit@1
```

1. Read `data.matches` and `data.configurations`. A match gives the exact `key`, its state and the matched terms. Compare the configurations that use it with those that list it as another option. Check the project index if the same terms apply to several subsystems.
2. Select a configuration by its pin. A bare `--config kit` follows the latest revision, including a draft. Compare `latest`, `latest_reviewed` and `pin`. A release name in the briefing is a reference. Use `engtrace verify NAME` to check the original Git data.
3. Read `target` and `requirements`. Follow `mount@1` in `interfaces`. Compare its saved dimensions with the controlling file. The joint fit includes `carrier@1` and `cover@1`. In `checks`, `fit-run@1` applies to those original inputs. The smaller holes need a new result. [Check both trials](fit-change.md).
4. Read `diagnostics`, `coverage` and `omitted` before drawing conclusions. Follow the argument lists in `next` with `engtrace`. Inspect the affected consumers across other configurations before an edit.

`find` matches any term as a case-insensitive substring. It searches IDs, titles, reasons, criteria, goals, parameter names, source paths, SKUs, references, nets and component values. More terms and exact matches rank first. A single project-relative path can also return `path.owners` or a coverage gap. A binding identifies a source. The configuration check tests whether the saved values still match.

Check `outside.current_drafts` before you write. Each row pairs a selected revision with a different draft at the head of that ID. A new revision would make that draft harder to find. Compare the work with `diff`. If a separate proposal is appropriate, give it a separate ID. If someone else is changing the same input, reconcile it or work in isolation. Keep the current draft visible.

Read [`challenges`](reasoning.md#leave-an-objection-for-the-next-reviewer) for objections, proposed answers and reasons to reopen. A question in `find` lists `challenge_in` separately from configuration membership. With one applicable match, `context CHALLENGE --config CONFIG` enters through the selected subject. `from_challenge` preserves the original pin and target. Use `history` for the full exchange.

The default search includes current records, working and latest reviewed configurations, released selections still in the checkout, their inputs and alternatives. Use `find WORDS --config CONFIG@REV` for one selection. Use `releases` or `history ID` to go further back. If there is no configuration yet, use `why ID`, `impact ID_OR_PATH` and `check` for the working design.

For a shared input, compare `target.pin` with `outside.configurations[].selected`. Each row gives the exact input revision and an `impact` argument list for that configuration. A different revision may require a separate analysis. `next.working_impact` follows the current working heads. A draft can displace an earlier selection in that view. If the requested revision is outside the selection, `target.in_selection` lists selected revisions of the same ID.

## Read the briefing

| Field in `data` | What to check |
| --- | --- |
| `target`, `configuration` | Compare exact pins, state and digests. A linked record may still be a draft. Only a decision can mark an option `chosen`. |
| `requirements`, `interfaces`, `calculations` | Check origins, conditions, limits, assumptions and unresolved questions. Review both sides of a fit and their local requirements. |
| `decisions`, `proposals`, `clarifications` | Inspect the choice, reasons, other options and conditions for reopening it. A compatibility decision identifies the retained board and both schematics. |
| `designs`, `affected` | Inspect upstream inputs and consumers, including their source files. `direct` marks a recorded edge to the target. |
| `position`, `coupled_positions`, `placements`, `omissions` | Check each function, pin, tolerance, working limit and linked calculation. Look for an explicit reason for an omitted position. |
| `checks` | Compare `subjects`, `subject_designs` and `credited_for`. A pass for a common requirement can leave another design in `missing_subjects`. A recorded pass with `needs_review` needs attention. Inspect the actual result with `show PIN`. |
| `outside` | Inspect other configurations that use the same ID, other direct consumers and related revisions. Look for failed trials, including a different result ID with the same test and a shared subject ID. These entries supply no test credit here. |
| `unallocated`, `excluded`, `coverage` | Distinguish an open gap from a scoped exclusion. Check uncovered file counts, changes outside an imported value and export warnings. |

`repeat_on_change` marks evidence downstream of the requested record in this selection. `checks[].retests` names failures that a current repeat resolved. Read those earlier results under `outside.revisions`. Use `show PIN` for recorded observations. Conflicts and failed checks take priority over draft notices in short replies.

A quote edit and a design substitution can have different effects. If a substitute changes the circuit, inspect the position and schematic too. Follow any other edited inputs with `impact`. The briefing cannot identify an unrecorded dependency, a renamed experiment with no common links or physical suitability.

## Inspect cost and stock

```sh
engtrace context circuit:R1 --config kit@1 --cost
engtrace context film --config kit@1 --cost
```

For R1 the installed subtotal covers one resistor. The order total includes both uses of the same item. The part view keeps the two roles separate. `cost.lines` gives the matching assembly paths. `cost.installed_cost` is their subtotal by currency. Check `estimated`, `unpriced` and `status`. An empty match or an unpriced part leaves a gap.

`cost.configuration_totals` covers all uses of each matched item in the configuration. Pack rounding and stock apply there once. Review `counts` and their origin. Use `--stock ID@REV` for a specific count. A bare ID can apply a draft. Check `cost.stock_state` and compare the latest reviewed count. A count makes no reservation. Use `bom CONFIG --built PIN` for a recorded build.

Look for `newer_offer` on both the installed totals and the alternatives. Use `engtrace bom CONFIG --stock PIN --reprice` to apply the latest reviewed equivalent offers to installed items. Evaluate alternatives separately. An offer can change price, pack, currency or origin. The physical fields and source hashes must still match. The same SKU alone is insufficient.

Use `alternative_for` to find the bill, slot and installed item when you start from a substitute. For a single line, `next.installed` leads to the installed position or item. Check the limits, shared consumers and evidence there. `cost.alternatives` and `cost.alternative_counts` stay separate from the totals. A listed alternative can still lack qualification. The configuration check covers the selected inputs. Recheck the sources and evidence for a candidate before adopting it.

## Output and limits

Both commands use the [CLI JSON format](../README.md#give-an-agent-a-task). Add `--compact` before the command to remove indentation. Each list defaults to 12 rows. `omitted` gives the count left out at each path, including nested lists and parameter maps. Use `--limit N` up to 1000 or a narrower target. Pins, intervals and argument lists stay intact. The bound is on rows. Long source text can still be large.

- `find` exits 0 even for zero matches. It never selects a target.
- `context` without `--config` returns candidates and exits 1. An ambiguous reference exits 2 with `diagnostics[].candidates`. Use an exact key such as `circuit@1:R1`.
- `context` exits 1 with data for a known record outside the selection or a configuration with findings. It groups unrelated findings by code. Run `check --config CONFIG@REV` for all findings.
- A clean briefing means the recorded configuration passed the trace checks in this checkout. Use the [integration check](integration.md) against a trusted Git base before merging. Review the engineering evidence separately.
