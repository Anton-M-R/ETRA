# Is the requirement necessary?

A team specifies alloy Q for a camera bridge because the camera must stay in focus. An inspector confirms the material stamp and the seating. All the named parts pass the inspection. Can the bridge keep the image in focus?

The inspection cannot answer that question. A recorded pass can satisfy the selected verification method even if the team chose the wrong method. Check the argument before approving a requirement, selecting a proposal or releasing an expensive change.

## Read the argument

- Start from `engtrace context KEY --config CONFIG@REV`. A decision follows the selected proposal to the implementations and checks. A part leads to its placements and their purposes. Follow `inputs`, `next` and the controlling files. The briefing shows only relevant links. Check `omitted` and use `why` for the full input graph.
- Compare the need, its origin and the failure to prevent. Which source imposes the material? A preference for available stock can be a good reason to choose a design. It does not impose a material on every design.
- Find the acceptable displacement during exposure and its share of the focus budget. Check the span, supports, load, orientation, temperature and uncertainty. Record unknowns instead of choosing convenient numbers. Compare an existing channel with the proposed bridge. A change to both shape and material cannot isolate the effect of the material.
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
| `circular-basis` | A requirement depends on an earlier revision of itself through other work. Look for an independent basis. |
| `inspection-scope` | One inspection names several obligations. Check what it actually observed for each one. |
| `conditions-differ` | The condition strings differ. Equivalent wording can differ. Identical wording can hide a missing load case. |
| `separate-coverage` | Separate passes name different subjects. None names the full set. Check whether these are independent limits or a common budget. |

These questions do not change the exit status. `necessity_verified` and `physical_verification` stay false. A script that prints success can exit zero. A reason can sound convincing and be wrong. Trace checks cannot determine either fact from a link.
