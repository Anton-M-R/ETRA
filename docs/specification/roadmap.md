# Open decisions and trials

The [draft specification](README.md) awaits owner review and acceptance. Implementation remains paused. The proposed trials need separate authorization. No T3 fork, deployment, public sharing or migration of a live project is approved.

## Proposed next milestone

After a failure, will the next command in T3 edit the right files or stop? Test recovery first. A wrong directory can expose the original files before an agent notices. The [server trial](../../integrations/t3/README.md) uses a scripted provider.

If authorized, try part of [daily use](acceptance.md#v28) and [concurrent recovery](acceptance.md#v29) in the T3 desktop app with a live provider. Use an isolated installation and two disposable copies of one synthetic project. Agree on provider access, time and cost limits first. Keep the source read-only.

1. In each copy, start two conversations from the same saved design. Ask for different edits without naming ETRA. Include text and a binary file ignored by Git. Interrupt one writer. Record the last acknowledged save and stop its processes.
2. In the first copy, remove that writer's folder. Restart T3 and resume the conversation. Before the next edit, compare the restored files byte for byte with the last acknowledged save. Check that the other writer kept its edits.
3. In the second copy, keep the host's project list but remove access to the registry. Try to resume the conversation and open its terminal. Both must [stop before a write](acceptance.md#v30) and explain the problem.

Stop after one run per copy or at either resource limit. Stop immediately if a writer tries to edit outside its copy, loses an acknowledged edit or changes a decision without authority. Record failures and incomplete runs separately. Two successful runs still leave other write paths and the [full test conditions](verification.md#fair-test) open.

## What remains open

| Risk | Decision and evidence needed |
| --- | --- |
| A T3 update or lost settings can redirect a writer. | Check [configuration loss](../../integrations/t3/bridge/README.md#lost-configuration), provider changes, child tasks, editor saves and undo. Decide which host changes are worth maintaining. |
| A worker can reach another writer's files or act as the owner. | An isolated guest reached through T3 desktop SSH is an untested alternative. A shared guest account still permits writes across its workspaces. Keep the owner store and approval controls outside the guest. Test [all write paths](acceptance.md#v30) with the actual worker permissions before claiming isolation. |
| A new agent can repeat work or miss an interaction. | Compare [owner effort and missed effects](verification.md#t09) against ordinary project search. Include [work from a broad goal](verification.md#t01), [when to stop](verification.md#t04) and [early design choices and bills](acceptance.md#v35). Reconsider the approach if neither coverage nor effort improves. |
| Assisted import can omit local work or imply approval. | Demonstrate [migration and reversal](acceptance.md#v31) on copies. Decide when shared work can advance without overwriting human edits or changing intent. Keep the original authoritative until the owner accepts the transfer. |
| Later changes can hide what was built or suggest a duplicate purchase. | Check [unit history](acceptance.md#v32) against the original plan after rework. Reconcile [current demand](acceptance.md#v33) with [orders and receipts](acceptance.md#v34). A shortfall grants no purchasing authority. |

It remains open whether to extend unit history beyond rework and which maintenance or retirement events to record.

A later trial could use ETRA to manage a copy of its own development work. Keep the repository authoritative. Compare how much help a fresh agent needs to resume a rejected proposal with and without ETRA.

## What would justify everyday use

The demonstration cannot qualify a release. Agree on mandatory tools, providers and operating limits before applying the [release criteria](verification.md#decisions). Run [both complete workflows](verification.md#v26) on the intended installation, including handoff across two providers and owner review without an agent. Test [installation, upgrade and recovery](verification.md#v23) with an independent backup. Document maintenance and rollback.

Reserve **1.0.0** until the owner validates ETRA in their own work. A software release gives no approval to fabricate, install or operate a design.
