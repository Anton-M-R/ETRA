# ETRA architecture and decisions

This document records how ETRA addresses its [requirements](requirements.md), why each approach was chosen and what would reopen the choice. It separates the 0.3.0 prerelease from earlier work and the full proposal. The operator guides define commands and fields.

[Specification index](README.md) · [Verification](verification.md) · [Acceptance](acceptance.md) · [Roadmap](roadmap.md)

## Read the status labels

| Label | Meaning |
| --- | --- |
| **0.2.0** | The behavior is in the published prerelease, tag `v0.2.0`. |
| **Local trial** | The earlier source at `83def41` added this behavior after v0.2.0. It still reported 0.2.0. |
| **0.3.0** | The current prerelease source includes the indicated implementation. See the [milestone evidence](roadmap.md#milestones) for its limits. |
| **Proposed** | A target beyond the implementation described here. |

A label describes the code. It does not claim that a verification case passed or that the owner approved a proposal. See [case status](verification.md#status).

The 0.3.0 source retains the local trial's T3 working copies, manual sync, build and order records and current bill. It also retains the [change to supplier offers in evidence pins](#c4) and the agent brief for both sides of a merge.

## The central decision

ETRA owns engineering history and decisions. Native tools own the content they edit. The owner holds authority over goals, limits and delegation. A working folder is a place to try changes. A selection is an explicit decision about exact revisions.

These rules apply to every component.

1. **One owner for each fact.** The native source defines geometry. A reader reports what it found in one revision. A search result or status view is derived and can be rebuilt.
2. **Saving needs no approval.** A draft can be incomplete or wrong. A draft never becomes intent by itself.
3. **Intent can be inconsistent.** The owner can choose a direction with open objections. The choice adds no evidence.
4. **Views of the project stay separate.** [OWN-05](requirements.md#own-05) names shared work, selected intent, the last combination that passed named checks, releases and observations of built units. Any of them can be absent. A shared working baseline is proposed. ETRA has separate drafts today, but no common head for them.
5. **History only grows.** An undo or correction adds a record. It cannot erase an observation or reverse a physical action.
6. **Missing information stays visible.** An unknown never becomes zero, a pass or proof of independence.
7. **Evidence is not authority.** A calculation, a successful command, an agent vote or a waiver cannot establish physical performance.

## System boundaries

| Part | Owns | Must not do |
| --- | --- | --- |
| [`etrad`](../../service/README.md) | Drafts, decisions, evidence reports, library, stock, build records and grants | Execute project files or infer approval |
| [ETRA for Mac](../../mac/README.md) | The owner's independent review and recovery interface | Keep a second copy of engineering state |
| [T3 integration](../../integrations/t3/README.md) | The match between a conversation and its working copy | Define engineering validity |
| [Agent host](../../agents/README.md) | Provider calls and offline handoffs | Accept its own work |
| [Protected worker](../../worker/README.md) | One command in a disposable Linux VM | Receive the store or owner credentials |
| Native tools | CAD, schematic, firmware and simulation content | Change ETRA decisions |
| [`etra`](../../README.md#use-etra-in-a-git-repository) | The earlier Git register in `.engtrace/` | Share state with `etrad` |

The app, the T3 bridge and the agent tools all use the `etrad` command handlers. An engineering rule therefore has one implementation.

### Trust on a personal computer

**The service reports advisory access.** An unrestricted process under the owner account can open the store, change the registry or issue decisions. In 0.3.0, the operating system restricts specific managed processes. A separate working directory alone gives no such protection.

| Mechanism | What it limits | What it leaves open |
| --- | --- | --- |
| Agent grant (0.2.0) | Operations sent through that grant | Any shell that can reach `etrad` or the store |
| Worker VM (0.2.0) | One command in the guest | The session that started the command |
| T3 working copies (local trial) | Misplaced writes by managed turns and T3 terminals | The server, external editors, other server tools and the user account |
| [Managed T3 launcher](../../integrations/t3/isolation/etra-isolate) (0.3.0) | The macOS sandbox applies to the managed Codex process, terminal and their descendants. It limits writes to the assigned copy and private state. A read-only provider cannot edit the copy. | T3 server, bridge, owner commands, configured model service, allowed tool installations and any separate editor or shell |
| Separate service identity and owner channel (proposed) | Direct access to trusted state and owner actions | False input data and physical effects outside ETRA |

The launcher checks the assigned directory identity, sets private homes and removes inherited owner settings. The terminal has no network grant. The provider can contact the configured local Responses port. This service can read project context. Keep it trusted and check its own forwarding and logging policy.

The original design requires separation of the actual worker from trusted state and the owner channel. An early experiment showed that a restricted guest can do useful work. It also showed that an outer agent with a host shell can bypass that guest. Full protected use stays open under [V19](verification.md#v19) and [V30](acceptance.md#v30).

## One change through the system

The [sensor hub sample](../../service/examples/engineering/power/etra.json) uses fictional values. Three sensors share a 5 W supply. The estimate is 4.99 W, which includes 0.04 W of loss. An agent proposes a sensor that raises the total to 5.14 W.

| Step | Component | Result |
| --- | --- | --- |
| The owner states a goal and delegates a question. | C1, C7 | The words stay exact. The delegation has a stop rule and limits. |
| The agent starts from an exact save. | C2, C3 | It gets a brief and separate files. In the T3 trial, the conversation gets its own working copy. |
| The agent edits a file and the session stops. | C3 | A later scan or T3 preparation saves surviving edits and can mark them as interrupted. |
| ETRA compares the saves. | C4 | The estimate exceeds the limit. The impact path names the changed inputs. |
| A person reports a surprising observation. | C5 | The report opens a concern and blocks file checks in its scope. |
| The owner chooses the proposal anyway. | C1, C2 | Intent moves. The objection and violated limit remain. Earlier delegations end. |
| A technician fits a substitute on one unit. | C4, C5 | The local trial records that unit's difference and leaves its related evidence unresolved. The design does not change. |
| A later project has a matching case. | C6 | If the owner grants access, the lesson can move there. Local use needs a local decision. |
| The computer fails. | C8 | A backup restores saved history. Grants and working copies stay disconnected. |

The steps exist as separate operations. [Verification](verification.md) and [acceptance](acceptance.md) state which journeys have evidence.

<a id="c1"></a>
## C1. Owner decisions and project views

**Supports** [OWN-01](requirements.md#own-01), [OWN-02](requirements.md#own-02), [OWN-03](requirements.md#own-03), [OWN-04](requirements.md#own-04), [OWN-05](requirements.md#own-05) and [T3-01](requirements.md#t3-01).

**Chosen.** T3 is the first daily interface. The owner should keep the usual projects and conversations while ETRA works below them. The Mac app is a separate place to compare, decide, pause and recover. It works without T3 or an agent.

**Implemented.** In 0.2.0, the app shows intent, proposals, engineering results, evidence, agents and history. The owner can revise a goal, choose a save, leave a concern open, pause and undo. Every decision records a reason and the expected prior revision. See [owner decisions](../../service/docs/decisions.md).

**0.3.0.** The [Mac review](../../mac/README.md#review-a-save) adds search, imported revisions, dependency paths, impact and gaps. The [workshop views](../../mac/README.md#workshop) show bills, stock, orders and serial histories. Managed T3 supplies a brief and save notices. The earlier local trial lacked automatic context and left the editor and preview outside routing. The managed installation now limits access to those paths. It does not provide turn undo. [V28](acceptance.md#v28) remains partial.

**Why.** The owner already works in T3, so a second daily workspace would add effort. Decisions still need a path that survives a T3 failure. Engineering rules stay in `etrad` so that a T3 update cannot redefine a valid result. A view that only agents can operate was rejected.

**Limits.** Workshop review does not place orders or verify an installation. Grouped review of routine changes is proposed. The app does not embed in T3. A pause stops new authority but cannot confirm that a process stopped.

**Reconsider when** the owner misses a consequential change, must repeat known context or cannot finish a decision without a command prompt. Add another host after the T3 workflow proves useful.

<a id="c2"></a>
## C2. Project history and selections

**Supports** [HIS-01](requirements.md#his-01), [HIS-02](requirements.md#his-02), [HIS-03](requirements.md#his-03), [HIS-04](requirements.md#his-04), [HIS-05](requirements.md#his-05), [HIS-06](requirements.md#his-06), [HIS-07](requirements.md#his-07) and [OPS-02](requirements.md#ops-02).

**Chosen.** ETRA has its own engineering history. One selection can combine several repositories, uncommitted edits, cloud versions and physical evidence. A Git commit can identify one input. It cannot identify that whole combination.

**Implemented in 0.2.0.** Each project has one SQLite database and a store of whole files addressed by SHA-256. A checkpoint names a complete file manifest and its parent. A proposal can start from any retained checkpoint. File bytes become durable before the short transaction that commits the checkpoint and receipt. A crash can leave unused objects but no accepted reference to missing bytes.

An identical request returns its first receipt. A changed body under the same ID fails. A stale predecessor or decision revision also fails, and the draft survives. A three-way [merge](../../service/docs/recovery.md#merge-and-conflicts) reports conflicts and always requires a new engineering evaluation. Two safe changes can break a shared limit together.

**Current differences from the original design**

| Original design | Current behavior |
| --- | --- |
| A resident service watches for changes. | Each command opens the store, does one operation and exits. An exclusive lock allows one process at a time. |
| Typed objects and statements live in database relations. | Engineering facts live in the checkpoint's `etra.json`. Decisions, library entries and work have separate records. |
| A shared proposal can contain unresolved alternatives. | A merge reports conflicts and commits nothing until each path has a choice. |
| Queries separate effective time from recorded time. | Decisions keep their basis, revision and optional observation time. There is no general query across both times. |

### Targets for combining work

These outcomes remain proposed. The mechanism for each is open.

- **Unresolved proposal.** Agents can save and hand over a combination that still contains competing choices. Today those choices stay in separate drafts.
- **Selective composition.** The owner can keep one mounting pattern and leave the rest of a proposal. The result is a new candidate with its dependencies and unresolved links. Today a merge resolves only conflicting paths, one whole file at a time. An opaque CAD file may need the change to be made again in its native tool.
- **Shared working baseline.** Compatible, complete work can advance a common starting point within delegated scope. ETRA evaluates the combined result first and carries open findings forward. This never changes selected intent.
- **Conflict explanation.** ETRA shows a small set of choices that cannot hold together, with the rule and evidence behind each. It states what relaxing each limit would cost and what remains uncertain. It calls the set minimal only if a formal check proves that. The owner's limits stay in force.

**Alternatives.** Git as the primary history remains a fair comparison, because it can carry the same statements as files. It was not chosen because agents would still have to combine repositories, drafts and evidence. A new database engine was unnecessary. Ordering offline work by clock time was rejected because it can silently choose a winner.

**Limits.** ETRA cannot merge into a proposal with a managed working copy. It cannot delete one saved version or authenticate the store against its owner.

**Reconsider when** lock time or storage growth harms real work. Measure file checks first. Revisit these three differences only for a specific failure.

- Add a resident process if saves between commands are missed, or if the lock blocks concurrent work.
- Move facts into database relations if queries across saves are too slow, or if one-file edits conflict too often.
- Add queries across both times if a real question about past knowledge cannot be answered from the saved basis.

Consider chunked storage only if large CAD saves need it. Keep Git as the backend instead if a matched trial gives equal results with less maintenance.

### Two separate histories

`etra` and `etrad` do not synchronize their histories. The Git CLI keeps its records, commands and releases. The service can [read selected legacy records](../../service/docs/native.md#inventory-boundary) as evidence. It does not turn an old reviewer label, configuration or release into a current approval. Automatic conversion could create false authority.

<a id="c3"></a>
## C3. Workspaces and native tools

**Supports** [NAT-01](requirements.md#nat-01), [NAT-02](requirements.md#nat-02), [NAT-03](requirements.md#nat-03), [NAT-04](requirements.md#nat-04), [NAT-05](requirements.md#nat-05), [NAT-06](requirements.md#nat-06), [NAT-07](requirements.md#nat-07), [T3-02](requirements.md#t3-02), [T3-03](requirements.md#t3-03), [T3-04](requirements.md#t3-04), [MIG-01](requirements.md#mig-01) and [MIG-02](requirements.md#mig-02).

**Chosen.** Native tools edit ordinary files in a separate copy for each writer. ETRA captures bytes before it interprets them. Controls must not depend on an agent remembering to call an ETRA tool.

**Implemented in 0.2.0.** [Inventory](../../service/docs/native.md) reads a source without running project code. The owner selects files, and ETRA creates a copy without writing to the source. Later scans save surviving edits. Partial readers for KiCad, STEP, firmware, simulation and observation files report facts, dependencies and gaps. They do not run the tools.

ETRA tracks three separate facts. Availability says whether the bytes exist. Interpretation says whether a reader understands them. Correspondence says whether an export came from the selected source. A clean fit check on an old board export cannot support the current board.

**T3 writers.** The [bridge](../../integrations/t3/bridge/README.md) gives each bound conversation its own working copy before a turn or terminal starts. A new independent conversation starts from the checkpoint that the owner pinned with `bind`. The owner must bind again to change it. Existing conversations keep their files. A child starts from its parent's present files after ETRA saves them. T3 captures files when a turn ends or stops. The bridge can restore a missing folder from its last save. It refuses a substituted folder or a structurally damaged registry.

A hook alone cannot determine which folder T3 will restore. The [0.3.0 setup](../../integrations/t3/setup/README.md) patches a pinned server, registers an empty placeholder and checks the project against the registry and a separate required-project list. A persistent guard in T3 helps detect lost settings at restart. Managed turns use Codex on macOS. Rewind, managed Git worktrees and project setup scripts are disabled. The [earlier trial](acceptance.md#earlier-trial) used an in-memory T3 database. The [new trials](verification.md#prerelease) exercise a database on disk.

**Migration in 0.3.0.** The [owner tool](../../migration/README.md) records the reviewed inventory, selection and destinations. Permission to copy allows a draft and test restore. A separate transfer decision rechecks them and records authority for that selection in the session. It changes no OS permissions or T3 binding. Rollback captures and exports later work from the migration writer before detachment. It leaves the original intact. Other writers need separate recovery.

The [register reader](../../service/docs/native.md#inventory-boundary) retains historical revisions. When present, `selected_inputs` gives direct references without variant filters or board substitutions. Check the original configuration before treating a linked alternative as selected. Imported reviews grant no local approval.

**Native jobs in 0.3.0.** A [worker helper](../../qualification/native/README.md) stages declared inputs for one explicit program. It retains a run record, logs and named outputs. The worker supplies isolation. A zero exit cannot establish convergence, actual input coverage or physical performance. The owner must assess the run before binding an estimate into a model.

**Proposed.** New conversations start from the shared working baseline without a manual pin. ETRA observes saves as they happen. It can bring shared work back to a person's folder only when that folder is clean and no editor holds unsaved changes. If either fact is unknown, the update waits. The means of observation and the test for unsaved edits are not chosen.

**Limits.**

- The [earlier loss of settings](acceptance.md#v30) could route work to the original. The managed setup keeps the original out of T3. No bridge can recognize a previous binding if every record disappears. Follow [lost configuration recovery](../../integrations/t3/bridge/README.md#lost-configuration).
- A capture cannot recover an intermediate save that an editor already replaced.
- Two matching reads cannot prove that a tool finished a group of files.
- ETRA omits links, Git control data, some caches and names that look sensitive.
- There is no background recorder or hosted CAD connection. Linked CAD versions are unverified declarations.
- A firmware image digest cannot show which image a device runs.
- Migration copies selected working bytes. Git history, excluded paths and unsaved buffers require separate preservation. A session receipt cannot authenticate the owner.

**Reconsider when** a required fact or save boundary cannot be recovered from files. Add a tool plug-in only for that gap. If the T3 patch costs too much to maintain, first seek an equivalent host interface that fails closed. A mounted filesystem might reduce copies but would still need a reliable writer identity.

<a id="c4"></a>
## C4. Engineering relationships and calculation

**Supports** [ENG-01](requirements.md#eng-01), [ENG-02](requirements.md#eng-02), [ENG-03](requirements.md#eng-03), [ENG-04](requirements.md#eng-04), [ENG-05](requirements.md#eng-05), [ENG-06](requirements.md#eng-06), [ENG-07](requirements.md#eng-07), [ENG-08](requirements.md#eng-08), [ENG-09](requirements.md#eng-09), [ENG-10](requirements.md#eng-10), [MFG-01](requirements.md#mfg-01), [MFG-02](requirements.md#mfg-02) and [MFG-03](requirements.md#mfg-03).

**Chosen.** A definition, its position in an assembly and a physical unit are different things. Containment cannot loop. Physical feedback between systems can loop and may need a solver. Two claims that cite only each other provide no support.

An obligation states what must hold, for which modes, with which contributors and evidence. Requirements move down the assembly. Support moves up. The expected contributors stay separate from the evidence found, so a missing child cannot make its parent pass.

**Implemented in 0.2.0.** The [engineering evaluator](../../service/docs/engineering.md) reads `etra.json` from an exact checkpoint. It handles exact unit conversion, sums, differences, bounds, shared uncertainty, schedules and one reciprocal equation form. It keeps every admissible solution. It follows old and new links to show impact, and it reruns selectors when membership changes.

### Built-in calculations and custom models

| Approach | Decision |
| --- | --- |
| Track relationships only | Rejected as the whole solution. Each agent would have to repeat the engineering. |
| Build every discipline into ETRA | Rejected. Native tools and solvers already own that work. |
| Combine a small exact core with project models | Chosen. The core connects results. A project can add its own equations or simulation. |

A custom model declares its inputs, outputs, units, scope, neglected effects, environment, settings and files. A run records its status and exact basis. Failed and nonconverged runs stay visible. The evaluator does not execute the model or authenticate its run. The [worker](../../worker/README.md) can execute a script separately.

Coupled physics must run as one solver job with stated steps, tolerances and convergence checks. ETRA has no general co-simulation engine. If a CAD change has no declared link to a model input, an unchanged model output says nothing about that change. The link becomes an open question.

### From an idea to a design

**Chosen direction.** A design can start as a saved idea that binds nobody. Each stage narrows its roles, ranges and dependencies, and produces a provisional bill. Each element says why it is needed. A draft can keep a weak or missing reason. ETRA should flag it before permanent adoption. Each board revision has its own goal and an exact schematic.

**Implemented in part.** The separate Git CLI records [component roles](../records.md#inspect-an-electronic-position), critical ranges and [board revisions](../records.md#keep-a-physical-board-revision) with a goal. It also asks about [weak reasons](../reasoning.md). It never claims that an element is necessary. In the service, a checkpoint can hold estimated ranges and produce a planning bill. The service detects circular support, but has no dedicated record for design stages or board goals.

**Proposed next.** Follow one design through these stages in a service project, as [V35](acceptance.md#v35) describes. Use ordinary project records first. Add a dedicated format only if the trial shows that agents lose reasons or links.

**Relationships.** Declared and established links drive impact. Shared interfaces and undeclared reads create candidates. An investigation cue is optional and changes no result. A numeric urgency score was rejected because it could look like coverage. ETRA cannot promise to find every physical interaction.

**Bills.** A saved bill reproduces the plan at one checkpoint. The local trial adds a [current bill](../../service/docs/library.md#current-bill) that combines the same demand with counted stock, holds and recorded orders. It does not rewrite the saved bill or buy anything.

**Combined bill in 0.3.0.** The owner supplies [demand from one checkpoint per selected project](../../service/docs/library.md#combined-bill). The stock store adds fitted demand across the selected jobs, credits free stock once and rounds the uncovered quantity to packs. Holds and pending orders apply only to their own project and job. Conflicting item identities or offers can prevent a purchase estimate. The stock store cannot verify the supplied demand against another store. The owner must check the selection and omitted orders.

**Prices and evidence.** Newly computed design pins and model bases exclude supplier offers. A price change alone leaves evidence with these pins applicable, as [V32](acceptance.md#v32) requires. Two cases still depend on the price.

- A pin from 0.2.0 that included an offer needs an exact match. It becomes stale if the price changes. This [test](../../service/tests/engineering.rs) is `a_legacy_design_pin_including_an_offer_requires_an_exact_match`. [Convert old pins](../../service/docs/engineering.md#convert-legacy-pins-and-model-bases) before you change an offer.
- An explicit file dependency covers the whole file, including any prices in it.

**Reconsider when** several projects need the same unsupported equation, or a real coupled case needs automatic exchange between solvers. Extend the core only if a repeatable external model is insufficient.

<a id="c5"></a>
## C5. Evidence and protected decisions

**Supports** [EVD-01](requirements.md#evd-01), [EVD-02](requirements.md#evd-02), [EVD-03](requirements.md#evd-03), [EVD-04](requirements.md#evd-04), [TRU-01](requirements.md#tru-01), [TRU-02](requirements.md#tru-02), [T3-04](requirements.md#t3-04), [MFG-01](requirements.md#mfg-01) and [MFG-02](requirements.md#mfg-02).

**Chosen.** Each action has its own burden of proof. Saving needs recoverable content. Changing intent needs owner authority. Engineering credit needs applicable evidence. A release needs an exact candidate, purpose, current checks and authority.

ETRA asks three questions about an observation. Does it apply? Does it agree with the prediction? Does it meet the criterion? In the synthetic [timing example](../../service/examples/engineering/timing/etra.json), 105 to 111 ms meets a 120 ms limit and contradicts an 80 to 90 ms prediction. Both answers matter.

**Implemented in 0.2.0.** [Controlled evidence](../../service/docs/evidence.md) binds raw observations to a method, conditions, controls and files. It can compare an old and a proposed method on the same data. An open report blocks affected file checks and local releases.

**Engineering evidence and release are separate.** The service supports `source-review` and `restore` only. Both check retained files. A local release records that decision and sends nothing. Every result withholds physical credit. ETRA rejects a manufacturing or performance release.

### Learning from a physical surprise

The first report can arrive before its cause or raw data is known. Keep the observation, the failed prediction and competing explanations. Check the fixture and measurement point before changing the design. A corrected method needs its own reference and counterexample. The lesson then enters the project library with its scope. A test of one unit does not establish the modified design.

### Build record

The [build record](../../service/docs/manufacturing.md) is in the local trial. It pins serial numbers to a saved plan. It records installed, substituted, empty, unlisted and unobserved positions with a source and time. A later record leaves the earlier one intact. ETRA leaves related trials unresolved after a relevant difference or later rework. A dependency path alone does not order a retest.

In 0.3.0, the owner can list batches and inspect a specific record version against the retained plan. Restoring the planned part later cannot establish what was present at the time of a trial.

The ledger does not change the design or the installation entries that bind a trial in `etra.json`. It is also separate from inventory. An installation does not consume stock, and a delivery does not prove installation. One automatic transaction was not chosen because the two facts can have different sources, times and errors. The consequence is that the owner records stock use separately.

**Alternatives.** One pass or fail state was rejected because it hides the reason. A checklist cannot serve as approval. A stricter rule can be wrong, so it needs the same review as a weaker rule. ETRA does not require one firmware readback method for every device.

**Limits.** ETRA cannot verify an independent reviewer, protect method adoption or authenticate a measurement. The build record trusts the owner's source. Protected engineering release is proposed.

**Reconsider when** a qualified owner channel and evaluator can support a narrower release purpose. Join installation and stock use if repeated double entry causes errors, but keep both receipts.

<a id="c6"></a>
## C6. Project and personal libraries

**Supports** [LIB-01](requirements.md#lib-01), [LIB-02](requirements.md#lib-02), [LIB-03](requirements.md#lib-03), [LIB-04](requirements.md#lib-04), [TRU-03](requirements.md#tru-03), [MFG-03](requirements.md#mfg-03) and [MFG-04](requirements.md#mfg-04).

**Chosen.** Every project owns an editable library. It can work alone and keep the exact methods it uses. A personal library is optional. It holds a judgment that belongs to several projects, such as a limited equivalence between two methods. A search index cannot preserve that judgment.

**Implemented in 0.2.0.** The [library](../../service/docs/library.md) stores revisions, adoption, local bindings, corrections and dispositions. A personal library is another ordinary `etrad` store with no special access. Search and transfer are off until the owner grants each one. A copied entry stays available without its source. A correction asks for a local assessment and never edits a local fork.

A similar project produces a lead. An obligation needs an adopted rule and a matching local scope. Unknown conditions remain a question.

**Privacy.** Today, a project is outside discovery until the owner grants access. The target adds automatic search among permitted projects, and the owner can take a project out. Leaving stops future exchange. It cannot remove a copy that another project already adopted. Public sharing is off. A later opt-in is only a possibility and has no design.

### Proposed curation

An agent saves a lesson in its project first. It should generalize the lesson only after a second use, or if the finding is consequential or could overturn a decision elsewhere. The result can link equivalents, narrow a scope or keep a disagreement. The originals and their exceptions stay.

One object can have roles in several domains. A motor can have mechanical, thermal and electrical roles together. An extension states its scope, a positive example, a counterexample and its relation to existing terms. A matching name alone does not prove the same meaning.

Agents make routine library edits within their delegation. The owner decides a change to a goal or accepted risk. If an agent changes the method that judges its own design, the result under the old method stays visible.

The service already stores revisions, scopes and links. These triggers and escalation rules have no automatic enforcement.

**Shared stock.** One personal store acts as the stock authority. A reservation holds all its lines or none. After a restore, stock writes stop until the owner retires the former writer and recovers the authority.

**Recovery order.** Recovery opens some writes before the holders are reconciled. The owner can then record a count, settle a hold or record a refund on a known order. New reservations and orders wait until the receipts of every holder are supplied. A reservation also needs a count of its lot from after recovery. The earlier trial did not check restored orders at reservation. In 0.3.0, a restored pending order that still needs confirmation blocks a reservation for that lot, even when the order belongs to a different project. See [V34](acceptance.md#v34).

**Orders.** The local trial adds [orders, partial receipts, refunds and corrections](../../service/docs/library.md#orders-and-receipts). A delivery notice is not stock, and its units stay pending. Confirmed units enter the balance once. If a later count already includes them, ETRA does not add them again.

Pending units can reduce a suggested purchase for their own job. A count at or after the delivery notice might already include those units. ETRA then withholds the suggestion until the owner confirms or rejects the delivery. It also withholds the suggestion for a missing current count, a restored order that nobody confirmed, or an order whose job, location or unit does not match. ETRA cannot see an order that nobody recorded.

**Alternatives.** A mandatory global library would let a distant edit affect a project and would add setup. Search alone would lose shared judgments. A public catalogue has no current need. Separate stock counts in each project would promise the same part twice.

**Limits.** Discovery and correction delivery run only on request. Automatic search across permitted projects is proposed. ETRA has no supplier connection, accounting or factory schedule.

**Reconsider when** real reuse misses relevant work or creates too many false leads. If another inventory system becomes necessary, make one system the stock authority and exchange receipts.

<a id="c7"></a>
## C7. Agent supervision

**Supports** [RUN-01](requirements.md#run-01), [RUN-02](requirements.md#run-02), [RUN-03](requirements.md#run-03), [RUN-04](requirements.md#run-04), [RUN-05](requirements.md#run-05), [RUN-06](requirements.md#run-06), [T3-01](requirements.md#t3-01) and [T3-02](requirements.md#t3-02).

**Chosen.** ETRA owns questions, authority, limits and results. A host runs the worker. A model's completion message ends an attempt. It does not prove that the goal was met.

Work follows a goal, not the length of an issue list. Before work starts, an agent should identify the next useful result, why it matters now, the least costly credible check and the stop condition. A deferred issue stays open. The current worker can plan routine steps. A fresh agent can compare choices when work competes for a scarce resource or changes a shared assumption.

| Delegation mode | It ends when |
| --- | --- |
| `assess` | Each question has an accepted answer. The project can remain unresolved. |
| `alternatives` | Each question has an accepted result. The owner still chooses. |
| `pursue` | The owner accepts the goal as met, or a limit or blocker stops the work. |

**Implemented in 0.2.0.** The [agent service](../../agents/README.md) handles briefs, claims, leases, grants, blocked questions and late results. It detects exact duplicates and permits explicit alternatives and reviews. A new goal, selection, pause or undo revokes earlier delegations. Late output stays on its original basis and cannot be accepted. A worker can propose more work and renew its lease within the delegation. It cannot raise its own budget, attempt limit or end time.

Before a paid call, the host reserves the maximum declared cost. A lost reply leaves the effect unknown and the reservation held. ETRA does not resend it. Authority, process state and external effects stay separate because one can end before another.

The local trial shows a new agent the concerns from both inputs of a merge. Text outside its permitted scope stays withheld.

**Automatic context in 0.3.0.** A normal managed T3 turn gets a [brief](../../service/docs/brief.md) from the current save and the conversation's comparison base. The bridge uses a bounded part of the prompt to focus the query. A child inherits the comparison base. The service ranks matches and distinguishes the owner's goal and intent from quoted project text. It follows changes through old and new recorded links. The result can omit work and miss unrecorded dependencies. Check the cited files and gaps before relying on it.

**Proposed response to change.** An established effect can withdraw the authority that depends on it. A suspected link first prompts a check of whether the work still applies. Suspicion alone does not cancel work. Unaffected results stay usable.

**Alternatives.** A permanent lead agent was deferred. It can catch slow drift but adds coordination and can keep a wrong interpretation. Fully independent selection lets a worker justify its own extra budget. An automatic agent for every issue would create busywork.

**Limits.** There is no scheduler or background process. `agent.next` handles one delegation and does not judge engineering priority. The included OpenAI and Anthropic adapters have not made a live call. T3 conversations do not automatically become ETRA delegations.

**Reconsider when** controlled trials compare temporary planning, a continuing lead and independent selection with equal total resources. Keep a lead only where it finds consequential drift that the simpler approach misses.

<a id="c8"></a>
## C8. Installation, recovery and scale

**Supports** [OPS-01](requirements.md#ops-01), [OPS-03](requirements.md#ops-03), [OPS-04](requirements.md#ops-04), [OPS-05](requirements.md#ops-05), [MIG-02](requirements.md#mig-02), [T3-03](requirements.md#t3-03) and [MFG-04](requirements.md#mfg-04).

**Chosen.** One owner can install and use ETRA on a local computer without an account, hosted service or second running machine. A separate backup copy is still necessary after disk loss.

**Implemented in 0.2.0.** Archives include both command line tools and the agent tools. Mac archives also include the app. [Backup](../../service/docs/recovery.md) takes a consistent database snapshot, copies every referenced object and verifies the result. Restore builds a new folder. It ends grants, disconnects working copies and marks unsettled effects as unknown.

A restored project has a new authority identity. ETRA cannot stop the original from running, so the owner must use only one. There is no automatic failover. An offline exchange creates a proposal and grants no authority.

**Failure behavior**

| Failure | Required response |
| --- | --- |
| Interrupted save | Keep the last receipt and reconcile the files that remain. |
| Lost command reply | Repeat the same request with the same ID. |
| Missing or damaged object | Stop dependent use and restore the actual bytes. |
| T3 project list and registry disagree | Stop managed work. The patched server does this. Keep the list independent of the registry. |
| T3 settings lost | Stop and restore the matching launch settings, project database, required list and registry. The 0.3.0 installation checks them before work. Losing every binding record can defeat detection. See [V30](acceptance.md#v30). |
| Unknown external effect | Keep the reservation and check the original action. |
| Restored stock authority | Stop stock writes until the former writer is retired and the authority is recovered. Then block new reservations and orders until every holder is reconciled. A reservation also needs a current count of its lot. |
| Restored pending order not confirmed | Withhold the affected purchase suggestion. Block new reservations of that lot until the owner checks the order. |

**Limits.** Backups are manual and unencrypted. The T3 home, migration session and separate stock store each need a matching backup. A restored project needs a fresh binding. The app has no Apple notarization. Full power-loss recovery and a clean-machine upgrade remain open. Never downgrade a store in place. Follow the [update and recovery procedure](../install.md#update-and-recover).

`etrad` has no persistent query index. The large [scale exercise](../scale.md) measures the separate Git CLI and does not qualify the service. An index would be disposable and tied to its exact inputs. It could never decide freshness by itself.

**Reconsider when** measured user actions miss an agreed target, or a recovery trial loses acknowledged work. Test complete actions before adding an index, a resident service or another storage layer.

## Decisions that need evidence next

| Decision | Evidence that can settle it |
| --- | --- |
| Can T3 remain the normal interface? | The [daily workflow](acceptance.md#v28) and [concurrent recovery](acceptance.md#v29) with live agents on disposable copies |
| Can ETRA enforce owner decisions? | The [boundary case](acceptance.md#v30) with the same tools and permissions used for real work |
| Can a mixed project adopt ETRA safely? | A reversible [migration trial](acceptance.md#v31) that accounts for every omitted item |
| Do build and stock records reduce work? | Real use of [build history](acceptance.md#v32), [demand](acceptance.md#v33) and [receipts](acceptance.md#v34) without duplicate entry errors |
| Does ETRA reduce the owner's burden? | A matched comparison with ordinary files and search in [T09](verification.md#t09) |

The [roadmap](roadmap.md) owns the order of this work. A result can change an approach here without weakening the requirement it was meant to meet.
