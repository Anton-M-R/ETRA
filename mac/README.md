# ETRA for Mac

Open **ETRA.app**. The app runs the local service in the bundle. You can make decisions without an agent, a terminal or a record ID.

## First project

Choose **Try the sensor hub sample**. Choose a local parent folder and a new folder name. The sample is a real project with fictional inputs. It uses the [power example](../service/examples/engineering/power/etra.json).

Choose **Compare** next to **Higher draw**. The estimate changes from 4.99 W to 5.14 W. The plan allocates 6 W in both designs. Expand the affected results to see how each changed input reaches a check. Select **Choose as Intent** to review the open observation, give a reason and keep that design for further work. The choice leaves the objection open. Use the undo arrow to preview a reversal.

To work on your own design, choose one of these paths.

- **New empty project** creates a folder for local history. Use **Set Goal** to record your words. Use **Revise Goal** to change or withdraw them later.
- **Copy an existing project** reads a source folder. Choose a different location for the history folder. Review the inventory and the excluded paths. Select only the files you want to keep. Choose a new working folder. The source stays in place. If you cancel the file selection, the empty history folder remains.
- **Open Project** opens an existing ETRA history folder. Select the folder that contains `project.sqlite`.

Use local folders on stable storage. Keep the source, each working copy and the history folder separate. Review private files before import. The [native reader](../service/docs/native.md) excludes some sensitive names and tool folders. It cannot identify every secret. The app remembers up to five recent project paths on this Mac. **Clear** removes the recent list.

## Work and handoff

In **Working copies**, open the new folder in Finder. Edit only that copy. Finish the save in your tool before you return to ETRA. Use **Start Alternative** to give a second writer a separate folder and proposal.

ETRA scans managed copies once when a project opens and once after you return to the app. A return during a form or another operation does not start another scan. A paused project shows changes without saving them. Use **Save and Refresh** before handoff. This explicitly saves edits even while paused. Inspect the changed paths and any gaps. A partial capture can retain some files. A scan cannot tell if another tool completed a save.

If publication stopped after a save, reopen the project and choose **Retry Copy**. For an import, select the same source folder. ETRA reuses the saved selection and destination. If another writer advanced a proposal, you can inspect the working copy's save and the newer save separately. Use **Stop Tracking** to disconnect a missing or clean folder. ETRA keeps its files and saved history.

Use **Proposals** to compare any pair of saves. Inspect paths, file sizes, hashes, interface changes, missing inputs and known dependencies. **Restore Files** writes an independent copy to a new folder. It never replaces an existing folder. Use **Start Alternative** instead if ETRA should track edits there.

## Review a save

Choose **Engineering** beside a proposal on **Decision**. Select the save under **Inspect**. To compare it with another save, select that save under **Compare from**. Choosing a save for inspection leaves your intent unchanged.

**Summary** reads the retained files. This works with an imported `.engtrace` register even when the save has no `etra.json`. Check the open issues, constraints, recorded decisions and work outside the current configurations. A newer revision can exist outside a configuration. Imported reviews grant no approval. **History** shows owner decisions made in this store.

Enter a term, file path or revision and press Return to search. ETRA verifies the saved files for each submitted search. The summary ranks matches and reports omitted entries. For repeated searches in a large register, open **Records**. ETRA reads the full inspection once. Filter by category and words from the title, fields or path. The results include earlier revisions. Select a row to inspect the fields. Follow **Inputs** and **Used by** to trace a path in either direction.

**Dependencies** lists known links between inputs and consumers. **Impact** includes changes and affected files, including consumers of earlier revisions. Use **Inspect** beside a summary result to open the record. **Gaps** shows missing links, excluded paths and formats with limited coverage. A missing link can hide affected work.

If the save has a root `etra.json`, **Engineering** also reads its [declared checks](../service/docs/engineering.md). The **Calculation** column shows whether each check meets its limit. **Support** also accounts for required checks and observations. A result can meet its limit while support remains unresolved or violated.

**Evidence** lists observations, local file checks, local releases and [recorded trials](../service/docs/evidence.md). Select a save and expand a claim to inspect the controlling source, observations, prediction and criterion. A report adds text. Use a managed copy to retain traces.

Resolve a report with a disposition and a reason. Run fresh checks for the affected files. **Verify Saved Files** checks existing receipts against retained bytes on demand. **Run Check** creates a new file integrity or test restore receipt. A local release requires a current check on the exact save. It sends nothing and grants no physical or manufacturing approval.

