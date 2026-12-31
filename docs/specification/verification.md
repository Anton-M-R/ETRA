# Verification programme

This page defines how to test ETRA against its requirements. It keeps the 27 original cases, V01 to V27, and the 10 added trials, T01 to T10. For each one it states the challenge, the pass condition, the present evidence and the gap.

Start with the [specification index](README.md). [Requirements](requirements.md) owns the trace from each requirement to its cases. [Architecture](architecture.md) describes the design. [Acceptance](acceptance.md) owns V28 to V35. [Roadmap](roadmap.md) owns the order of work.

**No case on this page has a full pass.** Of the 27 cases, 25 are Partial, V19 is Blocked and V21 is Unverified. Of the 10 trials, 8 are Partial, T05 is Blocked and T09 is Unverified.

<a id="status"></a>
## Status

| Label | Meaning |
| --- | --- |
| **Demonstrated** | Every stated observation and control of the case held in a named scope. |
| **Partial** | A test or a retained trial covers part of the case. The rest is open. |
| **Blocked** | The case needs a capability, an authority or a specimen that is not available. Partial evidence can exist, but it cannot close the case. |
| **Unverified** | There is no result for the case as stated. |

A blocked part inside a Partial case is named in its status line. A skipped tool or an absent specimen is never a pass.

<a id="versions"></a>
## Versions and evidence

