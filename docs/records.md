# Record and query guide

Use the [reader example](../README.md#try-a-complete-project) for the shell commands below. Start in its generated directory before changing any files. The JSON fragments illustrate record shapes. Use `engtrace schema KIND` for the full list of fields, nested keys and link targets.

`required` lists the fields for a draft. `selection_fields` lists additional fields that the gate always requires for that kind. A source can supply some of these fields. `values` gives the allowed choices for fields such as `verification`. For a test, `run_modes` lists the modes that a local command can verify. The schema alone cannot check the links, source files or evidence. Use `save --dry-run` and `check --config` for those checks.

## Ask a small question first

Start with `engtrace find divider` if you do not know the ID. Read the [task briefing](context.md) with `engtrace context circuit:R1 --config kit@1`. Use the queries below for more detail.

Use `engtrace work --config kit@1` for [open questions and overlapping investigations](integration.md#parallel-work). Investigations are draft proposals. Their `changes` references describe intent without adding dependencies or claiming ownership.

```sh
engtrace list --kind configuration
engtrace why circuit:R1 --config kit
engtrace why screw --config kit
engtrace review kit
engtrace impact mechanical/interface.json --config kit
engtrace check --config kit@1
```

`why` returns the upstream `nodes` and `edges`. An edge points from a consumer to an input. For a position, inspect `position` for its function, value and pin map. Inspect `placements` for the uses of a part. `review` collects the decisions, assumptions and questions for a reviewer. `impact` follows the dependencies in the other direction. Use `--config` to limit queries to one selection. An explicit pin outside that selection is an error.

For example, `why circuit:R1 --config kit` includes the divider calculation. `why circuit:J1 --config kit` shows the connector and the common circuit decision. Use `why circuit --config kit` for all the inputs to the schematic. When you start from a purchased part, `why` follows each placement or drawing in the bill. A line with only a shared role inherits the assembly inputs. A line with no role or binding stops at the owning bill. Check why the item belongs there.

A selection can still refer to two schematic revisions during an edit. If `why circuit:R1 --config kit` is ambiguous, inspect `diagnostics[].candidates`. Use an exact position such as `circuit@2:R1`. A bare `R1` can also return candidate paths.

Read `data.needs_review` and `diagnostics` from `check`. A query such as `matrix`, `graph` or `bom` can succeed on an incomplete design. Use the exit status of `check --config` for the gate. Use `graph --config kit --dot` for Graphviz input. The JSON graph is the default.

Read `review kit` to see how each result was recorded. An entry with `recording: run` gives the process exit status. An `attestation` has no recorded run. Bind the report in `sources` when you save an attestation. See `schema evidence` under `when_selected` for the alternatives. Saving a draft can succeed without the report. The selection check will flag the gap.

Check `show RESULT@REV` for one result or `review kit --evidence-details` for all selected observations, arguments, tools and reviewer names. Compare the actual procedure, inputs and observations with the acceptance conditions. A zero exit status alone cannot show that the command tested the design.

## Make one change

1. Read `engtrace edit ID`. Modify only its `data` object. Keep `base`. Omit `base` for a new ID.
2. Submit that object to `engtrace save - --dry-run` on standard input. Review the resolved inputs and snapshots. Remove `--dry-run` to append a draft. Use `--reviewed-by NAME` only for an actual review.
3. Read the resulting `data.pin`. Revise affected consumers explicitly. Run `check` and inspect the selected configuration. Commit the new files together.

To propose several linked drafts, give `save` an array of records in input order. Each ID appears once. Pin an earlier member of the same array by its predicted revision. Keep `base` for each existing ID. See [the indicator](first-project.md#link-the-code-to-a-need).

Use `save FILE --dry-run` to inspect `drafts`, including the resolved input digests and imported snapshots. `coverage` lists controlled paths that gain or lose an owner in the working register. `uncovered_count` includes all remaining controlled gaps. For a coverage preview of one draft, use an array with one member. A single object returns the record directly. File ownership alone gives no approval. Run the normal checks after you save.

An array can only create drafts. A validation error writes none. Publication writes one immutable revision at a time. A concurrent write or an I/O failure can leave a prefix of the array. Read the error, inspect `history`, compare digests and submit only the remaining work with corrected pins. Do not retry the whole array blindly. See [parallel work](integration.md#parallel-work).

An `unchanged` error means the design and inputs match the current revision. Keep its pin. Omitting `--reviewed-by` does not reopen a reviewed design input as a draft. For an intentional reissue, describe the change in `reason`. You can return a configuration to draft for review. You can also repeat a test, stock count or build observation even when the result is the same.

To find a group of consumers, preview `engtrace repin --config kit@1 --replace mount@1=mount@2 --dry-run`. Review the [proposed pins and separate work](fit-change.md#limits-of-repin). To select specific consumers, preview `engtrace repin --replace mount@1=mount@2 carrier@1 cover@1 fit@1 --dry-run`. Inspect `unchanged_consumers` for work that will keep its old inputs. Remove `--dry-run` from the command with explicit consumers to append drafts. Inspect `drafts[].copied` for retained reasons and predecessor links. Revise any explanation that no longer applies.

An ID starts with a lowercase ASCII letter. Use up to 63 lowercase letters, digits, hyphens or underscores. Links require exact pins such as `carrier@1`. A bare ID in an ordinary read means the latest revision, which may be a draft. Under `--config` it means the unique selected revision. `show` returns a saved record. `history` returns all revisions. `diff` compares two pins of one ID.

Use `engtrace diff trial@1 trial@2` to see the changed fields of a repeated test. Each change has a `before` and an `after` value. Keys such as `execution:argv` and `execution:stdout_sha256` identify changes to the command and its output. The `source:` prefix identifies a file hash. The comparison follows the effective value when you move a field into a generator.

Compare configurations with `engtrace diff kit@1 kit@2` or `engtrace diff bench field`. Read `selection.before` for pins that left the selection and `selection.after` for pins that entered it. Shared inputs stay out of both lists. A stale test can keep an earlier input in the selection. Inspect the variants and their bills separately. This query uses the current register. Use `verify NAME` for the pins frozen at release.

For drafts that did not change during review, use `approve PIN... --reviewed-by NAME`. Give only the exact revisions you reviewed. Preview the review and its input digests with `--dry-run`. Both commands also show `prompts` for those pins and `next` for the working check. Check the actual selection for questions about combined coverage. The CLI writes one file in `.engtrace/reviews/` for the whole set. The file excludes the display fields `prompts` and `next`. Commit that file. No consumer needs a new revision. Repeat a process with `run` if its inputs changed.

`show` and `history` report the effective `state` and `reviewer`. If a separate review exists, `approvals` maps its digest to the reviewer's name. A merge can bring more than one review of the same draft. The record's `digest` still identifies the original file. Changing the content under the same pin invalidates the review.

## Follow an engineering need

For a [critical quantitative limit or a shared budget](reasoning.md#require-stronger-checks), set `critical` or `joint` on the requirement. Inspect the result's `targets` and `credited_for` in `review`. Use the same records to challenge the reason for the requirement.

| Kind | What belongs here |
| --- | --- |
| `need` | The system outcome and its source. |
| `function`, `quality`, `constraint` | A behavior, a measurable quality or a mandatory limit. Link its cause with `uses`. |
| `preference`, `assumption` | A tradeoff or a premise to revisit. Neither alone justifies an implementation. |
| `proposal` | A versioned option. Give a `goal` and state when to `reopen` the choice if useful. |
| `decision` | The `options`, one exact `choice`, the `reason` and the reviewer's `assessment`. |
| `challenge` | An [independent question](reasoning.md#leave-an-objection-for-the-next-reviewer) on an exact `target`. An `answer` requires all results in `support` unless `support_mode` is `any`. |
| `configuration` | Design `roots` and any selected `decisions`, `compatibility` and `evidence`. Include `variant` when a bill declares variants. |

A subsystem can derive a constraint from a proposal, interface or calculation. Give it its own `origin`. Continue through `uses` to the system need. Each selected need, function, quality and constraint requires a `criterion`, `conditions`, `origin` and `verification` method. List unresolved questions in `open` as an array of strings. Resolve them before release.

An explicit title clarification preserves the same acceptance check. A test or a derived requirement can pin the earlier wording or the corrected wording. Passes and failures still apply across that correction. The graph and the release retain the exact pins. A change to the criterion, conditions or source needs a normal revision.

A proposal stays an option after review. The design must use the chosen proposal. The configuration must name the decision. Rejected options may remain drafts. Answer `without`, `existing` and `simpler` in the selected decision's `assessment`. For a requirement, add these answers when they affect the design.

Each reviewed `need` applies across the project. Each reviewed derived requirement applies to selections that use its parent work. Implement it or give the configuration a reason to exclude it, such as `"exclude":{"outdoor@2":"This indoor variant stays in a dry enclosure"}`. A new revision reopens that question. Use separate registers for independent products. Keep exploratory needs in draft until review.

## Bind the controlling source

Use `sources` for native files and generators. Use `outputs` for controlled products of those generators. Use `read` to import fields directly into the record. Name each file once per record. Keep the externally owned fields out of the editable JSON.

```json
{
  "id":"mount","kind":"interface","title":"Locate two opposed posts",
  "uses":["seat@1"],"read":{"path":"mechanical/interface.json"},
  "verification":"calculation"
}
```

The [interface source](../examples/reader/mechanical/interface.json) supplies the datum, envelope and a `parameters` map. Each entry has a numeric `value`, a `unit` and an optional absolute `tolerance`. A JSON pointer such as `"pointer":"/interfaces/mount"` can select a nonempty object inside a shared file. A change elsewhere in the file appears in `other_edits` and leaves the selected object current. A change to a regular `sources` or `outputs` file affects all records bound to its bytes.

For JSON, omitting `format` selects `json`. Omitting `pointer` selects the root, as does `"pointer":""`. A renumbered design keeps the same binding when the file path, pointer and selected object stay the same. Different pointers can represent different roles even if the values match.

The `mechanical` records for the carrier and cover pin the same interface. Record the shared limits there once. Add a local `goal` or `constraints` only when a part has a separate objective or restriction. The assembly uses both designs. An ordinary radius that has no separate requirement can stay in the model. Pin firmware and headers in `software`. Pin their test driver in `test`. See the [C workflow](first-project.md).

Check all sides of a shared interface together. This rule also applies to a pin map shared by a schematic and firmware. Pin the interface in the test's `uses`. Include each implementation in the same result's `subjects`. Inspect `fit_subjects` in the matrix for the required revisions.

The check follows local interfaces, calculations, derived requirements, proposals and positions to the first implementations. For example, a pin and a hole can each have a diameter limit derived from the same sliding fit. Separate gauge reports can establish each diameter. The fit needs one result that checks both drawings together.

## Inspect an electronic position

```sh
engtrace kicad electrical/sense_divider.xml
engtrace show circuit@1
engtrace fit circuit:R1 --config kit --nominal 10000 --unit ohm --tolerance 1%
engtrace fit circuit:R1 --config kit --nominal 10000 --unit ohm --tolerance 2% || test "$?" -eq 1
```

A `schematic` uses an exact circuit proposal. Bind its editable sources and import the [KiCad netlist](../examples/kicad/README.md) with `"read":{"format":"kicad","path":"electrical/sense_divider.xml"}`. A generator can instead supply a JSON `components` map keyed by reference. Each component has a string `value` and a `pins` map from pin number to net name. An empty map can describe a mechanical hole. Preserve the reference, field values and pin map even when the purchasing item is shared.

Inspect `export_review` in `save` and `show`, or `export_reviews` in `check` and `review`. The CLI flags a change to a bound `.kicad_sch` with identical XML bytes. It also flags a change to the imported component data with no change to the bound sheets. A change to the export timestamp alone needs no review. These reminders do not establish that the export is current. The [native reader check](../examples/reader/checks/divider.py) invokes KiCad and compares components and nets. Select that type of evidence when the export must match the editable source.

Use the native `Role` field for routine positions. Add a group to `roles` to share the limits of several positions. The two divider resistors inherit distinct functions and manufacturing tolerances from the netlist.

```json
{
  "refs":["R1","R2"],"critical":true,"coupled":true,
  "basis":"ratio@1","unit":"ohm","limits":{"min":9900,"max":10100},
  "conditions":"Unloaded ideal DC model at the two component tolerance limits"
}
```

Use a separate `position` with `ref` and a pinned `function` in `uses` when the position needs independent history. Link that position from the schematic. A critical range needs a pinned `calculation` in `basis`. Bind the calculation source there.

List peer references in `coupled` or set it to `true` on a shared group. Record each link once. If R1 lists R2, `why`, `impact` and `fit` also show the link from R2. The link applies within that schematic revision. For an independent position record, use the schematic reference, such as `circuit:R2`, to see the pin connections and limits for that placement.

Use a numeric absolute tolerance or a percentage string such as `"1%"` if the native `Tolerance` is absent. Limits use inclusive bounds in the stated unit. Omit a side for an unbounded interval. Use `null` for an unresolved bound. `fit` requires the same unit and a numeric nominal in that unit. It checks the full interval. Here 1% fits and 2% fails. Check the coupled calculation, loading, ratings and package separately. A range check cannot authorize a substitute.

For scaled native values, give the limits in base units. The reader accepts `4k7`, `0R1` and `10kΩ` with `ohm`, or `100nF` and `4µ7` with `F`. It keeps the original text. Use separate fields for value and tolerance. The range check rejects combined text such as `10k 1%`. It does not convert arbitrary unit expressions.

## Keep a physical board revision

A `pcb` uses exactly one schematic pin. It has its own `goal`, `constraints` and native file links. A new reviewed schematic makes the old reference suspect. If the board still works, preserve the board record. For example, after a reviewed annotation change from `circuit@1` to `circuit@2`, a reviewer could record this claim.

```json
{
  "id":"reuse","kind":"compatibility","title":"Keep the first board",
  "board":"board@1","previous":"circuit@1","replacement":"circuit@2",
  "reason":"The connector note changed. The nets, pin numbers and footprints match.",
  "conditions":"First board with the original connector"
}
```

Update the BOM placements to `circuit@2`. Save a draft configuration with `"compatibility":["reuse@1"]` and the revised roots. Use that configuration in `run --config`. Name both `--subject board@1` and `--subject circuit@2` in the same applicable check. Review the new evidence and pin it in the final selection. The old board, the earlier release and the stock count keep their original identities.

Read `component_changes` beside each compatibility decision in `review`. It lists added and removed references and the fields that changed on retained references. Use `show` on both schematic pins for the exact values. A `null` comparison means that an inventory was unavailable. Equal inventories cannot establish that the board fits or that either export is current.

## Record evidence

A `test` pins the obligations it checks in `uses`. Give the `method`, `conditions` and `mode`. The mode must match each claimed verification. Use `run` for `native`, `calculation` and `simulation`. Inspect the program first. The record stores command arguments, tool description, input and output hashes and exit status.

An empty `passes` list in `matrix` has a `rejected` list. Inspect each candidate's test pin and first reason. An empty list means no selected test names that requirement ID. For `needs-review`, run `check --config CONFIG`. Look for `conflicting-evidence` and the `causes` of `stale` results. Each cause names a pin and a finding code.

For each requirement, include the tested schematic, board, mechanical design, software or assembly in `subjects`. An assembly can use its own native files or those of its members. An interface or calculation can support the result. If the result names no implementation of that requirement, the matrix reports `no-implementation`. Check the actual design before you record a new result.

When two implementations share a requirement, check both. A display can use a sensor's calibration without testing the sensor. A row can list passing results and still have `missing_subjects`. Use separate results, a combined test, or a test of their common assembly.

An assembly check includes its direct design members and their members. A board check includes its selected schematic. Other dependencies explain why a check applies. They do not transfer credit between devices.

Use `review CONFIG` to compare each result's `subjects` with `subject_designs`. The latter lists the selected designs within the scope of the test. Use `matrix CONFIG` to see whether the result counts for each requirement.

For a purchased assembly with no drawing or source files, pin the selected bill in the test. For example, `list@1` uses `lead@1`. The inspection has `"uses":["route@1","list@1"]` and the result has `"subjects":["lead@1"]`. Check the lead against that list. If the test covers the whole unit, it can instead pin a selected parent bill whose installed lines include that exact list. A new list revision requires a new inspection.

A failed inspection can follow a purchased assembly to a new ID on the next revision of the same bill. This applies when the test pinned the bill and the new assembly still depends on a tested target. A matching SKU on a separate bill does not establish a link. Preserve IDs where possible. If you change both the assembly and bill IDs, review the old results explicitly.

For a shared interface, check the requirement on at least one implementation. Checking the pin map alone cannot establish temperature accuracy. After a sensor passes the accuracy test, a joint pin-map check covers the link to firmware that only selects the ADC channel. If the firmware also implements the transfer function directly, check that behavior too.

Each derived requirement has its own acceptance check. For example, a wiring inspection on the assembly and a voltage calculation on its board can cover different obligations. If the assembly also implements the voltage requirement, pin that requirement on the assembly. It will need its own coverage. A shared fit still requires a joint check across derived limits.

A title clarification keeps one joint limit. If some contributors still use the original pin, the matrix keeps both rows. Each row lists all contributors in `fit_subjects`. Check them together.

A pass can be current but unusable for release. A draft or an open limit anywhere in its inputs prevents credit in a configuration. The working check permits drafts and open questions. Keep an unresolved design limit on the record that owns it. Put a pending commercial decision on the part or bill if it has no effect on a fit test. Approve an unchanged draft without repeating its test. Repeat the test if its inputs change.

The runner treats existing project files named as separate command arguments as inputs. It records any missing bindings on the evidence. A program that receives a JSON file can read all of it. Any change to that file makes the run stale even when the object selected by the design stays current. The runner recognizes an absolute path through an alias for the project directory. Prefer project-relative arguments so the recorded command works in another clone and contains no local directory names.

Use fresh output paths. List imported modules, files opened inside the program, configuration files and other indirect inputs on the test or subjects. The runner cannot discover them from shell text, flags such as `--input=file`, the environment or an external tool installation.

For a short report, use `--capture-stdout` before `--`. The observation includes up to 4,096 bytes of standard output as text. It marks truncated output. Check that the output is safe to commit. Standard error stays out of the text. Keep detailed reports as linked sources.

For `measurement` or `inspection`, use `save` to record `evidence`. Give the test pin, the exact `subjects`, the observed result in `observed`, `conditions` and an `outcome` of `pass`, `fail` or `inconclusive`. Link the report in `sources` and add `uncertainty` where relevant. Check the conditions and the report against the criterion during review. A passing trace check cannot establish what happened on the bench.

A non-passing test of selected work can contradict a pass from another method. For example, a bench failure on the assembly blocks a calculation on the board for the same requirement. Reissuing the assembly leaves the failure open. A trial of a later draft does not disqualify an earlier selection.

Keep the ID when you revise a requirement or interface. If an earlier target is absent, look for `removed-target` on the related designs. Check the surviving members if you split a unit. Follow `next` to the earlier result. Compare `previous_targets` with the current limits. If the latest reviewed revision of the result is a pass, `later_pass` identifies it for inspection. Check which targets it actually covers.

For example, individual mass checks cannot settle a failed check of a joint limit. A repeat on another target in the same test can pass while the mass limit still needs review. Explain why the old limit no longer applies or restore it and repeat the check. The question is advisory. A new ID alone cannot establish that two limits mean the same thing. A release keeps the earlier references in `previous_trials`.

If you replace one subject of a joint test, the failure still applies to the remaining subjects and targets. This includes a test on drafts. Read `subjects`, `targets` and `test` in the `conflicting-evidence` finding. Compare `observed_subjects` with the current subjects when a tested pin changed.

If you split an assembly, the check follows its members that implement the tested requirement. For example, a closure test fails on a case. You move the cover out of a subassembly but keep it in the product. Repeat the test on the revised case and the cover together. An assembly can also own a requirement directly. A new assembly that retains its members and that requirement needs a repeat.

Two assemblies can share a screw. If you repair the case without that screw, an unchanged frame can keep its own result. The check looks for the same frame in use when this case revision first appeared in a reviewed revision of this configuration. Inspect `separate-roles`. If the screw caused the failure, check each affected assembly.

Keep IDs stable across revisions. If you renumber a design of the same kind with identical file paths, hashes and source selection, the gate still detects the failure. The failure follows the new ID through subsequent edits. This applies to test subjects and to designs that a test names directly. For example, a test of `carrier@1` fails. You save the same drawing as `tray@1` and edit it as `tray@2`. A different passing inspection on `tray@2` cannot clear the failure.

The check can follow several renumberings. An edit can come before or after a number change. A draft can connect identical copies if it keeps the `read` settings and all source paths from a reviewed revision of that ID, the failed or questioned pin, or the selected pin. It can add files. For example, reducing the span and adding shop notes in a draft before renumbering a beam leaves the test failure open. Trying another drawing in a draft and returning to the original file does not link the two products.

If you change a design ID, you can name its predecessor. For example, put `"replaces":"cover@1"` on `p-200` and `"replaces":"carrier@1"` on `p-100`. Use an exact pin of the same kind under a different ID. This records which part continued even if the files moved and changed together. The check follows a chain of these links through a draft or a retired number. It does not select the old part or transfer its approval. Use `base` for a new revision of the same ID.

Keep `replaces` through the first review. If you remove it between drafts, the check can lose the connection. A kit can retain the original part alongside a replacement for a later trial. A failure of that trial follows the replacement. Reissuing only the unchanged original under a new number leaves the later trial separate.

Check which revision you name. For example, a reviewed `beam@2` fails a test. A new drawing names `beam@1` as its predecessor and passes a different inspection. The configuration check can miss the failure on `beam@2`. Run `engtrace check` on the working register as well. Inspect the intervening trials. If the drawing continues `beam@2`, name that exact predecessor and repeat the test.

If a failed prototype became a standard model and then a compact model, a kit that includes both models needs a repeat that covers both. An unrelated pass on the compact model cannot close the earlier failure.

An unchanged reissue can keep the earlier selection separate from a later failed draft. Name the reviewed predecessor with `replaces`. Keep the same source bindings and `uses` pins. The check considers each model in the selection. If a changed model names that predecessor, repeat the relevant failed trial on the changed model. A member of a failed prototype can also require a repeat when supplied as a spare. Check all the subjects of a joint trial.

One generator can produce independent parts. If you renumber only the cover, put `"replaces":"cover@1"` on the new drawing and keep the carrier's number. A repeat on the new cover can then address a failed cover inspection. Check `named_replacements` in the `separate-roles` prompt on the carrier. If you renumber both parts, name both predecessors. The check keeps every claim to the old number, including a conflicting bill slot. A reference to a different predecessor alone cannot clear a failure.

If you remove the cover, look for `separate-roles` on the carrier. To infer separate uses, the check looks for both of these facts in the reviewed history of this configuration.

- The carrier was already present when the cover first appeared.
- An earlier revision used both parts with identical files, content and `read` settings. In that revision the carrier was a member of an assembly, a design on the selected bill or a subject of a selected reviewed result.

Listing two root designs as spares alone cannot establish separate uses. Neither can a different service configuration or the later addition of a replacement. But if the stock list includes a test of the replacement, the history can look like two independent parts. A configuration check can then pass despite the earlier failure. Inspect each `separate-roles` question, including those on members of a failed assembly or joint trial. Look at the failed trial and the cited configuration. If the number changed, record `replaces` and repeat the test. Run the working check as well. A release keeps the references in `separate_roles`.

Keep the slot names stable on a cut list. The check compares a `design` with earlier occupants of the same slot in reviewed revisions of that bill for the selected variant. In that slot, either unchanged paths or identical file contents can establish continuity with the same `read` settings. Renaming a slot later keeps the earlier match. A failed cover inspection follows the cover when both parts get new numbers in their respective slots.

These inferences can be wrong. Use `replaces` to disambiguate parts from one generator when there is no bill. If the check still lists both parts, check the original selection, the generated outputs and the slot history. Do not claim that a trial tested an extra part. Keep the original IDs where possible. If the ID and source both change without a matching revision or an explicit link, a renamed design can look independent.

Investigate the discrepancy. Repeat the test against the current subjects and requirements. Keep the test ID and mode. Normally, use the same result ID and the current `base`. Review the new result. A passing draft or a pass on another design cannot clear the failure. If a local command failed, repeat it with `run`. To correct a command or change a directly bound check script, revise the test first and record the reason. Use the new test pin for the repeat.

Commit the failed report before a repeat. You can update the same file with the new result. The old revision keeps the earlier hash and Git retains the earlier bytes. For a separate report file, use a distinct result ID with `retests` and keep the original report with its own record. Changing the path under the same ID can leave the old file without an owner. Preview the change as a one-element array with `save FILE --dry-run`. Check `coverage.newly_uncovered` before moving a record to a different file.

If a repeat does not clear a finding, inspect `rejected_retests`. Each candidate has a pin and the first reason it did not qualify.

| Reason | Next check |
| --- | --- |
| `draft`, `superseded`, `not-passing`, `stale` | Check the current reviewed result and its inputs. |
| `missing-subject`, `outside-design`, `missing-target` | Compare the tested parts and requirements with `subjects` and `targets` in the finding. |
| `test-changed`, `run-required` | Keep the test ID and mode. Repeat an executed test with `run`. |
| `command-changed`, `driver-changed` | Compare the arguments and input hashes with `diff`. Use a reviewed test revision for a different command, even for a path correction after a failed run. This reopens other results that used the earlier procedure. |

Use a distinct result ID for each procedure and variant. If two variants share a failed result, repeat the test separately on each variant. Give each repeat its own ID and link the exact failed result. Pass `--retest bench@1` to `run` or include `"retests":["bench@1"]` in a report. Repeat the flag for multiple failures. Select the reviewed repeat in that configuration's `evidence`. Use the same method to separate procedures that shared a result ID.

The link preserves the earlier digest without making the failed input part of the current design. The same test, subject and target checks still apply. If the unused failure remains a working head, retire it after review. Retirement alone cannot clear a failed trial, including a draft. If two failures affect the same requirement, resolve both before relying on the pass.

The graph shows a `retest` link when the configuration depends on a corrective report outside its evidence list. Read `data.retests` in the configuration check or release for the exact failures and accepted repeats. In `review` and `context`, each accepted repeat lists the failures it addresses in `retests`.

The release includes the report and its inputs. Changing the report invalidates that resolution. Only explicitly selected passes earn credit in the matrix. The [activity log](activity.md) can show a successful rerun before a reviewer accepts it.

## Distinguish the plan, purchase and build

A `part` names a `sku`. An optional price needs a decimal string in `unit_cost`, a three-letter `currency` and an `origin`. Use a range such as `["0.04","0.06"]` for an early estimate. `pack` is the purchasing multiple. Totals keep currencies separate. Check `unpriced` for gaps.

A `bom` uses a design. Each line has a unique `slot` and an `item` pin for a part or another BOM. Give a role for a purchased item or inherit it from `position`. Use `positions` for a group of distinct references. Use `qty` on a parent line for repeated boards. Use a single role and `qty` for four equivalent fasteners. An estimated `qty` such as `[2,4]` must become an exact count before release. List allowed `variants` on the BOM and restrict individual lines with `variants`. Record non-purchased features in `omit` with a position and reason. Native DNP and excluded components need no purchase line.

The `uses` of a bill apply to all its variants. If only the field unit has a fabricated lid, put the lid design in the `uses` of a nested bill. Restrict its parent line to the field variant. Restricting only the purchase line leaves the lid design and its tests in both configurations.

Read `native_omissions` in `review` and `bom`. A `dnp` flag means the source says to leave a position empty. An `exclude_from_bom` flag only removes the item from the bill. Neither flag proves the actual build. The gate rejects a purchase line for either flag. If the role is critical, explain the exclusion in `omit`, for example `{"position":"circuit@1:R2","reason":"The test socket supplies the low side"}`. Review the coupled positions and the applicable calculation. Routine exclusions need no duplicate entry.

An assembly variant can leave a position empty on the same board. Declare `"variants":["bench","field"]` on the bill. Put `"variants":["bench"]` on the line for C1. Add `{"position":"circuit@1:C1","variants":["field"],"reason":"The field harness supplies the filter"}` to `omit`. Check `review CONFIG` for the active `omissions`, including the role and coupled positions. The gate checks the accounting. A reviewer must check whether the test conditions and evidence still apply to this population.

The working check catches a position counted twice in the same bill and variant. This includes a line that conflicts with an omission. Use `check --config CONFIG` to find duplicates across bills and missing positions in the selected assembly. A saved draft or an estimate alone can still contain these errors.

Inspect `data.critical_omissions` even when `check --config CONFIG` passes. For example, the socket might supply a different resistance from the part in the calculation. Check the linked limits and the coupled positions. Revise the design and repeat the check if the conditions change. A documented omission is an advisory. A missing explanation for a critical exclusion blocks the release.

When a configuration includes a BOM, account for each selected PCB and mechanical design. A line such as `{"slot":"cover","item":"lid@1","design":"cover@1"}` links the purchase to the exact drawing and inherits its title. For a fixture supplied separately, use an entry such as `{"design":"base@1","reason":"The bench already includes the base"}` in `omit`. Keep installed parts on the bill even if you have them in stock. Record that stock separately.

Keep unselected items in `alternatives`. They do not enter totals or the released BOM. Use `bom ID --variant NAME` to compare estimates. A bill without declared variants fits any selection. Each nested bill with declared variants must support the selection. Resolve a `variant` finding first, then repeat the check for counts and omissions. A configuration chooses its own variant and one root BOM for hardware with schematics.

The default totals keep exact offers separate. `bom kit --reprice` can use a newer reviewed offer when only `origin`, `currency`, `unit_cost` or `pack` changed. Put the quote reference in `origin`. A change to `reason` can describe an engineering change and requires review. Read `price_basis` for the quote revision. When several revisions use the same offer, the order combines their quantities before subtracting stock and rounding to packs. In that case, `totals[].item` names the shared offer and `design_items` lists the contributing pins. Each installed path keeps its original pin and role.

If `estimated` is true, inspect `unpriced` and the ranges in `totals[].installed` and `totals[].unit_cost`. With `--reprice`, `unpriced` identifies the offer that needs a quote. Check its `origin` for the reason. Subtotals include only known prices, by currency. A design release does not require an order quote. If a budget is a design constraint, record it as one and pin the cost calculation and evidence.

```sh
engtrace save - <<'JSON'
{
  "id":"count","kind":"stock","title":"Case fasteners on hand","origin":"Bin count",
  "items":[{"item":"screw@1","qty":2,"lot":"A"}]
}
JSON
engtrace save - <<'JSON'
{
  "id":"unit-a","kind":"build","title":"First bench unit","serial":"A",
  "configuration":"kit@1","origin":"Partial assembly log",
  "items":[{"path":"case","item":"screw@1","qty":3,"lot":"A"}]
}
JSON
engtrace bom kit@1 --stock count@1 --built unit-a@1
```

The plan installs four screws. Two in stock leave two to buy. The assembly log shows three installed. `built.deviations` shows the short quantity. `built.unrecorded` lists the other paths. `built.extra` identifies paths outside the plan. These observations stay separate from the configured design. A build refers to one configuration revision. `bom --release NAME` verifies and reads the frozen bill without applying current stock or prices.

Both observations in this example are drafts. Inspect `stock_state` and `stock_origin` before using the purchase quantities. Check `built.state` and `built.origin` before relying on the observed quantities.

Use `"qty":0` for a bin you found empty or a planned part you confirmed was missing from a unit. Omit the entry if you did not check. Quantities in the design bill must stay positive.

Without a stock count, `on_hand` is null. When no item in the supplied count matches, `stock_assumed: true` marks a planned balance of zero. An earlier line for the same physical part can also use up the stock. In that case the zero is the remaining balance.
