# 0.3.1 milestones and open decisions

The prerelease tests whether one owner can recover a design, give an agent a separate copy and inspect the result without losing the source. Use [disposable copies](../testing.md#disposable-project). The [full requirements](requirements.md) remain proposals for owner acceptance. A trial grants no authority to migrate a live project, publish data, purchase parts or build hardware.

<a id="milestones"></a>
## Milestone evidence

0.3.1 adds the [t3etra app](../../integrations/t3/fork/README.md), first named ETRA Workbench, for trusted T3 providers on a Mac. Claude [edited, restarted and restored](verification.md#workbench) one synthetic conversation in the desktop app. Codex passed only the server check. Antigravity and a provider change within one desktop conversation remain open. Only the bound terminal uses ETRA's macOS restrictions in Workbench.

The table covers [0.3.0 runs](verification.md#prerelease). The local Codex results do not establish Workbench behavior. The [earlier trial](acceptance.md#earlier-trial) and [v0.2.0](verification.md#versions) have separate evidence.

| Target and cases | Evidence from 0.3.0 development builds | What remains open |
| --- | --- | --- |
| M1. T3 workspaces and capture. [V28](acceptance.md#v28), [V29](acceptance.md#v29) | The [server journey](../../integrations/t3/trial/ETRAJourney.test.ts) kept sibling and child edits separate. A [live local model](../../integrations/t3/live/T3.md#local-codex-save-and-recovery) resumed after a reload. Both saves restored. | Existing desktop conversations, provider changes, safe undo and edits overwritten between scans. |
| M2. Enforced OS isolation. [V19](verification.md#v19), [V30](acceptance.md#v30) | [macOS tests](../../integrations/t3/isolation/test_isolation.py) allowed work in the assigned copy and denied outside writes by the terminal and child shells. Managed Codex ran through the launcher. | The host, bridge, owner session and endpoint remain trusted. An unrestricted shell can bypass these controls. |
| M3. Reversible migration. [V31](acceptance.md#v31) | A project copy passed an independent restore without transfer. [Tests](../../migration/tests/test_migration.py) refused transfer after drift or failed restore. The [walkthrough](../testing.md#disposable-project) retained a later edit on rollback. | A complete handoff from one request across agents. Each extra writer needs its own export. |
| M4. Automatic context and impact. [V09](verification.md#v09), [V16](verification.md#v16), [T09](verification.md#t09) | T3 supplied a brief on ordinary turns. [Service tests](../../service/tests/brief.rs) followed old and new links. Two edits on a project copy exposed affected records. | The live model missed the direction of a change. Engineering judgment, missing links and reduced owner effort remain unverified. |
| M5. Native tools and calculations. [V07](verification.md#v07), [V11](verification.md#v11), [V12](verification.md#v12), [V35](acceptance.md#v35) | [Native jobs](../../qualification/native/README.md) ran on synthetic CAD, board, circuit, firmware and logic inputs. A changed input left an old estimate unresolved. | [Populated-board DRC](../../integrations/t3/isolation/README.md#check-the-boundary) in managed T3, actual input coverage, hosted CAD, deployment and measurements. |
| M6. Bill of materials, shared workshop, procurement and manufacturing. [V32](acceptance.md#v32), [V33](acceptance.md#v33), [V34](acceptance.md#v34) | [Pooled demand](../../service/tests/library.rs) rounded once. [Unchecked orders](../../service/tests/orders.rs) blocked affected reservations after restore. [Serial history](../../service/tests/manufacturing.rs) survived rework. | Unrecorded orders, independent counts and proof of installation. No supplier transactions. |
| M7. Mac app, software release and restore. [V21](verification.md#v21), [V23](verification.md#v23), [V26](verification.md#v26) | [Mac review](../../mac/README.md#review-a-save) displayed an imported register. The earlier and new services [restored their own backups](verification.md#prerelease). | Owner acceptance, clean-machine upgrade, independent restore and [checks on each release artifact](../distribution.md#release-checks). |

## Next owner trial

After a failure, will the next command in T3 edit the right files or stop? A wrong directory can expose the original files before an agent notices. The managed web client and server exercises do not qualify the existing desktop workflow.

With a trusted provider, try part of [daily use](acceptance.md#v28) and [concurrent recovery](acceptance.md#v29) in Workbench. Use two disposable copies of one synthetic project. Agree on provider access, time and cost limits first. Keep the source read-only. Record the offline trial separately.

1. In each copy, start two conversations from the same saved design. Ask for different edits without naming ETRA. Include text and a binary file ignored by Git. Interrupt one writer. Record the last acknowledged save and stop its processes.
2. In the first copy, move the stopped writer's folder aside. Restart T3 and resume the conversation. Before the next edit, compare the restored files byte for byte with the last acknowledged save. Check that the other writer kept its edits.
3. In the second copy, keep the host's project list but remove access to the registry. Try to resume the conversation and open its terminal. Both must [stop before a write](acceptance.md#v30) and explain the problem.

Stop after one run per copy or at either resource limit. Stop immediately if a writer tries to edit outside its copy, loses an acknowledged edit or changes a decision without authority. Record failures and incomplete runs separately. Two successful runs still leave other write paths and the [full test conditions](verification.md#fair-test) open.

## What remains open

| Risk | Decision and evidence needed |
| --- | --- |
| A T3 update or lost settings can redirect a writer. | Follow the [update and rollback procedure](../install.md#update-t3etra). Check [configuration loss](../../integrations/t3/bridge/README.md#lost-configuration), provider changes, child tasks, editor saves and undo. |
| A worker can reach another writer's files or act as the owner. | Test [all write paths](acceptance.md#v30) with the actual worker permissions. An isolated guest reached through T3 desktop SSH remains an untested alternative. A shared guest account still permits writes across its workspaces. Keep the owner store and approval controls outside the guest. |
| A new agent can repeat work or miss an interaction. | Compare [owner effort and missed effects](verification.md#t09) against ordinary project search. Include [work from a broad goal](verification.md#t01), [when to stop](verification.md#t04) and [early design choices and bills](acceptance.md#v35). Reconsider the approach if neither coverage nor effort improves. |
| Assisted import can omit local work or imply approval. | Demonstrate [migration and reversal](acceptance.md#v31) on copies. Decide when shared work can advance without overwriting human edits or changing intent. Keep the original authoritative until the owner accepts the transfer. |
| Later changes can hide what was built or suggest a duplicate purchase. | Check [unit history](acceptance.md#v32) against the original plan after rework. Reconcile [current demand](acceptance.md#v33) with [orders and receipts](acceptance.md#v34). A shortfall grants no purchasing authority. |

It remains open whether to extend unit history beyond rework and which maintenance or retirement events to record.

A later trial could use ETRA to manage a copy of its own development work. Keep the repository authoritative. Compare how much help a fresh agent needs to resume a rejected proposal with and without ETRA.

## What would justify everyday use

The demonstration cannot qualify a release. Agree on mandatory tools, providers and operating limits before applying the [release criteria](verification.md#decisions). Run [both complete workflows](verification.md#v26) on the intended installation, including handoff across two providers and owner review without an agent. Test [installation, upgrade and recovery](verification.md#v23) with an independent backup. Document maintenance and rollback.

Reserve **1.0.0** until the owner validates ETRA in their own work. A software release gives no approval to fabricate, install or operate a design.
