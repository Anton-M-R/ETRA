# Is the requirement necessary?

A team specifies alloy Q for a camera bridge because the camera must stay in focus. An inspector confirms the material stamp and the seating. All the named parts pass the inspection. Can the bridge keep the image in focus?

The inspection cannot answer that question. A recorded pass can satisfy the selected verification method even if the team chose the wrong method. Check the argument before approving a requirement, selecting a proposal or releasing an expensive change.

## Read the argument

- Start from `engtrace context KEY --config CONFIG@REV`. A decision follows the selected proposal to the implementations and checks. A part leads to its placements and their purposes. Follow `inputs`, `next` and the controlling files. The briefing shows only relevant links. Check `omitted` and use `why` for the full input graph.
- Compare the need, its origin and the failure to prevent. Which source imposes the material? A preference for available stock can be a good reason to choose a design. It does not impose a material on every design.
- Find the acceptable displacement during exposure and its share of the focus budget. Check the span, supports, load, orientation, temperature and uncertainty. Record unknowns instead of choosing convenient numbers. A calculation for ideal supports gives one case. Justify the load and boundary conditions before treating its result as an upper bound. Compare an existing channel with the proposed bridge. A change to both shape and material cannot isolate the effect of the material.
- Compare each test's `targets` and `subject_designs` with `credited_for`. Check the procedure, its `test_conditions` and the result's `conditions` against the actual claim. Read the script or inspection report. Check whether a false result would make the command fail.
- Add `--evidence-details` to `context`, `review` or `report` to inspect observations, uncertainties, reviewer names and recorded commands where available. This can expose private data. The briefing includes prior trials in `outside.revisions`. A trial outside the selection cannot supply credit.
- Read `outside.current_drafts`. New questions on another draft of a selected ID appear in `pending_questions` on `review` and `check --config`. They do not replace the reviewed input. A selected record with `open` questions blocks release.

## Use judgment in proportion to the change

Answer the three `questions` for a consequential choice. What fails if the requirement or element goes away? Does existing work suffice? Can a simpler solution remove the need? Keep the answers with the requirement or decision in `assessment`. Explain which observation would reverse the decision in `reopen` on the decision or proposal. Let equivalent routine positions share a reason. Keep their distinct roles and limits.

`prompts` identify facts to examine. Each prompt names a pin and gives the next command as arguments to `engtrace`.

| Signal | Reason to look |
| --- | --- |
| `constraint-origin`, `quality-basis` | No bound source or direct link to a control or calculation supplies the basis. Check the external mandate or quantitative basis. |
| `single-option`, `reopen` | There is only one recorded option or no stated reason to revisit the choice. |
| `circular-basis` | A claim depends on an earlier revision of itself through other work. Look for an independent basis. |
| `question-removed` | An `open` question disappeared without a new `reason`. Inspect the diff. |
| `weaker-check` | The change drops `critical` or `joint`. Compare the old and new limits and verification scope. |
| `joint-scope` | A combined limit has fewer than two linked contributors and no direct assembly implementation. Check the allocation. |
| `inspection-scope` | One inspection names several obligations. Check what it actually observed for each one. |
| `conditions-differ` | The condition strings differ. Equivalent wording can differ. Identical wording can hide a missing load case. |
| `separate-coverage` | Separate passes name different subjects. None names the full set. Check whether these are independent limits or a common budget. |
| `separate-roles` | Check whether the failed trial on the removed design matters here. Inspect `together_in`, `other_subject`, `failure` and any `named_replacements`. For a number change, record `replaces` and repeat the test. |

When you approve a configuration, `prior-failures` lists earlier trials without a matching reviewed repeat. Run `approve PIN --reviewed-by NAME --dry-run` to preview the questions. Use `check --config PIN` for the full check, including the freshness of repeat reports. A single configuration approval gives that command in `next`.

The checks for removed questions and weaker checks compare the change with the previous review and the intervening drafts, including withdrawn drafts. A title clarification does not hide a change. Explain the resolution in the revision that removes the question. A reason added to a later draft does not hide a missing explanation. A reviewer still needs to check whether the reason actually answers the question.