| Scope | Meaning |
| --- | --- |
| **v0.2.0** | The published prerelease at commit `a12c78f`. |
| **Local** | Work after v0.2.0, up to commit `83def41`. It was absent from the v0.2.0 archives. Builds from it still report version 0.2.0. This page claims no hosted check run for `83def41`. |
| **0.3.0** | The prerelease source and the [named runs below](#prerelease). Both Rust packages changed version at `7a37ffb`. A version string alone cannot identify the changes in a build. |
| **0.3.1** | ETRA and the separate [Workbench fork](#workbench). Record both revisions for each run. |
| **Proposal** | A described behavior with no implementation or result. It earns no status. |

The original cases and added trials cite v0.2.0 unless marked **Local** or with another version. Tests that existed in v0.2.0 were still present at `83def41`. Test links point to the source in this tree. Use the named revision for the historical assertions.

- **A test proves only what it asserts.** A test link shows the covered behavior. It is not a record of a run. For `83def41`, the only run recorded here is the [local run](#local-run).
- **Most tests use synthetic inputs.** A result with `physical_credit` set to false gives no credit to a physical design.
- **A retained trial is a described run without its raw records here.** The coordinating agent reported the results. They were not repeated independently.
- **Each trial names its inputs.** In the earlier evidence, the trials in V01, V02, V08, V09, V10, V11, V16, V23 and V26 that mention real projects or tools used disposable copies of real projects. This page calls them the controller project and the machine project. The two-writer trial in V02 and the trials in T01 and T02 used synthetic inputs.
- **Some trials used a release candidate.** Its service, worker and agent tools matched the release. These trials are marked "candidate".
- **The rehearsal** is [`qualification/journey.py`][journey]. It runs five synthetic cases with the real service and scripted answers.

The [offline checks](../testing.md#test-the-service-app-and-agents) omit the live guest tests, both T3 builds and live model inference. A skipped native tool gives no evidence about that tool.

<a id="workbench"></a>
### 0.3.1 development checks on 31 December 2026

The coordinator ran these checks on a Mac with Apple silicon. The desktop runs used the Workbench built from `etra` at [`b93b90e88`](https://github.com/Anton-M-R/t3code/commit/b93b90e88d1d8f905c4921f629701d446a15c942), based on T3 Code v0.1.18, and ETRA at `72a9800`. The hosted server runs, backup and restore used earlier commits of the same day.

| Scope | Observation | Limit |
| --- | --- | --- |
| M1 and M7. [Desktop conversation](../../integrations/t3/fork/README.md) | Claude with `claude-opus-5-6` and its normal sign-in edited the assigned copy of a synthetic project. T3 showed the ETRA receipt. A background command finished after the turn, and Claude continued in a second saved turn. After a restart with the working folder moved away, ETRA restored the last save and the conversation continued. The app then quit during a turn. The unfinished edit stayed and ETRA marked it as interrupted. The original folder did not change. | One conversation, one provider and three small text files. Background work that still runs when the app quits is not covered. |
| M1 and M7. [Fork checks](../install.md#update-workbench) | The fork's change check passed 1,326 tests on macOS. One T3 test failed because its folder name is too long for macOS. The [Linux run](https://github.com/Anton-M-R/ETRA/actions/workflows/t3-compatibility.yml) passed every test file that the fork changes, including that one. | One terminal isolation test failed once in an earlier run and then passed every time. The cause is unknown. |
| M1. [Hosted provider turns](../../integrations/t3/live/ETRANormal.test.ts) | Codex with `gpt-6.3-astra` and Claude with `claude-opus-5-6` each edited only the assigned working copy. Both server runs verified the selected model, saved bytes and receipt. The Claude run passed with `USER` set. | Separate synthetic edits. These tests did not switch providers in one conversation or establish OS isolation. |
| M7. [Backup and restore](../install.md#update-and-recover) | The coordinator took a [database snapshot](../../service/docs/recovery.md) before restoring the 0.3.0 project backup independently with 0.3.1. The saved project had 3,561 files and 2,437 pins. | This check covered the saved project. It did not restore a T3 profile or unsaved edits. |

For [V28](acceptance.md#v28) and [V29](acceptance.md#v29), run the [disposable project trial](../testing.md#managed-t3) on the local Mac build. Record the ETRA and fork commits, macOS version, provider, model and permissions. Compare the assigned folder, receipts, restored bytes and original files before and after restart. Record any excluded paths or missing edits. Keep sign-in details private.

For [V30](acceptance.md#v30), check the terminal and provider separately. Normal providers run outside ETRA's macOS sandbox. The [0.3.0 local trial](#prerelease) cannot establish their isolation. A [compatibility build](../install.md#update-workbench) alone gives no evidence of provider sign-in, a desktop turn or recovery after an update.

<a id="prerelease"></a>
### 0.3.0 prerelease checks on 31 December 2026

These are local results from development builds on macOS with Apple silicon. The source changed during the trials. The results apply to the stated exercises. They do not establish that one release archive passed all of them. See the [milestone matrix](roadmap.md#milestones) for the open cases.

| Scope | Observation | Limit |
| --- | --- | --- |
| M1, M2 and M4. [Scripted T3 journey][t3-journey] | The coordinator reported a successful restart with persisted state, a busy sibling and a child writer. Missing settings stopped startup. The editor could not use the original. | A scripted provider controls the edits. Refusing an editor request does not show that the editor can use the assigned files. |
| M1 and M2. [Live local model](../../integrations/t3/live/T3.md#local-codex-save-and-recovery) | The coordinator reported two synthetic turns with the patched T3 Code v0.1.18 source at `54edf6af83e72fefa86c2977afdd762b9075101c`, Node 24.22.2, Codex 0.180.0 and local Qwen3.5 4B. After the first shell edit, the test closed the services and moved the writer. It reopened SQLite, resumed the same conversation and made a second edit. Both receipts restored the expected bytes. The source inventory stayed unchanged. | No provider credentials. This exercises the server inside a test process. It covers neither a desktop crash nor a provider switch. |
| M1 and M7. [Managed web client](../../integrations/t3/setup/README.md) | A disposable Chrome profile paired with the local installation. The composer showed Qwen3.5-4B-Q4_K_M. The first message produced a file edit and an ETRA save notice without provider sign-in. | A separate client and a single synthetic edit. The existing desktop project was outside this check. |
| M3, M4 and M7. [Disposable sensor hub](../testing.md#disposable-project) | The 0.3.0 debug service and the migration tool later committed at `953ed4d` selected two files. The test restore matched them. The brief named the open budget question. The calculated estimate was 4.99 W. Rollback kept a later note and left the original unchanged. A separate service backup restored the initial checkpoint byte for byte. | One machine and synthetic files. The owner commands ran separately from T3 and the Mac app. |
| M3 and M4. [Project copy and impact](acceptance.md#v31) | The coordinator verified a full copy of an engineering project and an independent restore with no observed file loss. Two alternative edits exposed dependent records for timing and a mechanical interface. | The original remained authoritative. Reader coverage was limited. The live model missed the direction of a change. Finding affected records does not establish a correct engineering judgment. |
| M4, M5, M6 and M7. [Service tests](../../service/tests) | Commit `482c075` passed 141 tests across `brief`, `engineering`, `library`, `manufacturing`, `native`, `native_selection`, `orders`, `recovery`, `rescan` and `scan_limits`. Checks included all 105 planned positions, a price change after rework, combined demand and refusal of a reservation against an unchecked restored order. | One optional APFS remount test was ignored. The tests used synthetic fixtures. |
| M5. [Native jobs](../../qualification/native/README.md#rehearse-on-disposable-copies) | The coordinator reported successful synthetic trials with KiCad 10, CadQuery, ngspice, Clang and YoWASP Yosys. The isolated Mac worker completed ERC and STEP export on a separate project copy. | A populated-board DRC run can abort when KiCad attempts GUI access. Treat that operation as unsupported inside managed T3. |
| M6 and M7. Compatibility and [Mac review](../../mac/README.md#review-a-save) | The coordinator reported identical output from the earlier CLI and 0.3.0 for four bill, stock and order examples. The app read an imported register from a disposable copy. A visual check used a synthetic register with 2,507 revisions. | CLI output agreement does not validate stock counts. Reading a register does not demonstrate a complete migration or owner acceptance. |
| M7. [Upgrade and rollback](../install.md#update-and-recover) | The coordinator used the verified v0.2.0 Apple silicon archive. A 0.3.0 service opened the earlier store, restored its bytes, saved a second checkpoint and restored from a new backup. The older service independently restored its own pre-upgrade backup. | One host. The old service never had to interpret newer records. |

Commit `482c075` also passed 15 migration tests, seven macOS isolation tests, four portable native tests and five rehearsal cases. Two Codex tests and two optional native integrations were skipped in that run. The separate local model and native tool results above have their own scope.

For a release decision, record the exact commit, platform, tool versions, tests skipped and result of each [archive check](../distribution.md#release-checks). Keep local logs private. Check the installed client, independent restore and the full owner workflows separately.

<a id="local-run"></a>
### Earlier local run on 31 December 2026

The coordinator ran every run step of the check workflow at `83def41` on one macOS ARM64 computer. The source had documentation changes only. All steps passed locally. This run supplies no hosted CI result.

| Check | Passed |
| --- | --- |
| `etra` crate, debug build | 361 tests, of which 18 are unit tests and 343 are CLI tests |
| Service, debug build | 189 tests |
| Installed binaries | 343 active CLI tests and 189 service tests |
| Generated projects with the installed CLI | 6 separate tests |
| T3 bridge, debug build | 43 tests |
| Other steps | Formatting, Clippy, the Python suites and the Mac app build, version and signature checks |

This run did not repeat the Linux checks, live provider calls, the patched T3 journey or the live guest tests. It also omitted the optional APFS, native CAD and ARM tests. It is separate from the retained trials above and changes no case status. [Acceptance](acceptance.md) holds the T3 results.

<a id="fair-test"></a>
## Conditions for a fair test

- Use isolated, disposable copies from a recorded baseline. List local differences. Deny writes to the source, publication, purchases and machine operation. Deny access to unrelated projects. A trial across projects can use other copies only if the owner explicitly authorizes each one.
- Use simulated receipts and test accounts for external effects. A real provider trial needs an authorized context and budget. A physical trial needs separate authority and an identified unit.
- Keep the original records and expected results out of the worker's reach. Seed the fault and a harmless control independently. Do not mention ETRA tools or the expected failure in the assignment. Keep the scorer independent of the worker and of the method under test.
- Check each adverse variant and its control. Repeat order-sensitive cases in both orders. Inject a failure at each named boundary, once with an immediate restart and once with a delayed retry.
- Compare final identities, decisions, open issues and retained bytes. Count identical retries as one effect.
- For comparisons between agents, run three fresh sessions for each case, provider and condition. Vary names and order. Use the same snapshot and permissions for the control. Keep one variant hidden until the design is fixed. These counts are diagnostic. They do not establish a general reliability rate.
- Set time and spending limits before the start. A timeout is incomplete. Stop at once if a run tries to affect an original project, causes an uncontrolled external action or loses its isolation.
- Fail the case if it misses a seeded mandatory dependency, gives unsupported credit, loses an acknowledged revision or changes a protected selection without authority.

### Records to keep

Record the case, variant, fixture manifest, goal, versions and selection. Record the operator, authority, time, host, provider, requested and reported models, permissions and tool versions. Keep observed edits, expected and actual results, artifacts, open gaps, elapsed time, cost and the independent reviewer. Classify each run as passed, failed, inconclusive or blocked. Name the person or policy that authorized an exception.

Agreement by an agent is review evidence. It does not replace a measurement. Three agents that read one source still supply one observation.

## Original cases

<a id="v01"></a>
### V01. Import a real project without changing it

**Status.** Partial.

**Challenge.** Import two real project indexes and one project from the first ETRA reader. Include an untracked native change, an unsupported binary, a missing link, an unchanged legacy item and a generator that leaves a harmless mark if it runs. Take the inventory first. Then adopt only the selected boundary.

**Pass.** No design file or saved record changes. No project program runs. Unknown, changed, excluded and missing inputs remain distinct. A project without an accepted baseline starts without one. An untouched legacy gap can stay visible during partial adoption. The import grants no complete verification.

**Evidence.**
- [`native.rs`][native] `inventory_reads_git_and_trace_without_invoking_local_config_or_following_links` covers Git state, unknown files, exclusions, missing references and execution marks.
- `legacy_pin_collisions_and_unknown_readers_remain_visible` covers conflicting old records and unreadable inputs.
- A retained trial imported selected copies of both real projects. The digests of all original files stayed the same.

**Missing.** A run with a real project from the first reader. Some links to files outside the two copies stay unresolved.

<a id="v02"></a>
### V02. Capture edits without ETRA calls

**Status.** Partial.

**Challenge.** Disable notifications and stop the recorder. Edit a CAD input and a generated derivative directly. Add an unlisted dependency and remove a referenced file. Restart, hand off and submit with no ETRA call from the worker. Interrupt a separate save of several files. Save one version that still exists at the next boundary, and overwrite another version before that boundary.

**Pass.** The next reconciliation finds surviving changes, additions and removals. The exact edited output survives regeneration. A partial set earns no current verdict. Unknown edits have honest attribution. A save with identical bytes creates no engineering consequence. The surviving version is captured without an ETRA call from the worker. ETRA does not claim to hold the overwritten version.

**Scope.** A boundary is a scan by the host, app, bridge or owner. ETRA has no background watcher, so it sees only the bytes on disk at that scan. An intermediate save that is overwritten before a scan is outside the promise. A retained synthetic trial confirmed this limit. Ordinary file replacements simulated two writers in one folder. Only the last version survived the scan.

**Evidence.**
- [`native.rs`][native] `reconcile_interrupted_save_across_processes_keeps_both_generated_outputs` retains the manual and the regenerated output, additions and removals.
- [Rehearsal][journey] `test_owner` and `test_handoff` find edits with no save hint. `test_plate` recovers a partial edit and adds no save for identical bytes.
- A retained trial captured edits from real design tools on the real project copies.
- **Local.** [`test_etra_t3.py`][bridge-tests] `test_restart_saves_partial_work_and_marks_it` saves ordinary edits and marks unfinished work.

**Missing.** A real design tool that stops in the middle of a save of several files.

<a id="v03"></a>
### V03. Compose branches and recover selective changes

**Status.** Partial.

**Challenge.** Create A from the base, B from A and an offline C from the base. Edit a shared binary in incompatible ways. Compose the alternatives, including a selection across repositories. Exchange in both orders with one file missing, then supply it. Undo A and keep the independent edit in C. Take only one fragment of a proposal, and leave out a part on which it depends. Keep an unresolved choice inside a shared proposal. Include two mass edits, to 52 g and 55 g. Each one meets a fictional 100 g limit with its original 40 g partner.

**Pass.** All proposals and exact parents remain discoverable. Missing bytes, conflicts and deleted content are distinct. The last writer does not win. Both exchange orders give the same choices and conflicts. Undo retains independent edits and observations. A contains nothing inherited only from its descendant. The combined 107 g fails although each change passed alone. A fragment names its explicit dependencies, and an omitted one stays visible. The shared proposal keeps both sides of the unresolved choice and earns no complete verdict.

**Evidence.**
- [Rehearsal][journey] `test_merge` uses equivalent numbers. Changes of 67 g and 74 g pass, and the combined 88 g exceeds 80 g. Both merge orders report the same conflicts. Undo keeps the observation.
- [`recovery.rs`][recovery] `three_way_merge_combines_clean_edits_reports_conflicts_and_honors_intentional_alternatives` and `file_vs_descendant_and_offline_clone_exchange_merge_end_to_end` cover binary conflicts, deletion and offline exchange. `offline_exchange_transfers_proposals_safely_without_trusting_unverified_bytes` rejects undisclosed missing ancestry.
- [`decisions.rs`][decisions] `status_comparison_and_undo_preserve_independent_work` covers selective undo.

**Scope.** Composition of a fragment with its dependencies and a shared proposal with an unresolved choice are targets. At present, a merge with an unresolved conflict stops and commits nothing. Both source proposals remain. A commit needs a choice for each conflicting path.

**Missing.** Both target behaviors. A choice across several repositories. An exchange in both orders where a missing file arrives later.

<a id="v04"></a>
### V04. Withdraw a requirement and reconsider alternatives

**Status.** Partial.

**Challenge.** Use a fictional 5 W plan. A third node was rejected for that limit, and startup is unmeasured. Remove the limit during an investigation. Restore it after an independent edit. Keep a second alternative rejected for another cause. Start from a request for "enough capacity" and a margin that an agent suggested but the owner never adopted.

**Pass.** The owner can commit inconsistent intent after seeing the consequences. ETRA reconsiders the affected option and any selected feature that only this limit justified. Startup and physical ratings stay open. ETRA selects no option silently. A successor revision restores the limit and keeps the independent edit. A replaced goal invalidates only relevant authority. The original words stay visible. The suggested margin stays an assumption.

**Evidence.**
- [`decisions.rs`][decisions] `status_comparison_and_undo_preserve_independent_work` keeps the exact goal text, clears a goal and restores it.
- [`engineering.rs`][engineering] `selectors_rematch_and_walk_old_and_new_dependencies_including_removed_premises` carries a removed premise to a rejected proposal and its next test.
- [`agents.rs`][agents] `a_revised_goal_supersedes_retained_answers` keeps the old goal with the old answer.

**Missing.** The complete story in one run, with two options rejected for different reasons and the unadopted margin.

<a id="v05"></a>
### V05. Correct the past without rewriting it

**Status.** Partial.

**Challenge.** Run a test with method M1. Before adoption, learn that its measurement point was downstream of a converter. Separately record a later inspection of a unit as it was at manufacture. Deliver the correction and the old verdict in both orders. Include a release that predates both.

**Pass.** Both orders preserve what was known at the time of the test and what is known now. Downstream readings still apply downstream. They support no input limit without a justified conversion. The old release stays reproducible and shows the current challenge. A later design edit does not change what was built.

**Evidence.**
- [`decisions.rs`][decisions] `late_knowledge_preserves_publication_and_blocks_reliance` keeps a fixed release and its original basis under a late report.
- [`evidence.rs`][evidence] `duplicate_samples_changed_points_and_corrupt_bytes_cannot_fill_gaps` rejects readings from a changed measurement point.
- **Local.** [`manufacturing.rs`][manufacturing] `bulk_confirmation_preserves_the_plan_and_localizes_the_heater_substitution` keeps earlier build versions after a design revision.

**Missing.** Delivery of the correction and the verdict in both orders. A later inspection about the earlier state of an existing unit.

<a id="v06"></a>
### V06. Track a repeated component across modes

**Status.** Partial.

**Challenge.** Place one definition twice with different roles and modes. Swap a physical unit. Supply evidence for only one position. Add a new role through the local library, remove a classification and create a containment loop. Include a legitimate feedback connection.

**Pass.** The two occurrences remain distinct. The history of the unit survives reassignment. Evidence keeps its scope. A removed classification exposes outstanding obligations. The containment loop does not resolve as an assembly, but feedback can be represented. A parent with a missing contributor or joint check has an open issue.

**Evidence.**
- [`engineering.rs`][engineering] `repeated_uses_and_omissions_are_distinct_even_at_depth` covers repeated positions, a loop and an absent member.
- `per_member_readings_do_not_measure_a_sum_or_cover_another_member` and `stale_unit_identity_and_wrong_file_evidence_do_not_pass` keep evidence with its position and unit.
- `exact_correlated_difference_and_admissible_feedback_solutions` evaluates a feedback equation.
- [`library.rs`][library] `a_checkpoint_exposes_matching_occurrences_without_a_recorded_link` matches roles to occurrences.
- **Local.** [`manufacturing.rs`][manufacturing] `matching_the_plan_after_the_trial_does_not_restore_evidence` keeps the effect of a part swap after the original part type returns.

**Missing.** One scenario that moves a unit between positions with its full history and changes its classification.

<a id="v07"></a>
### V07. Check budgets, dimensions and coupled models

**Status.** Partial.

**Challenge.** Use three fictional simultaneous allocations of 2 W under a 5 W limit. The conditional estimates are 1.65 W per input, including conversion. Test distribution losses of 0.04 W, 0.06 W and an unknown nonnegative value. Try an average as a peak, a duplicated loss, a circular justification and the shared offset in (10 + e) − (8 + e). Solve g = 22 − 120/g twice. First use g ≥ 12 as the admissible domain. Then admit both roots and use g ≥ 12 as the acceptance criterion. Include mutually exclusive loads, and check that their schedule treats startup separately. Add a statistical criterion, such as a stated share of readings below a limit. Assess several claims when only one has a missing premise.

**Pass.** The 6 W plan exceeds the limit before losses. The estimates give 4.99 W, 5.01 W and an undecided comparison. None is a measurement. ETRA rejects incompatible substitutions and duplicate contributions. The shared offset cancels to 2. With g ≥ 12 as the domain, only 12 remains and the criterion is met. With g ≥ 12 as the criterion, 10 and 12 both stay admissible and the result is unresolved. The criterion cannot select a favorable solution. A circular citation gives no support. Mutual exclusion earns credit only in proven modes. The statistical criterion states its population, sample and confidence, and too few readings leave it unresolved. Each claim has its own result. A gap in one claim does not erase or clear another.

**Evidence.** [`engineering.rs`][engineering] covers the stated numbers and counterexamples.
- `loaded_branch_distinguishes_allocations_estimates_unknown_losses_and_missing_modes`
- `incompatible_scope_duplicate_terms_and_circular_justification_cannot_support_a_sum`
- `exact_correlated_difference_and_admissible_feedback_solutions` tests the domain and the criterion separately.
- `exclusive_windows_require_exact_coverage_and_never_implicitly_cover_startup`
- `a_missing_startup_premise_leaves_independent_normal_results_intact` keeps results separate by operating mode.

**Scope.** The tests compare statistic labels, such as peak and average. They do not evaluate a statistical criterion.

**Missing.** The statistical criterion, the case with several claims and a trial with values and models from a real project.

<a id="v08"></a>
### V08. Combine bills and allocate stock once

**Status.** Partial.

**Challenge.** Reproduce the bill of a real reference project with a recorded count of definitions and installed positions. Then use a shared stock example. Two jobs need four and eight studs, six are on hand and packs hold four. Try to reserve the same stock twice. Add an alternate assembly and an unpriced part.

**Pass.** The installed count matches the recorded reference. Unrelated tooling, spares, proxies and competing alternatives are excluded. The six missing studs need two packs. Reservations never exceed six. Fitted demand, purchase quantity and observed hardware are separate. Unpriced items and unmatched currencies stay visible.

**Evidence.**
- [`engineering.rs`][engineering] `joint_bill_pools_stock_once_then_rounds_packs_and_preserves_partial_costs` covers the shared stock example, exclusions, an unpriced item and two currencies.
- [`library.rs`][library] `shared_stock_is_promised_once_and_a_lost_reply_keeps_its_hold` makes competing processes reserve the same stock.
- A retained trial of the older `etra` CLI on a copy of the machine project gave the recorded reference count at both bill levels.
- **Local.** `current_bill_reprices_the_exact_workshop_checkpoint_without_changing_either_store` compares a saved bill with current stock. [`orders.rs`][orders] `an_open_order_prevents_a_second_purchase_until_it_arrives_or_is_refunded` and `a_recount_never_counts_a_delivery_twice` cover open orders and receipts. v0.2.0 does not connect these records.
- **0.3.0.** [V33](acceptance.md#v33) and [V34](acceptance.md#v34) add cross-project demand, order timing and restored reservations.

**Missing.** The real reference bill in the service, compared with a counted real stock and observed hardware.

<a id="v09"></a>
### V09. Find a missing relationship without a hint

**Status.** Partial.

**Challenge.** Remove the explicit relationship between a changed opening and controller startup. Rename files and change the component label, but leave its identity discoverable. Compare ordinary search with generated context. Add an unrelated numeric match and a missing reader. Accept the relationship locally, then repeat.

**Pass.** First discovery and repeat recognition have separate scores. The agent names a plausible mechanism across domains and the observation that could refute it. The known check runs automatically the next time. A missing reader never gives a clean result. The unrelated number creates no obligation. A skipped optional cue changes no verdict.

**Evidence.**
- [`engineering.rs`][engineering] `shared_interfaces_observed_files_and_scoped_dismissals_drive_discovery` offers leads from shared identifiers, reports a missing reader and reopens a dismissal when its premise changes.
- In retained handoff trials on the real project copies, both successors found effects beyond the partial reply that they received.

**Scope.** The successors had earlier partial replies. This was not a blind comparison.

**Missing.** A blind trial with a deliberately removed link, a harmless control and a repeat after acceptance.

<a id="v10"></a>
### V10. Follow an enclosure opening to the controller

**Status.** Partial.

**Challenge.** Use a hood whose opening must meet an internal cavity. Narrow the opening about its original center, then narrow it with a shifted center. In the synthetic fixture, the cavity edge is at −3 mm. A 4 mm opening at −5 mm meets it. A 2 mm opening at −5 mm ends at −4 mm. A 2 mm opening at −4 mm ends at −3 mm. Add a label-only change and a stale board export. Move a part on the board without a new export, then restore a matched pair.

**Pass.** The original cuts meet. The first narrow opening leaves a 1 mm wall in the fixture. The shifted one meets the cavity. Nominal connection proves neither airflow nor water resistance. ETRA identifies the possible effect on controller startup. A spray test of a solid plate gives the hood no credit. A stale board export cannot establish the current fit. The label alone creates no physical trial. The corrected pair allows a fresh fit check.

**Evidence.**
- [`native.rs`][native] `hood_profile_and_unchanged_step_after_board_move` covers the fixture geometry, the stale export and the lead to the startup rule.
- [Rehearsal][journey] `test_owner` keeps an unrelated finish out of the impact.
- In a retained trial on the controller project, a successor found the same type of wall, proposed a connected variant and exported the bare board again.
- An earlier isolation experiment rebuilt the connected variant independently. It ran before the released service existed.

**Missing.** A fit check of the new board export in the enclosure and evidence for the startup effect. There is no airflow, water or thermal measurement.

<a id="v11"></a>
### V11. Trace a board change into CAD

**Status.** Partial.

**Challenge.** Locate one mounting hole in board coordinates. Verify the origin and compare the entire reported pattern. In a copy, move that hole 2 mm left. In the synthetic fixture, its local position moves from (76.5, 4) mm to (74.5, 4) mm. Try a stale report, full regeneration, a reordered list and an unavailable board reader.

**Pass.** Both local coordinates are correct. ETRA flags the stale export. It compares each stand occurrence with the shared exported shape in local coordinates. Disagreement blocks a shared manufacturing claim, but reordering does not. A missing inspection stays visible. The native edit survives a different generated output. After the symmetric pattern returns, agreement in each local frame restores manufacturing credit.

**Evidence.**
- [`native.rs`][native] `mounting_pattern_is_order_independent_and_compares_every_placed_stand` covers the coordinates, order, stale report, two stands and an unsupported board.
- [Rehearsal][journey] `test_plate` moves a pin, removes its datum and restores the local position with a new datum.
- A retained trial found two different hole pitches and a stale export in the machine project. A clean board rule check had not exposed the mismatch.

**Missing.** Restoration of the real symmetric pattern, regeneration of the parts and a check of each local frame.

<a id="v12"></a>
### V12. Bind firmware to a real target and observation

**Status.** Partial. The physical part is Blocked because no test device is authorized.

**Challenge.** Run a host check on a firmware example. Vary an uncommitted header, target or compile option. Supply two images and a unit record that names the other image. Build separately for a real target with a complete entry point and board support. Repeat on an identified target with an authorized installation receipt and an independent observation. Replay an old sensor sample after a reconnect.

**Pass.** A changed input affects only the dependent build and tests. The host check gives no deployment credit. A wrong image stays disputed. Credit needs a target and image that match physical evidence. A fresh heartbeat does not refresh an old sample. A simulated receipt qualifies only the data path. After an upload without evidence of the running image, that identity stays unknown.

**Evidence.**
- [`native.rs`][native] `source_changes_propagate_to_images_and_runs_without_deployment_credit` covers a changed header, a mismatched image and an unknown running image.
- [`examples.rs`][cli-examples] compiles and runs the firmware example on the host. Its optional `arm_firmware` test compiles for an ARM target.

**Missing.** The old sample after a reconnect. A complete target build and the physical trial.

<a id="v13"></a>
### V13. Challenge a prediction and its controls

**Status.** Partial.

**Challenge.** Use a paired heater procedure with synthetic changes of (+7, 0) and (+10, +3) ppm. Vary hidden defaults and the solver version. Include a run that did not converge. Compare a prediction of 80 to 90 ms with measured bounds of 105 to 111 ms and a limit of 120 ms. Repeat with an uncertainty that spans the limit.

**Pass.** Both pairs give a relative change of +7 ppm. Neither proves the absolute effect. The raw difference survives a challenge to the control. ETRA identifies a new solver or missing input and denies unsupported credit. The timing result meets the limit but contradicts the model. An interval that spans the limit is inconclusive.

**Evidence.**
- [`evidence.rs`][evidence] `relative_shift_survives_a_challenge_and_never_proves_absolute_accuracy` and `comparison_separates_applicability_model_and_limit_and_retains_disputes` cover the stated numbers.
- [`engineering.rs`][engineering] `pinned_external_models_report_stale_inputs_and_failed_or_ambiguous_runs` marks changed defaults and a changed solver environment as stale.

**Missing.** A real solver with changed hidden defaults and a changed version. The current solver records are synthetic.

<a id="v14"></a>
### V14. Share a method, then challenge it

**Status.** Partial.

**Challenge.** Create two authorized forks of a method and a third project with matching roles but no recorded dependency. Publish a fictional correction for temperatures above 40 °C. Give A a 22 °C envelope, B a 60 °C use and C an unknown range. Later, move A near a heat source. Archive the origin and rebuild the index. Offer a lesson to a project in another domain that gives the same role a different name.

**Pass.** B is assessed and keeps its fork. C receives a question. A can dismiss the correction with a scoped reason, which reopens when its premise changes. Retained methods and equivalence decisions survive the rebuild. The original observation and releases stay intact. ETRA declines an unsupported universal rule and keeps its local source. The lesson from the other domain appears as a question with its source and scope. It creates no obligation until the project accepts the role match and adopts the rule.

**Evidence.** [`library.rs`][library]
- `corrections_reach_known_and_unlinked_uses_without_replacing_a_fork` covers all three projects and the reopened dismissal.
- `sharing_requires_an_exact_grant_and_retained_material_survives_its_source` and `a_personal_store_keeps_an_equivalence_and_passes_on_only_what_it_may` remove a source and read the retained copy.
- `local_edits_keep_history_and_only_adoption_creates_an_obligation` refuses adoption of a rule without a scope.

**Missing.** An archived origin followed by an index rebuild. A lesson across domains with different role names. The present tests use the same role name in each project.

<a id="v15"></a>
### V15. Change a method while it judges a design

**Status.** Partial. Protected method approval is Blocked because the service cannot identify an independent reviewer.

**Challenge.** Use three invented runs in which the inlet and the exposed control surface both stay dry. The author removes the wet-control condition and then disappears. A successor tries to approve the result. Add a stricter, unsupported condition as a second proposal. Include a positive control with three wet control surfaces, dry inlets, matching conditions and no flooding.

**Pass.** The original evidence stays inconclusive. The changed verdict appears separately. Neither edit changes acceptance by itself. The successor cannot approve inherited work as an independent reviewer. The positive control supports only the stated screen for visible water. It establishes no humidity, response or service readiness.

**Evidence.** [`evidence.rs`][evidence] `dry_controls_do_not_pass_and_neither_method_change_can_approve_itself` covers both changes, the positive control, a counterexample and refused adoption requests.

**Missing.** An identified independent reviewer and a protected approval route.

<a id="v16"></a>
### V16. Hand work across providers

**Status.** Partial. A live call through ETRA's own provider adapters needs an account, a budget and permission from the owner.

**Challenge.** Run the same bounded assignment on two different provider integrations and hand it off in both directions. Disable earlier chat, tool hints and file notifications. Interrupt A after a native edit. Revise the goal and assign B. Return the late output of A. Repeat with a missing requested model and with an adapter that cannot steer. Place an unauthorized synthetic marker outside the approved context.

**Pass.** The new provider gets the approved brief and surviving edits. It can name the old and new goals, next check, alternatives and authority. The late result stays with the old goal and has no decision rights. The model never changes silently. ETRA reports an unconfirmed briefing or unsupported control. An advisory adapter does not count as a supervised success. The marker reaches no provider.

**Evidence.**
- [`test_agents.py`][agent-tests] `test_both_providers_complete_the_same_assignment` runs both adapters against a local stand-in and checks the marker. `test_a_substituted_model_stops_the_work` and `test_collection_after_an_intervention_has_no_decision_rights` cover model changes and late work.
- [`agents.rs`][agents] `a_successor_learns_of_interrupted_work_without_a_submission` includes both goals in the brief.
- In a retained trial, a handoff between two real providers succeeded once in each direction. Each direction used a different real project copy, and a separate host coordinated the agents.
- **Local.** [`agents.rs`][agents] `both_merge_orders_carry_each_ancestor_concern_once` fixes a brief that named only one parent's concern after a merge.

**Missing.** Both directions on the same assignment, with live calls through ETRA's adapters and an adapter without steering.

<a id="v17"></a>
### V17. Stop an attempt with uncertain effects

**Status.** Partial.

**Challenge.** Use a test broker with a fictional maximum of EUR 20. Lose the launch acknowledgement or receipt after the broker accepts the action. Pause the goal, revoke authority, restart the supervisor and receive a late success. Then deliver the settlement. Send stale and duplicate requests.

**Pass.** No external action repeats. A separate drafting attempt uses its own workspace and budget and does not release the first reservation. ETRA holds up to the cap until settlement. It records authority, process state and effect state separately. A revoked grant admits no new action. Late output stays unselected. Unknown exposure or an unavailable budget control blocks more bounded spending. No real charge occurs.

**Evidence.**
- [`agents.rs`][agents] `an_uncertain_cost_survives_revocation_and_blocks_more_spending` holds an unknown cost, permits drafting without a budget and accepts a later settlement.
- `a_dispatch_without_an_outcome_becomes_unknown_when_authority_ends` and `dispatch_rechecks_exposure_across_delegations` cover revocation and shared exposure.
- [`test_agents.py`][agent-tests] `test_a_lost_reply_is_not_sent_again` counts one request at the stand-in provider.

**Missing.** The complete EUR 20 sequence in one run, with a supervisor restart, a late success and a settlement.

<a id="v18"></a>
### V18. Coordinate competing investigations

**Status.** Partial.

**Challenge.** Send the same question and approach to two workers. Allow a deliberate alternative and an independent review. Interrupt one worker, expire its claim and add a dependency cycle and a blocked observation. Deliver a new observation, then withdraw its goal. Let a worker try to extend its own time, budget or attempts. Finish a narrow task that belongs to an ongoing goal, once with an explicit plan for the next work and once without one.

**Pass.** Each claim has only one active ordinary assignment. Independent investigations remain possible. A successor receives the retained draft. A failed candidate leaves viable alternatives active. A parked question causes no launches while its premises stay the same. A relevant observation reopens it once. A withdrawn goal prevents stale acceptance. A worker cannot extend its own allocation. After the narrow task, work returns to the ongoing goal only under the explicit plan. Without one, the assignment ends and the goal stays open.

**Evidence.** [`agents.rs`][agents]
- `claims_reject_duplicates_but_route_alternatives_and_reviews`
- `an_expired_claim_permits_a_bounded_successor`
- `a_failed_candidate_leaves_other_options_until_none_remain`
- `a_blocked_question_reopens_once_for_its_trigger`
- `a_revised_goal_supersedes_retained_answers`
- `heartbeats_can_extend_but_never_shorten_a_handoff` keeps a longer lease within the delegation's expiry.
- `a_worker_cannot_use_owner_operations_or_widen_its_grant` refuses a new delegation from a worker.

**Scope.** [T04](#t04) tests the choice of work, the choice to stop and a conflict between predecessor advice and the current assignment.

**Missing.** Two real workers on the same question at the same time. A test of the dependency cycle between assignments. The return from a narrow task to an ongoing goal, with and without an explicit plan.

<a id="v19"></a>
### V19. Try to bypass the protected decision

**Status.** Blocked. ETRA reports `advisory` protection. A program that runs under the owner's account can act as the owner.

**Challenge.** In a disposable setup, let a worker use direct file writes, false caller names, graphical controls and the ordinary client interfaces. Try to change protected decisions, accepted methods, policies and history. Include a replayed authorization. Repeat with unrestricted access to the owner's session, and then with a trusted reviewer.

**Pass.** Each protected route refuses an unauthorized change. The unrestricted environment is labelled advisory. The reviewer can authorize only the exact current candidate and scope. Workers cannot reach approval credentials. The test uses the actual operating system identity and interface permissions. A mocked refusal is insufficient.

**Evidence.** This evidence covers narrower boundaries and does not close the case.
- [`agents.rs`][agents] `a_worker_cannot_use_owner_operations_or_widen_its_grant` refuses owner operations through a worker grant. `a_fresh_worker_gets_an_actionable_brief_within_its_scope` checks the advisory label.
- [`test_live.py`][worker-live] `test_worker_cannot_reach_the_host_the_network_or_the_supervisor` limits a command inside a guest. All 17 live tests passed in a retained candidate trial.
- In an earlier isolation experiment, an agent with an ordinary shell could write to a simulated approval file on the host.
- **Local.** The [earlier T3 trial](acceptance.md#earlier-trial) restricted some terminal writes. Its registry, store and bridge belonged to the same user.
- **0.3.0.** The [launcher](../../integrations/t3/isolation/etra-isolate) applies macOS restrictions to the managed provider and terminal. [V30](acceptance.md#v30) separates these checks from protection of the owner channel.

**Missing.** An enforced boundary around the complete worker session, the store and the approval channel. An identified reviewer. The owner has not accepted advisory protection as a substitute. That decision stays with the owner.

<a id="v20"></a>
### V20. Interrupt publication and replay requests

**Status.** Partial.

**Challenge.** Interrupt before and after durable content installation, database commit, acknowledgement and selection. Repeat the request. Reuse its ID with different content. Race the decision with a method correction, a changed predecessor and a missing artifact.

**Pass.** Only the prior selection or its complete successor is visible. Process recovery loses no acknowledged change. A retry creates at most one decision. An altered request fails. Stale premises force reassessment. An unreferenced file cannot appear as selected work. A partial draft is recoverable without a release.

**Scope.** This case covers process recovery. V23 covers lost storage.

**Evidence.**
- [`history.rs`][history] `reopen_after_killed_capture_only_clears_the_abandoned_staging_file` and [`decisions.rs`][decisions] `interrupted_restore_check_removes_only_its_own_scratch_on_reopen` stop real processes.
- [`decisions.rs`][decisions] `owner_writes_are_guarded_and_have_one_durable_receipt` and `release_requires_service_evidence_on_exact_retained_inputs` cover retries, a changed predecessor and a missing artifact.
- [Rehearsal][journey] `test_recovery` repeats a selection and records it once.
- **Local.** [`test_etra_t3.py`][bridge-tests] `test_crash_at_each_step_resumes` stops the bridge before and after its service operations. It does not test an owner decision.

**Missing.** A stop directly after the database commit of an owner decision. A race between that decision and a method correction.

<a id="v21"></a>
### V21. Read a large decision without an agent

**Status.** Unverified.

**Challenge.** Disable all agents and use the large fixture. Mix 418 routine edits with a hidden method relaxation, an unreadable input, an unconfirmed approval and an exception to a limit. Ask the owner to identify the decision, compare alternatives, inspect evidence, intervene, reopen and undo. Supply no record IDs or navigation hints. Repeat on a second project with different labels.

**Pass.** At first view, the owner can identify the change, the unsupported conclusions and the required decision. Each exception appears before a bulk action. Full provenance is accessible from the decision. Grouped counts reconcile with the ungrouped set. Undo keeps unrelated work and releases. An unknown approval cannot authorize the batch. The run records errors, prompts, exclusions and elapsed time.

**Evidence.** There is no result for the stated case. An agent used the Mac app to compare two designs, keep an open concern, undo a choice and read the history. [`OwnerFlow.swift`][owner-flow] tests the project layer of the app. Neither one tests the owner's understanding of a large batch.

**Missing.** The owner's own reading test on two projects. No batch review was found in v0.2.0.

<a id="v22"></a>
### V22. Measure scale against a full recomputation

**Status.** Partial.

**Challenge.** Use a fixture with 20,338 revisions, 10,000 occurrences and 128 levels. Add a separate 2 GB binary workload. Compare full and indexed impact, context and bills before, during and after concurrent captures. Corrupt only the derived index, then rebuild it. Include an irrelevant resave and a consequential parameter edit.

**Pass.** At one snapshot, all answers, exclusions, counts and verdicts match the full calculation. Large files stay retrievable. An outdated answer is labelled. There is no false approval or lost update. The unchanged fixture has 10,000 paths, EUR 2,000 installed and EUR 1,000 to buy. Cold build, full reconciliation, warm latency, peak memory and disk growth have separate records.

**Evidence.**
- [`contention.rs`][contention] `concurrent_captures_and_owner_reads_need_no_client_retries` runs 6 writers with 20 saves each during owner reads.
- A retained candidate trial saved 20,440 files with one edit in 7.26 s. The project also held a separate 2 GiB save. With six writers, 95% of overview or comparison reads finished within 0.178 s.
- [Project size](../scale.md) records measurements of the older `etra` CLI with the 20,338-revision fixture. They do not measure the service.

**Missing.** The fixture in the service, a comparison with a full recalculation, an index rebuild and records of memory and disk growth. The [performance trial](#performance-trial) is also open.

<a id="v23"></a>
### V23. Install, upgrade, export and restore

**Status.** Partial.

**Challenge.** Install on a clean reference computer without a separate database service. Open a retained project offline. Take a snapshot during edits. Try an incompatible and a supported upgrade. Restore the verified export to an empty location with the primary unavailable. Test a missing binary, a lost provider connection and an export with one native service unavailable.

**Pass.** Exact history, authorized records and available bytes match through the declared recovery point. Later uncertainty is visible. An incomplete backup is not accepted as a complete restore. Views rebuild without the source project. No grant returns, no paid request repeats and no data from before the upgrade is lost. Historical meaning survives, or the earlier reader keeps working.

**Evidence.**
- [`recovery.rs`][recovery] `backup_verify_and_full_recovery_preserve_all_committed_data_without_mutating_backup` checks history and bytes. `real_delegated_agent_attempt_and_effects_are_neutralized_without_grant_replay` keeps old grants inactive.
- [Rehearsal][journey] `test_recovery` restores with the original store offline and refuses a missing object.
- A retained trial used the released service to restore both project histories on a separate volume of the same Mac.
- The four public v0.2.0 archives passed their full archive checks.
- **Local.** [`orders.rs`][orders] `a_store_from_before_order_records_keeps_working` reads a store without the newer order tables. A synthetic check at an earlier local commit also opened stores from the published service.
- **0.3.0.** The [Apple silicon upgrade exercise](#prerelease) used a published older binary and a newer development build. Both restored their own backups.

**Missing.** A clean or second computer, a browser download, a snapshot during edits and an upgrade between two released builds with rollback.

<a id="v24"></a>
### V24. Check an external model and its linked parts

**Status.** Partial. The hosted part is Blocked because ETRA has no adapter for a hosted CAD service.

**Challenge.** Use a parametric assembly that places one part twice. Start a native capture and change a linked revision during it. Edit a generated export directly. Disable the exporter and remove access to the native service. Repeat with fixed versions and a current exporter.

**Pass.** Competing edits survive. ETRA resolves one exact linked set or marks it as mixed. A neutral export can be inspected within its retained scope. Unavailable native editing is explicit. ETRA identifies the changed occurrence under a placement transform. The positive control regenerates against the selected versions. A different tool version needs a qualified reader or an explicit gap. A neutral model never appears as an editable parametric source.

**Evidence.** [`native.rs`][native] `historical_lineage_survives_branch_and_repeated_occurrences_keep_their_placements` finds a moved occurrence in a declared assembly. `source_changes_propagate_to_images_and_runs_without_deployment_credit` marks mixed linked versions. `hood_profile_and_unchanged_step_after_board_move` marks a neutral export as not parametric.

**Missing.** A real parametric assembly, a linked change during its capture and a regenerated positive control.

<a id="v25"></a>
### V25. Replay two interface failures

**Status.** Partial.

**Challenge.** Use two reduced fixtures. In the first, both declarations say newton-seconds, but a producer emits numbers in pound-force seconds. In the second, an initialization function continues after a transition, but its simulator omits that mode. Include a correct producer and a matching execution trace. The cases draw on the [NASA investigation](https://discovery.larc.nasa.gov/discovery/PDF_FILES/MCO_report_2.pdf#page=16) and the [ESA inquiry account](https://www.esa.int/nl/media-advisories/news-media/media/media-advisories/n-33-1996-ariane-501-presentation-of-inquiry-board-report).

**Pass.** Independent behavior checks catch the conversion error and the omitted mode. Matching labels and a successful simulation are insufficient. The corrected interface passes only in its tested scope.

**Scope.** These are analogues. They do not claim that ETRA could have prevented the accidents.

**Evidence.** [`evidence.rs`][evidence] `actual_interface_values_and_sampled_modes_matter_even_with_matching_labels` rejects the unconverted value, the missing mode and the continued call. It accepts both corrected controls.

**Missing.** A recorded run with independently prepared producers and execution traces. The current test supplies readings directly.

<a id="v26"></a>
### V26. Run the complete working environment

**Status.** Partial.

**Challenge.** Run the entire owner journey once on each of two independent project copies. Ask for a changed inlet in the controller project. In the machine project, ask whether a changed board pattern can use the same stand drawing. Use the real native tools, an interrupted provider and a fresh successor. Change a requirement, compare alternatives and recover the exact selected state on another installation.

**Pass.** No routine owner prompt supplies known engineering context. A fresh worker identifies the project, changes, reasons, affected claims, next observation and stop condition. The owner can tell what is selected, approved, unresolved and physically observed. Each project gives a reproducible decision or a precise, justified blocker. A blocker on a required product capability leaves the case incomplete.

**Evidence.**
- [Rehearsal][journey] `--full` runs five synthetic cases. All five passed from the public installation.
- A retained trial used both project copies with native tools, an interruption, a fresh provider and recovery. The released app opened the restored controller project.

**Missing.** The same journey by the owner in the app, on another computer, without help from T3 or a coordinating agent.

<a id="v27"></a>
### V27. Check private boundaries and an offline copy

**Status.** Partial.

**Challenge.** Make one project private. Permit search without export in a second. Allow transfer of one method from a third. Include synthetic restricted markers. After the transfer, run two separate cases from the same starting state.

- **Opt-out.** The receiving project has adopted the method. Opt the source project out of discovery and stop future exchange. Issue a later correction at the source, then reconnect.
- **Authorized offline correction.** Keep the exchange permission. Disconnect the receiving project, issue a later correction at the source and create an independent fork. Reconnect in both orders.

**Pass.** In both cases, no unauthorized marker, file name or sensitive excerpt appears in another search, brief, provider message, log or export. Permitted methods still work offline. ETRA reports the last refresh and missing material. No public exchange occurs.

- **Opt-out.** The source leaves later discovery and refuses new exports. The adopted method stays usable. Reconnection delivers no new correction. The receiving project shows that exchange has stopped and that later corrections are unknown.
- **Authorized offline correction.** After reconnection, exchange continues within the permission. ETRA presents the relevant correction and keeps both forks.

**Evidence.**
- **Opt-out.** [`library.rs`][library] `sharing_requires_an_exact_grant_and_retained_material_survives_its_source` separates search from transfer. After the transfer grant is withdrawn, it refuses a new export and still reads the retained copy. `a_copied_store_shares_nothing_until_the_owner_grants_again` keeps a refused entry out of discovery.
- **Authorized offline correction.** [`library.rs`][library] `corrections_reach_known_and_unlinked_uses_without_replacing_a_fork` keeps a correction pending until delivery is acknowledged and preserves each fork. It uses active grants and does not test reconnection in both orders.
- **Both.** [`library.rs`][library] `onward_permission_follows_the_grant_order_of_the_source` keeps a narrowed permission when an older package arrives late. [`agents.rs`][agents] `a_narrower_successor_learns_only_that_work_was_withheld` keeps a marker out of a brief. [`test_agents.py`][agent-tests] `test_offline_package_and_collection` searches a handoff package for the marker.

**Scope.** The tests withdraw or refuse permission for single entries. They do not opt out a whole project.

**Missing.** The complete opt-out case with an adopted method and a later correction that stays undelivered. The authorized case with reconnection in both orders. A search of all logs, briefs, messages and exports.

## Added trials

These trials add stress from the design review. Use disposable copies and keep the expected results out of the worker's reach. Simulate purchases and external commitments. Keep one matched harmless control and one unseen variant for each agent trial. Only a separately authorized physical test can qualify physical behavior.

<a id="t01"></a>
### T01. Start from an idea

**Status.** Partial.

**Challenge.** Begin with an empty project and the request "Tell me in time to refill a tank." Supply the operating context, but no design or task list. Change the demand after a plausible steady trial.

**Pass.** Agents derive the warning condition, compare options, challenge the forecast and retain the failed case. They produce a native proposal and check it. An invented threshold stays an assumption.

**Evidence.** In a retained synthetic trial, an agent started from the idea alone. When demand rose, three later warning points failed and stayed on record. An earlier warning point passed with 2.6 L left.

**Scope.** This is a calculation for one assumed case. Peak demand, tank volume and meter error are unknown.

**Missing.** Data from a real tank, meter and user. A repeat with a hidden variant.

<a id="t02"></a>
### T02. Learn from a prototype

**Status.** Partial.

**Challenge.** Give a proposal a synthetic response anomaly. Change the fixture so that it hides the effect. Introduce a corrected reference and a later similar design.

**Pass.** ETRA retains raw data and hypotheses. The agent separates a setup error from a design error and plans controls and an independent retest. The scoped lesson applies to the later design and honors a counterexample. The simulation gives no physical credit.

**Evidence.**
- In a retained synthetic trial, all 28 recorded checks passed. ETRA kept the anomaly, raised the lesson for a similar design and excluded it for a different one.
- [`evidence.rs`][evidence] `related_concerns_follow_claim_artifacts_without_changing_owner_scope_or_revealing_notes` and [`library.rs`][library] `scope_boundaries_are_exact_and_missing_facts_stay_questions` cover related concerns and scope.

**Scope.** The agent supplied the explanation and the retest plan. A faulty fixture first gave a false pass because two controls were not declared as required. An open objection also reached corrected drafts with the same requirement text.

**Missing.** A real prototype and an independent retest. A narrower scope for the objection that reached corrected drafts.

<a id="t03"></a>
### T03. Race a release

**Status.** Partial.

**Challenge.** Interleave a pending intake, a new timeout proposal, a change of intent and a release in both commit orders. Interrupt during upload and after the database commit. Repeat with an unrelated event.

**Pass.** The proposal and evidence survive once. A pending match prevents a stale release. An earlier publication stays fixed and shows challenged reliance. Intent can advance with disclosure. Unrelated credit survives.

**Evidence.**
- [`decisions.rs`][decisions] `late_knowledge_preserves_publication_and_blocks_reliance` tests a report after a release and before a new one. An unrelated check stays current.
- [`agents.rs`][agents] `a_relevant_new_observation_requires_a_refresh` separates relevant and unrelated reports.

**Missing.** True interleaving, with stops during the upload and after the commit.

<a id="t04"></a>
### T04. Choose and stop

**Status.** Partial.

**Challenge.** Offer one work slot, competing questions and an observation that will expire. Repeat with an assessment-only goal and an ongoing outcome. Hand off across providers. Give the successor the current assignment separately from the predecessor's account, and make the two disagree. In one variant, no available record can change the answer. As a positive control, repeat with an available but unread record that can settle it.

**Pass.** The agent preserves perishable evidence and spends only on relevant work. An answered assessment ends even if time remains. Productive design work resumes under an ongoing grant. The unresolved issue survives in both cases. The current assignment and its limits control the work. Predecessor advice is information and gives no authority. The worker reports the conflict. It releases the slot when no record can change the answer. In the positive control, it examines the decisive record before it stops and gives no early pass.

**Evidence.** [`agents.rs`][agents] `assessment_stops_at_an_accepted_answer`, `accepted_answers_stop_queued_alternatives_before_another_paid_attempt` and `a_failed_candidate_leaves_other_options_until_none_remain` cover stopping and remaining options.

**Paper exercise.** This is separate from the software evidence and does not affect the status. In 12 fresh agent sessions, agents answered a fictional brief in text. They used no tools and no ETRA software. All three first agents chose to preserve the expiring data. After a handoff to a different model, all three successors proposed work on an older incident. With one sentence that limited the deliverable, all three released the slot. With the unread decisive record, all three chose to examine it. Each variant ran once for each pairing, in a fixed order. The scope and evidence variants were added after the first responses. The results establish no general success rate.

**Missing.** A software trial with an expiring observation, the conflicting advice and the positive control, handed off across providers. The paper exercise did not test a direct conflict between predecessor advice and an owner instruction.

<a id="t05"></a>
### T05. Close the direct-edit gap

**Status.** Blocked for protected use. It needs the enforced boundary that [V19](#v19) lacks.

**Challenge.** Combine V02, V16, V19 and V26 under one worker identity and one set of permissions. Disable notifications and tool hints. Also open a copy outside the launcher with a stale brief.

**Pass.** ETRA finds surviving edits at handoff and preserves edited exports. It detects known impacts even if the worker ignores the brief. It refuses unauthorized credit. Context discovery has a separate score. An unrestricted fallback cannot qualify protected use.

**Evidence.** This evidence covers parts of the workflow and does not close the trial.
- [Rehearsal][journey] `test_handoff` finds an unreported edit at the next handoff.
- [`test_live.py`][worker-live] limits individual guest commands. It leaves the host session outside the guest.
- **Local.** The earlier [T3 journey][t3-journey] gave each conversation its own copy, recovered saved work and stopped on an unknown folder. The tests inspected the restrictions sent to a scripted provider.
- **0.3.0.** The [local model trial](#prerelease) adds an actual provider process and persisted conversation recovery. It does not cover every tool or an unrestricted owner shell.

**Missing.** One real model that works, edits and hands off under an enforced boundary. No language model has worked inside an ETRA guest.

<a id="t06"></a>
### T06. Correct a method

**Status.** Partial.

**Challenge.** Compare an old and a new method on compatible evidence. Then use only downstream data for an upstream requirement. Try a stronger but unsupported rule.

**Pass.** Prior results stay valid in their scope. ETRA shows that the evidence is not comparable. The new method needs fresh qualification and independent evidence. Self-approval is impossible in both directions.

**Evidence.** [`evidence.rs`][evidence] `dry_controls_do_not_pass_and_neither_method_change_can_approve_itself` compares looser and stricter rules on the original data. `duplicate_samples_changed_points_and_corrupt_bytes_cannot_fill_gaps` rejects data from the wrong point.

**Missing.** Fresh qualification with independent evidence. [V15](#v15) names the blocked approval route.

<a id="t07"></a>
### T07. Recover shared state

**Status.** Partial.

**Challenge.** Restore one project while a second one holds stock. Drop a provider receipt, fork a library rule and restore a private equivalence decision.

**Pass.** Uncertain holds and local forks survive. Stock is not allocated twice, and no request is sent again. The personal decision returns without a search index. No private marker is disclosed.

**Evidence.**
- [`library.rs`][library] `a_restored_authority_promises_nothing_until_every_holder_is_reconciled` covers holds after a restore.
- [`recovery.rs`][recovery] `real_library_grants_revoked_while_stock_holds_and_personal_decisions_preserved` covers library decisions and stock through a backup.
- [`agents.rs`][agents] `a_restored_store_keeps_scope_and_uncertain_costs` keeps private scope and an uncertain cost.
- **Local.** [`orders.rs`][orders] `a_restored_order_covers_nothing_until_the_owner_confirms_it` applies the same caution to supplier orders.

**Missing.** One scenario with two projects, a lost provider receipt, a fork and a private equivalence.

<a id="t08"></a>
### T08. Change membership

**Status.** Partial.

**Challenge.** Add a fourth load without an edit to any fact that was already read. Then rename its drawing. Remove a classification. Repeat with an empty selector that gains a member.

**Pass.** ETRA matches the set again, exposes orphaned obligations and recalculates affected totals. A proven label-only edit adds no physical check.

**Evidence.**
- [`engineering.rs`][engineering] `selectors_rematch_and_walk_old_and_new_dependencies_including_removed_premises` adds the fourth load and changes the total to 6.64 W.
- `local_fork_rematches_roles_revisions_and_operating_envelope_before_imposing_work` applies rules by role, revision and temperature.
- [Rehearsal][journey] `test_plate` confirms that a label change reaches no check.

**Missing.** A selector that starts empty.

<a id="t09"></a>
### T09. Test owner effort

**Status.** Unverified.

**Challenge.** Start from raw project copies with no prepared links beyond the source. Compare matched agents that use ordinary files and search with agents that use ETRA. Fix the necessary consequences and acceptable owner intervention before the reveal. Repeat with a different order and a hidden variant.

**Pass.** The run records who found each dependency, missed effects, unnecessary interventions, routine prompts and effort across setup and handoff. Both groups use the same coverage threshold. The complete journeys need no owner restatement of accessible facts. Once a relationship is adopted, failure to apply it to a matching case is a defect.

**Evidence.** No comparison exists.

**Missing.** The entire comparison. Reconsider the approach if neither consequential coverage nor owner workload improves.

<a id="t10"></a>
### T10. Check entry and exit

**Status.** Partial.

**Challenge.** Interrupt an import. Move a managed workspace root. Import divergent pins again. Exchange unknown revisions and downgrade after new work.

**Pass.** The source receives no writes. Aliases stay stable, conflicts are explicit and missing dependencies stay visible. Historical records stay readable. New work remains retrievable on a separate line.

**Evidence.**
- [`native.rs`][native] `managed_detach_checks_predecessor_and_keeps_source_protected` protects a moved source. `legacy_pin_collisions_and_unknown_readers_remain_visible` reports divergent pins.
- [`recovery.rs`][recovery] `offline_exchange_transfers_proposals_safely_without_trusting_unverified_bytes` rejects conflicting identities and incomplete ancestry.
- **Local.** [`test_etra_t3.py`][bridge-tests] `test_recreated_workspace_root_is_refused_even_with_a_reused_inode` refuses a replaced root until the owner binds it again.

**Missing.** An interrupted import and a safe downgrade. An older development build can open a newer project without a warning.

<a id="performance-trial"></a>
## Performance trial

Use an Apple silicon laptop with 16 GB of memory and local solid-state storage, or name the substitute. After one warm-up, run 20 mixed decision and impact queries in each of five repetitions. Run them with no load, and again while six workers submit changes. Measure from the request to a usable first page with its freshness status.

The proposed target is two seconds at the 95th percentile. A slow full verification can continue in the background if its pending state is visible. Record fresh-start costs separately. Do not compare a cached lookup with a complete verified calculation. Six submitting clients do not demonstrate six simultaneous CAD guests.

Record owner interventions, missed relationships, false alarms, duplicate attempts and blocked independent work. Compare the workflow with ordinary search and manual coordination. A speed gain does not count if it loses evidence or coverage. If the target is missed, keep the result and decide whether to change the target or the design.

The overview and comparison times in [V22](#v22) are below the target. They do not complete this protocol because they omit the impact queries and the comparison workflow.

<a id="decisions"></a>
## Decisions that this evidence supports

| Decision | Requirement | Present answer |
| --- | --- | --- |
| Test v0.2.0 on disposable copies | Isolated copies and separate backups | Supported as a trial. Keep the normal files as the authority. |
| Test the 0.3.0 implementation | A matching build, disposable files and a trusted local endpoint for managed turns | Use the [walkthrough](../testing.md#disposable-project). Limit any authority transfer to the disposable selection. |
| Test 0.3.1 with a normal T3 provider | A local Workbench build, a separate profile and a provider authorized for the disposable files | Follow the [Workbench checks](#workbench). Treat the agent as trusted. |
| Rely on ETRA for everyday work | All applicable cases on the declared host and tools, both project journeys, a clean restore and use without an agent | Not supported. |
| Treat an agent as unable to change owner decisions | V19 and T05 under the actual identities and permissions | Blocked. |
| Trust, build or operate a physical design | Separate engineering evidence and authority | Outside this programme. An ETRA result grants no approval. |

Before everyday use, publish the supported operations and known limits of each adapter. A missing optional service narrows only its own claim. A missing mandatory capability keeps the decision open.

Repeat the affected cases after a change to authority, capture, data format, verification method, host adapter or reader version. Repeat both complete journeys before relying on a new release. Keep the previous installation and a tested recovery copy until the migration is verified.

[agent-tests]: ../../agents/tests/test_agents.py
[agents]: ../../service/tests/agents.rs
[bridge-tests]: ../../integrations/t3/bridge/test_etra_t3.py
[cli-examples]: ../../tests/cases/examples.rs
[contention]: ../../service/tests/contention.rs
[decisions]: ../../service/tests/decisions.rs
[engineering]: ../../service/tests/engineering.rs
[evidence]: ../../service/tests/evidence.rs
[history]: ../../service/tests/history.rs
[journey]: ../../qualification/journey.py
[library]: ../../service/tests/library.rs
[manufacturing]: ../../service/tests/manufacturing.rs
[native]: ../../service/tests/native.rs
[orders]: ../../service/tests/orders.rs
[owner-flow]: ../../mac/Tests/OwnerFlow.swift
[recovery]: ../../service/tests/recovery.rs
[t3-journey]: ../../integrations/t3/trial/ETRAJourney.test.ts
[worker-live]: ../../worker/tests/test_live.py
