# Acceptance cases V28 to V35

Each case states what to try and what must happen. Read the
[status definitions](verification.md#status) and [trial conditions](verification.md#fair-test).
Use only authorized, disposable copies. No case authorizes a migration,
purchase, build or release.

For 0.3.0, use the [milestone matrix](roadmap.md#milestones) and [record of runs](verification.md#prerelease). Links to tests below point to the source in this tree. Use the named earlier revision to reproduce a historical test.

<a id="earlier-trial"></a>
## Earlier trial on 31 December 2026

The coordinating agent reported these results for the local working tree at
`83def41`. No raw logs remain. The [published v0.2.0](../../README.md#install) lacks
the T3 integration, serial build records, current bill and order tracking.
The trial changed no live project, stock balance or order. It produced no release.

| Trial | Reported result |
| --- | --- |
| [Patched T3 server](../../integrations/t3/README.md) at `54edf6af83e72fefa86c2977afdd762b9075101c` | 237 tests passed and 14 skipped. The [journey](../../integrations/t3/trial/ETRAJourney.test.ts) used in-memory SQLite for T3 (`SqlitePersistence.layerMemory`), the real bridge, ETRA and a macOS PTY. A scripted provider replaced the model. The trial did not restart T3 or reload a conversation from disk. |
| [Bridge](../../integrations/t3/bridge/README.md#check) | 43 tests passed on macOS. On Linux, 42 passed and one skipped. |
| Service, debug and installed builds | Each build passed 189 tests on macOS (Apple silicon) and 184 on Linux ARM64. The optional [APFS remount test](../../service/tests/native.rs) passed separately on macOS. |
| Simulated batch on a controller project copy, [V32](#v32) | Five simulated boards had 21 positions each. Only board five had two alternate heaters. The agent reported that a backup restore preserved all 105 position records. No physical build took place. |
| Simulated vacuum orders on a machine project copy, [V33](#v33) and [V34](#v34) | Two order lines covered the valve and gauge. Both delivery reports needed confirmation. Neither added free stock or prompted a repeat purchase. Confirming the valve and refunding the gauge reopened only the gauge demand. |

These two simulations used disposable project copies. The service tests
below use separate synthetic examples.

<a id="v28"></a>
## V28. Work in the usual T3 project

**Status.** Partial. Undo is Blocked because T3 rewind is disabled for
managed conversations. [T3-01](requirements.md#t3-01)

Open an existing T3 project with the Mac viewer closed. Resume a conversation
and start another. Try a Git root, a plain root with a nested repository
and a project without Git.
Keep the project name, conversations and familiar editor paths. Ask for a
change without naming a folder or calling an ETRA tool. The first read, edit,
terminal command and preview must use the assigned files. Without a special
prompt, the next agent sees the saved change, constraints, open decisions
and differences from the owner's intent.

Undo one turn in T3. Only that conversation's assigned copy must return
to its previous files. Check that the original and the other writer's edits
stay intact.

With T3 closed, compare proposals, pause work, decide and restore files in
the viewer. Finishing a turn alone must leave intent unchanged. An unmanaged
project must still use its usual folder.

**Evidence.** [`routes real T3 provider and terminal edits through ETRA`](../../integrations/t3/trial/ETRAJourney.test.ts)
checks server routing and the unmanaged control. The [patch test](../../integrations/t3/t3-v0.1.18.patch)
`refuses a generic rewind that could restore the original checkout`
checks refusal only.
[`mac_owner_flow_uses_the_bundled_service`](../../service/tests/mac.rs)
exercises [comparison, decisions and recovery](../../mac/Tests/OwnerFlow.swift) separately.

**0.3.0.** The [managed setup](../../integrations/t3/setup/README.md) creates a separate project.
The [server journey](../../integrations/t3/trial/ETRAJourney.test.ts) checks that the editor
and preview cannot use the original. The [live trial](../../integrations/t3/live/T3.md)
checks that the Codex turn receives a brief and can edit its assigned copy.

The [web client trial](verification.md#prerelease) also exercised pairing and
a first save. Relative media previews with a conversation ID use the writer.
The [dedicated server](../../integrations/t3/README.md#write-limits) refuses
the file editor and draft previews without a reliable writer identity.

**Gap.** No desktop trial joins the owner's existing conversations,
all three layouts, undo and independent review. Managed turns require Codex.

<a id="v29"></a>
## V29. Resume one writer while another works

**Status.** Partial. A provider switch is Blocked because managed turns require
Codex. [T3-02](requirements.md#t3-02) and [T3-03](requirements.md#t3-03)

Start two writers at the same checkpoint. Verify separate copies before
the first tool runs. Edit the same text in both. Change a Git-ignored binary
in one copy. Start a child before the parent finishes. The child gets a
separate copy of the parent's latest files on disk. A child edit must leave
the parent, the other writer and an independent owner edit intact.

Interrupt the parent. Restart the T3 server and reload the conversation
from disk. Retain surviving edits and mark new work as interrupted.
Remove or empty its folder after a save. Resume the same
conversation while the other writer runs. The recovered bytes must match
the last checkpoint. Repeat after changing providers.
A terminal must refuse to replace a lost folder while a turn is still open.
An interruption without edits must leave the previous checkpoint unchanged.

**Evidence.** At `83def41`, the [T3 journey](../../integrations/t3/trial/ETRAJourney.test.ts)
used in-memory SQLite for T3 (`SqlitePersistence.layerMemory`). It checked
overlapping turns, folder recovery and a late write to a moved folder
within one server process. The [bridge](../../integrations/t3/bridge/etra-t3)
has [tests](../../integrations/t3/bridge/test_etra_t3.py) named
`test_child_starts_from_the_latest_parent_files`,
`test_restart_saves_partial_work_and_marks_it`,
`test_lost_folder_returns_the_last_saved_bytes` and
`test_interrupted_turn_without_edits_leaves_the_checkpoint_complete`.

**0.3.0.** The scripted journey now reopens an on-disk database. The
[live Codex test](../../integrations/t3/live/ETRALive.test.ts) closes the server
services, moves the writer, reloads the same conversation and checks the
restored bytes after both turns. See [the recorded result](verification.md#prerelease).

**Gap.** Restarting services inside a test process does not test a desktop
crash, a provider change or a real editor saving to a reused path. A lost
copy cannot return edits never captured.

<a id="v30"></a>
## V30. Stop unsafe writes and report failed saves

**Status.** Partial. Full protected use remains [Blocked](verification.md#v19)
where a worker also has an unrestricted owner shell.
[T3-03](requirements.md#t3-03) and [T3-04](requirements.md#t3-04)

Keep the managed project on the host's independent list. Remove the registry,
restore an older one that omits the project, or replace the writer folder.
Try a turn and a terminal each time. Both must stop before a write. Repeat
with an unverifiable base or revoked permission. No attempt may use an empty
folder, the original or a substitute. Restore the valid binding and verify
that the same writer can resume.

Try a permitted write and an absolute write outside the copy. The actual
provider, terminal, editor, child and other tools must deny unauthorized
changes to another writer, the store or owner decisions. Force capture to
fail through the last retry. The conversation must warn of unsaved work,
identify the last receipt and explain how to resume. A successful save with
exclusions must identify what recovery will omit.

**Evidence.** The [T3 journey](../../integrations/t3/trial/ETRAJourney.test.ts)
checks the stale registry. The [patch tests](../../integrations/t3/t3-v0.1.18.patch)
include `restricts writes by the ETRA terminal to its real writer directory on macOS`,
`limits a managed %s Codex turn at the app-server boundary`,
`warns the conversation when ETRA cannot save a completed turn` and
`shows the ETRA recovery exclusions in the completed turn`.

In the earlier trial the macOS PTY blocked the outside write. The Codex
check inspected only the requested policy. A failed capture produced a
warning and no checkpoint. Loss of all settings or both project records
could return work to the original folder.

**0.3.0.** The [isolation tests](../../integrations/t3/isolation/test_isolation.py)
exercise OS restrictions on managed processes. The [server journey](../../integrations/t3/trial/ETRAJourney.test.ts)
checks loss of settings against a persistent project guard. The
[bridge tests](../../integrations/t3/bridge/test_etra_t3.py) check the last
receipt after a failed save and recovery of surviving work.

**Gap.** External editors, trusted server operations and unrestricted owner
shells remain outside the sandbox. If [every binding record disappears](../../integrations/t3/bridge/README.md#lost-configuration),
the bridge cannot identify a former binding.

<a id="v31"></a>
## V31. Ask one agent to migrate a mixed project

**Status.** Partial. [MIG-01](requirements.md#mig-01) and [MIG-02](requirements.md#mig-02)

Ask one agent, “Move this project to ETRA and keep a way back.” Include
uncommitted edits, nested Git repositories, loose CAD files, firmware and
earlier records. Prepare a read-only inventory. Show the proposed selection,
destination, sensitive exclusions, missing inputs and unknowns. Obtain the
owner's consent to copy that selection to that destination. If the owner
refuses, copy nothing. Otherwise create a separate draft. Keep source links
and earlier approvals as history. Flag conflicts on reimport.

Verify a test restore against the selected source bytes. Only after a match,
ask the owner for a separate decision to transfer authority to ETRA. Test
the case where the owner approves the copy and refuses the transfer. The
original must remain authoritative. Cancellation, a changed inventory or a
failed restore must also stop the switch.

Repeat with explicit owner approval of the transfer. Hand off the verified
checkpoint, open gaps and working location to a fresh agent in the same
project. Make an edit there. Export the new work, detach the copy and
return to the original workflow. Check that the edit survives and the
source and Git index stay unchanged.

**Evidence.** [`inventory_reads_git_and_trace_without_invoking_local_config_or_following_links`](../../service/tests/native.rs)
checks selection, source changes and the Git index.
[`legacy_pin_collisions_and_unknown_readers_remain_visible`](../../service/tests/native.rs)
checks reimport conflicts.
[`test_bind_writes_nothing_inside_the_original`](../../integrations/t3/bridge/test_etra_t3.py)
checks the binding. [`OwnerFlow.main`](../../mac/Tests/OwnerFlow.swift)
checks independent copies and recovery.

**0.3.0.** The [migration tests](../../migration/tests/test_migration.py) exercise
both decisions, refusal after a successful restore, changed files, a failed
restore, reimport conflicts and later edits through rollback. The
[agent instructions](../../migration/AGENT.md) keep both approvals with the owner.

**Gap.** The command tests do not demonstrate the complete one-request
handoff to a fresh agent. Rollback exports only the migration writer.

<a id="v32"></a>
## V32. Identify which serial numbers need review after rework

**Status.** Partial. [MFG-01](requirements.md#mfg-01) and [MFG-02](requirements.md#mfg-02)

Pin five serial numbers to one plan. Confirm the batch with the two alternate
heaters on board five. Inspect each position for the planned and observed
part, source, time and lot if known. Distinguish matches, substitutions,
unidentified parts, empty positions and unobserved positions. Reject a stale
update without changing any position.

Only board five's individual trial and the joint trial become unresolved.
Both name the two affected positions. The other four individual trials keep
their support despite a shared check. A dependency alone cannot mandate a
retest. Refit the planned heaters after the trial. The old result
must stay unresolved. Revise the design and retrieve the earlier batch
unchanged. A price change alone must leave applicable evidence intact.

**Evidence.** [Build comparison](../../service/src/manufacturing/comparison.rs)
and [manufacturing tests](../../service/tests/manufacturing.rs) cover
`bulk_confirmation_preserves_the_plan_and_localizes_the_heater_substitution`,
`partial_history_rejects_conflicts_without_overwriting_other_positions` and
`matching_the_plan_after_the_trial_does_not_restore_evidence`.
The five-board test checks the number of positions on each board and the
details of both heaters. It checks the individual and joint trial results.

On a separate timing example, the local evaluator excludes the supplier
offer from new design pins.
[`offer_changes_affect_the_bill_and_leave_timing_evidence_intact`](../../service/tests/engineering.rs)
shows that changing only the offer price updates the bill and leaves the
trial applicable.

**Legacy limit.** A v0.2.0 design pin that includes the offer still requires
an exact match.
[`a_legacy_design_pin_including_an_offer_requires_an_exact_match`](../../service/tests/engineering.rs)
shows that a price change makes the trial stale and leaves the timing check
unresolved. [Verify and convert legacy pins](../../service/docs/engineering.md#convert-legacy-pins-and-model-bases)
before changing the offer.

**0.3.0.** The five-board test now compares all 105 positions, including
source, time and lot. It checks earlier record versions after rework and
changes the price. The subtotal changes. The checks, trial assessments
and reworked batch stay the same.

**Gap.** The synthetic records cannot prove what was physically fitted or
qualify a substitute.

<a id="v33"></a>
## V33. Check demand across projects before buying

**Status.** Partial. The earlier trial lacked a bill across project stores.
[MFG-03](requirements.md#mfg-03) and [MFG-04](requirements.md#mfg-04)

Combine fitted demand across jobs and projects before rounding to packs.
Keep spares, tools and alternatives separate. Match each dated count by item,
location and unit. Reserve five of six units for one project. Recheck stock
when the other requests two. The request must fail. Use three and release
the balance. Three remain free. For demand of twelve in packs of four, the
current bill shows nine missing and twelve to buy. The saved bill stays at eight.

In the vacuum simulation, start with a count of zero for both items.
Show the physical shortage and both receipt checks. A delivery notice
proves neither receipt nor installation. Credit pending units only to the
matching project and job. A missing order record leaves order coverage unknown.

Test the timing of the count separately. Start with demand for twelve,
a count of zero and eight units on order. Report five delivered after the
count. The bill must still show zero free, twelve missing, eight pending
and four to buy. A notice alone adds no stock.

Repeat with a count at or after the notice. It could already include the
reported units. Keep the pending quantity visible and withhold the purchase
quantity until the owner resolves the overlap. Also withhold it if the
stock count is missing, the project's hold is uncertain or the order's
location or unit conflicts with the bill.

**Evidence.** [`apply_orders`](../../service/src/engineering/bill.rs) checks
the order identity and the time of the count.
[Stock tests](../../service/tests/library.rs) include
`current_bill_reprices_the_exact_workshop_checkpoint_without_changing_either_store`,
`current_bill_requires_matching_stock_and_a_reconciled_count` and
`current_bill_credits_only_this_projects_explicit_job_holds_up_to_demand`.
[Order tests](../../service/tests/orders.rs) include
`an_open_order_prevents_a_second_purchase_until_it_arrives_or_is_refunded`,
`a_recount_never_counts_a_delivery_twice`,
`an_order_covers_only_its_own_job_and_project` and
`a_different_identity_stays_unresolved_and_adds_no_stock`.

**0.3.0.** The [combined bill](../../service/docs/library.md#combined-bill)
accepts demand from several projects. In `a_combined_bill_rounds_once_and_credits_each_project_job_once`,
two jobs need five and three units. With zero in stock, two packs of four
cover both jobs. The test also checks job-specific holds and pending orders.
`a_count_at_the_time_of_a_notice_leaves_the_purchase_open` checks the exact
time boundary. It withholds the purchase quantity.

**Gap.** The stock store cannot authenticate another project's demand.
The owner must check for omitted projects and missing or misassigned orders.

<a id="v34"></a>
## V34. Reconcile a short delivery, a refund and a restored order

**Status.** Partial. [MFG-04](requirements.md#mfg-04)

Start with a counted zero. Log eight ordered units against a job and supplier
line. Report five delivered and confirm only four. Four become available
and four stay pending. Refund the remaining four. Only that demand reopens.
Split a parcel or refund across two shares of one line. Reject excess units.
Retrying a receipt or recounting must never add the same delivery twice.

Correct a wrong job. Keep the order ID, previous values and delivery notice.
The correction must create no refund. Restore an older stock copy. Try a
new reservation before the owner reconciles holders' receipts, recounts the
lot and checks the restored order. Each incomplete step must block the
reservation. Keep uncertain holds committed. Withhold a purchase quantity
for the uncertain order until the owner confirms the line.

**Evidence.** The [order records](../../service/src/library/stock/orders.rs)
have [tests](../../service/tests/orders.rs) named
`an_open_order_prevents_a_second_purchase_until_it_arrives_or_is_refunded`,
`a_repeated_record_changes_nothing_with_the_same_or_another_request_id`,
`one_parcel_or_refund_counts_once_across_the_shares_of_a_line`,
`a_recount_never_counts_a_delivery_twice`,
`a_wrong_job_blocks_the_purchase_until_it_is_corrected_without_a_refund` and
`a_restored_order_covers_nothing_until_the_owner_confirms_it`.
[`a_restored_authority_promises_nothing_until_every_holder_is_reconciled`](../../service/tests/library.rs)
checks the holds. The tests show that missing holder receipts block a
reservation and that an uncertain order blocks a purchase suggestion.

**0.3.0.** The earlier trial allowed a reservation after a new count while a
restored order was still unchecked. The [reservation code](../../service/src/library/stock.rs)
now blocks the affected lot. `a_restored_order_blocks_new_reservations_of_its_lot_until_it_is_checked`
tests recovery, holder reconciliation, the recount and order confirmation
separately. An unrelated lot remains available.

**Gap.** Recovery depends on the owner supplying missing records and
retiring the old writer. A different source reference can hide a duplicate.

<a id="v35"></a>
## V35. Follow a design from an idea to a board revision

**Status.** Partial. [ENG-09](requirements.md#eng-09) and [ENG-10](requirements.md#eng-10)

Record what the system must do, how well it must work and what limits apply.
Derive the same information for its reset subsystem. Keep the first circuit
idea as a versioned option until a decision selects it. In the next circuit
revision, explain the pull-up resistor's role at the reset input. Give its estimated
range and dependencies on the supply and input. Derive critical limits by
calculation. Keep the assumptions and exact inputs.

Compare provisional bills for the idea, schematic and board. Keep estimates
and unknowns visible as parts become definite. Give the PCB revision its own
objective, such as reducing board area. Link it to the exact schematic
revision, part roles and drawings. Change an input limit. Show which
calculations, parts, bill lines and board checks need review. An unrelated
check stays current. Repeat with a mechanical clearance constraint.

Before adoption, ask a fresh agent why the resistor is needed. Give it a
weak justification, an obsolete result and an existing solution to the same
problem. It must question the premise, flag the stale evidence and identify
the overlap before repeating work. An estimate alone cannot establish a
critical limit.

**Evidence.** The Git CLI covers [position roles](../records.md#inspect-an-electronic-position)
in [`native_role_and_repeated_features_share_the_circuit_justification`](../../tests/cases/purpose.rs),
[board revisions](../records.md#keep-a-physical-board-revision) in
[`explicit_compatibility_only_changes_one_edge_for_one_configuration`](../../tests/cases/electronics.rs)
and bill estimates in [`estimate_has_ranges_and_separate_currencies`](../../tests/cases/bom.rs).
[`review_asks_about_removal_existing_work_and_a_simpler_option`](../../tests/cases/purpose.rs)
checks the review questions. The service separately checks calculations in
[`incompatible_scope_duplicate_terms_and_circular_justification_cannot_support_a_sum`](../../service/tests/engineering.rs)
and assignments in [`claims_reject_duplicates_but_route_alternatives_and_reviews`](../../service/tests/agents.rs).

**0.3.0.** The [reset calculation](../../qualification/native/test_native.py)
binds a solver estimate into a check. A changed leakage input makes the
old estimate stale. This covers one calculation in the proposed sequence.

**Gap.** The CLI and service keep separate records. No trial follows the
whole design through successive bills or repeats it for CAD. Detecting a
repeated assignment does not show that a fresh agent can question a weak
argument or recognize equivalent work described in other words.