These questions do not change the exit status. `necessity_verified` and `physical_verification` stay false. A script that prints success can exit zero. A reason can sound convincing and be wrong. Trace checks cannot determine either fact from a link. A single inspection claim can also use the wrong method without any prompt. Read the underlying observations.

## Require stronger checks

`need`, `function`, `quality` and `constraint` take two independent flags. Choose them when defining the claim. Inspect `schema quality` for the fields and `when_selected` for the conditional rules. A draft can leave the details open.

- Set `critical: true` for a consequential quantitative limit. At selection, supply all three `assessment` answers and a `reopen` condition. Give the numeric `parameters` with units and bind the basis through `sources`, `read` or a calculation in `uses`. A directly linked `interface` can supply the values and the basis. Point `read` at a JSON object such as `{"parameters":{"load":{"value":15,"unit":"N"}}}`. Keep the numbers with their owner. State the comparison and operating conditions in the criterion and conditions. Check that the bound data actually supports the limit.
- Set `joint: true` when a limit applies to a combination. With multiple implementations, the matrix lists `fit_subjects`. A single passing result must name all those subjects and address the exact requirement. This follows the branches through derived requirements. A shared `interface` already requires a joint fit. For independent per-item limits, separate results can suffice.

For example, one branch raises the mass of an arm to 52 g. Another raises the mass of the base to 55 g. Each change passes with the original partner. The combined unit exceeds a 100 g limit. Set `joint` on the common requirement. Bind the limit, both part revisions and the actual check. Repeat the check on the merged inputs. The gate can reject separate results and stale inputs. Only the procedure or reviewer can determine whether the mass meets the limit.

The flags apply to the selected record. Review any change that removes one. The tool cannot infer an engineering consequence from cost, a name or the number of consumers.

## Leave an objection for the next reviewer

Use `open` for an unknown on the draft you own. Record the resolution in `reason` when you revise it. For a consequential objection to another claim, save one `challenge` against its exact pin. This preserves the original review and all the dependent work. Several reviewers can use distinct IDs. One question can cover a common cause across many parts.