**Agents** shows recorded delegations, assignments, process reports, results and external actions. Use **Pause** to revoke work. It cannot confirm process exit. Resuming requires fresh delegations. The [agent host](../agents/README.md) runs separately. The app does not launch a provider or isolate a worker. Anyone with access to the service and store can act as the owner.

## Workshop

**Bill and stock** shows imported bills, part offers, counts and build records under **Imported bills, part offers, stock and builds**. These records remain historical. They do not update a stock balance or supply a calculated bill.

For a calculated bill, select a save with fitted demand in a root `etra.json`. The saved estimate uses the counts and offers in that save. Select **Choose Stock Store** and open the separate ETRA folder that holds your [shared stock and orders](../service/docs/library.md#current-bill). ETRA uses the saved offers and the current balances for the new estimate. It shows costs separately for each currency and tax treatment. A partial subtotal can omit unresolved or unpriced lines.

To pool demand, choose **Add Project** and select a save in each additional store. **Calculate Combined Bill** includes all fitted jobs in those saves and the open plan. It applies shared stock once before rounding to packs. Check conflicting units, variants and offers before using the estimate. Use **Reload** to read the stores again and clear additional plan selections.

**Missing** shows the physical shortage. Pending orders can cover part of it for the same project and job. A delivery report adds no free stock. An unknown count differs from a counted zero. Order coverage is unknown if no orders were logged. Check the supplier records before buying. The app never places an order or reserves stock.

Open **Estimate final cost and remaining budget**. Use **Manual figures only** for historical data or select one saved, current or combined subtotal. Enter the budget, payments to date, unpaid commitments and other costs to finish. Name each additional cost. Enter 0 for a known zero. Leave unknown amounts blank. Check that the figures use the same currency and tax treatment. Exclude amounts already in the selected subtotal. The app cannot detect overlapping payments or orders.

The forecast adds the selected subtotal and the entered costs. Missing figures or a partial bill leave the remaining budget unknown. The estimate stays in memory. Changing the subtotal, plan or stock store, reloading or leaving the page clears it.

In **Builds**, select a batch and a record version. Expand a serial number to inspect the planned and observed parts, lots, sources and times. Compare earlier versions after rework. Review the affected checks and the applicability of each linked trial, including joint trials. Unchanged applicability does not establish a passing result. See the [build record rules](../service/docs/manufacturing.md).

## Recovery

Refresh and inspect the capture state before you choose **Back Up Project**. The [backup](../service/docs/recovery.md) includes committed history and retained files. Keep it on separate local storage. From the welcome screen choose **Restore a Backup** and select the folder that contains `backup-manifest.json`. Choose a new project folder. Recovery verifies the backup and leaves working folders and live grants disconnected. Start new working copies from the recovered saves.

Use **History** to check past wording, reasons, actions and saved files. A reversal can undo a goal, intent or pause. It cannot reverse a physical action or erase an observation. After an interrupted operation, refresh and check the recorded state before you act again.

## Build and test

Use macOS 14 or later with Xcode and a Swift 6 compiler. Build the matching service with Rust 1.88 or later. Run these commands from the repository root.

```sh
out="$(mktemp -d)"
cargo build --locked --release --manifest-path service/Cargo.toml --target-dir "$out/service"
bash mac/build.sh "$out" "$out/service/release/etrad"
codesign --verify --deep --strict "$out/ETRA.app"
open "$out/ETRA.app"
```

The build requires an absolute service path. It refuses to overwrite an existing app. It preserves a valid signed service byte for byte. For an unsigned service it signs the copy inside the app. It signs the bundle locally with an ad hoc signature. The build does not notarize the app.

Run `cargo test --locked --manifest-path service/Cargo.toml --test mac` on macOS. The [repository test](../service/tests/mac.rs) builds a bundle in a temporary directory. The [Swift owner flow](Tests/OwnerFlow.swift) uses its service with synthetic stores and disables recent project tracking. It checks imported records, impact, saved and combined bills, orders, build versions, handoff, recovery, evidence and owner decisions. It does not automate Finder panels or desktop focus changes.

### Check sidebar navigation

1. Create the sensor hub sample. Choose **Higher draw** as intent, keep the observation open and undo the choice.
2. Click **Evidence**, **Engineering**, **Agents** and **History** in the sidebar. Each row must highlight and show its matching page.
3. Click **Working copies**. Press Down four times. Check that the highlight and page move through all four Review rows in order.
4. Return to **Decision** and click **View Evidence**. Check that **Evidence** highlights and shows the open observation.