Try this in a fresh copy of the [reader example](../README.md#try-a-complete-project). It adds one draft.

```sh
engtrace save - <<'JSON'
{
  "id":"offset-review","kind":"challenge","target":"mount@1",
  "title":"Does the fit check cover the worst alignment error?",
  "reason":"The post and cover can each move within their tolerances."
}
JSON
engtrace find alignment --config kit@1
engtrace context offset-review --config kit@1 --evidence-details
engtrace history offset-review
```

1. A proposed challenge appears in `challenges` in the working check, applicable configuration checks, `review` and relevant briefings. `find` gives `target` and `challenge_in`. A draft cannot block the release. Withdraw a mistaken draft with `retire` and a reason.
2. A reviewer who accepts the objection approves that exact revision. For example, `engtrace approve offset-review@1 --reviewed-by NAME`. Only use actual review authority. An open reviewed challenge holds every new release that selects the target ID at or after the questioned revision. This also covers earlier equivalent pins kept after a reviewed title clarification or a new reviewed quote for the same part. A design that explicitly replaces the disputed design inherits the question.
3. Use `edit` to propose the answer. Preserve `base`, `title` and the target ID. Advance `target` to the exact revision under review if needed. Add `answer` with the reasoning and `support` with one or more exact evidence pins. Save and inspect the draft. It cannot displace the last reviewed revision.
4. Preview the answer with `approve PIN --reviewed-by NAME --dry-run`. Follow the `answer-scope` prompt. For each selection under `challenge_in`, run `check --config CONFIG@REV`. Read `causes` on the proposed answer. Each cause includes an explanation and a command in `next`. Each supporting result must be a selected, current, reviewed pass. Check what it covers as described below.
5. After review, a supported answer closes the objection for that selection. Commit the record and review with the associated changes. The release includes the answer digest and exact support. `verify` reconstructs the original release, including a release that predates the objection.

### Check the support

- For a requirement or interface with a matrix row, the result must have credit on that row. An objection to a test needs a credited result of that test.
- For a part or bill, pin that exact purchase or bill in the test's `uses`. A direct check can answer a purchasing question without a matrix row. The inspection gives no credit to a functional claim. A credited result can also cover a part when the test pins a bill with a line that names both the part and the tested `design`. For a position on a board or an item in a nested bill, pin the part directly.
- For a design, check which implementation the result covers. Name the design in `subjects` if the test reaches its requirement through a derived limit. A whole-panel result can cover the lamp when it checks the lamp's own requirement. A shared parent need alone cannot identify the lamp.
- For integration of a board or assembly, pin the exact design in the test's `uses` and name it in the result. In the reader example, `ratio-run@1` names the board and checks the schematic's ideal ratio. That calculation alone cannot answer a question about the resistance of the routed tracks. Include the layout in the calculation and repeat it for the board. A board with a requirement of its own can use a credited check of that requirement directly.
- Other claims must be inputs of the same tested implementation as the credited requirement. A decision follows its chosen proposal. Seating a panel in a cabinet cannot answer a question about glare at a lamp inside the panel. This rule checks the links. Read the actual result to see whether it answers the question.

Keep `support_mode` at the default `all` when the answer requires several results together. If two configurations have separate inspections and **either inspection alone suffices**, use `"support_mode":"any","support":["travel-run@1","service-run@1"]`. At least one exact result must apply here. Check `applied_support` in each configuration before accepting the answer. A release records only the results that applied to it. The answer digest binds the complete list.

An explicit `replaces` link carries the objection through a change of number. Keep the original question and target ID. For example, if `p-100@1` replaces `carrier@1`, the wall thickness question on the carrier stays open. A passing flatness inspection cannot close it by itself. Review the load case and support the answer with a credited result that names `p-100@1` in `subjects`. Check that the actual observation answers the question. If a kit includes both designs, inspect the row for each `selected` pin. The release identifies the results for each design in `support_by_subject`.

For a kit with separate checks on each model, list all required results and keep `all`. Each result must have credit. A result for one model can support that model alone. Every model needs applicable support. Use `any` only if a single applicable result per model is sufficient.

The answer reopens if the target changes materially or the required support loses credit, disappears from the selection or no longer applies. Replacing a recorded result needs a fresh review even if the new result passes. To reopen it yourself, remove `answer`, `support` and any `support_mode` and give a new `reason`. The unscoped working check labels answers `unassessed` because it has no selection.

Use `engtrace schema challenge` for the allowed targets. To dispute a result, target the claim or the test and describe the result in `reason`. A rejected measurement still belongs in the evidence history. Do not use a challenge as a substitute for recording a failed run.

A challenge on an unselected proposal or alternative part appears as `outside-selection`. `option` and `via` give the alternative and the decision or bill that mentions it. The question stays visible without granting credit or blocking the chosen design. To question why the team rejected the alternative, challenge the decision itself. When a selection adopts an option, open reviewed challenges on it apply normally.

If a target leaves a configuration, look for `previous-selection` on `review`, `check --config` and `work --config`. The tool compares with the preceding reviewed revision of that configuration when its graph is readable, even after retirement. It shows reviewed questions about removed targets at that transition. The approval preview shows `prior-questions` at removal and when a new replacement pin enters the selection. Use `next` to inspect the earlier selection. An answer on the earlier record has no credit here. The display does not establish whether the earlier answer passed review in that configuration.

A reviewed question can appear as `previous-design` even in the first configuration. This happens when a failed or inconclusive trial links a new number to an earlier design without an explicit predecessor. Check the question even if a repeat passed. Follow `next` to its history. In `find`, `predecessor_in` lists the configurations with this inferred link. It gives no approval to the earlier design.

For example, a case fails a closure test. The next revision of its cover raises a question about weight. If you renumber that revision and repeat the closure test, the weight question can follow the cover. The closure test cannot answer it.

Check `possible_replacements` and the briefing on each candidate. The tool uses the [same renumbering rules as failed trials](records.md#record-evidence). It compares design sources and checks for separate roles and continuing bill slots. For a purchase it looks for the same slot in the same bill ID. A release lists these links in `previous_questions`. They keep the earlier review accessible even after an answer on the original ID. No dismissal or new answer is required to keep this history.

Different roles can share a file or slot. An inferred link cannot transfer an objection or an approval to a different ID. A new ID does not establish that the issue went away. Keep the same ID for revisions of the same claim. If a replacement still has the problem, challenge it before release. If the ID and the binding both change, or the team starts a new configuration ID, use `find` without a configuration and inspect `history`.
