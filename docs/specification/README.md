# ETRA product specification

ETRA should let one owner direct agents in any engineering field without having to remember every dependency. The owner states a goal and sets limits. Agents explore designs, challenge assumptions and check their work in native tools. The aim is for a fresh agent to make a useful contribution within minutes from a short prompt, without the previous conversation.

**Draft for review, 31 December 2026.** The owner requested this consolidation. The 0.3.0 prerelease implements part of the design. Acceptance of the full requirements remains open.

Start with the [0.3.0 milestone matrix](roadmap.md#milestones) and [recorded runs](verification.md#prerelease). Use the [owner walkthrough](../testing.md#disposable-project) on a disposable copy. The published [v0.2.0](https://github.com/Anton-M-R/ETRA/releases/tag/v0.2.0) prerelease and the [earlier trial](acceptance.md#earlier-trial) at `83def41` have their own results. Do not apply those results to a newer build.

| Document | What to look for |
| --- | --- |
| [Requirements](requirements.md) | Owner needs, proposed requirements and links to their tests |
| [Architecture](architecture.md) | Design decisions, implemented features and proposals |
| [Verification](verification.md) | Test conditions, evidence and gaps in the original cases and added trials |
| [Acceptance](acceptance.md) | Cases for daily T3 work, migration, design, builds and stock |
| [Roadmap](roadmap.md) | Prerelease milestones, remaining gaps, the next owner trial and release criteria |

## What the owner should experience

The target is to open an ordinary T3 project and start or resume a conversation. ETRA should keep its engineering history by default, even when agents edit files directly. The 0.3.0 trial uses a [separate managed installation](../../integrations/t3/setup/README.md). The [Mac app](../../mac/README.md) supports review, decisions and recovery without T3 or an agent.

In [V31](acceptance.md#v31), one request should produce a migration plan. The [owner tool](../../migration/README.md) lets the owner approve a specific copy. Only after a verified restore can the owner choose to transfer authority to ETRA. Refusing either step leaves the original project authoritative.

For each subsystem, agents should establish what it must do, how well it must work and what limits apply. They should start a provisional bill of materials with the first design choices and justify each part as the design matures. The owner should rarely need to repeat a fact or review a routine draft.

Agents should follow known dependencies, look for missing ones and explain which checks still apply. When a prototype reveals a missed interaction, keep the lesson in the project's library. Years later, a new agent should be able to recover the records of what went into a unit, why it differed from the plan and what remained unknown.

### One change from question to decision

You ask in T3, “Will the smaller enclosure fit now that we moved the connector?” An agent recovers the rejected enclosure and the original clearance objection. Another proposes a cable route. After an interruption, a fresh agent checks the two changes together. The connector clears, but the cable bends too tightly. You choose the smaller enclosure as intent so work on the cable can continue. The conflict stays open. The last checked design and earlier build records stay intact.

## How to use this specification

The owner's latest explicit decision governs the work it covers. The owner can deliberately choose inconsistent intent or withdraw a requirement. Neither action approves a design or automatically selects an earlier alternative.

For a new assignment, identify the requested result, authority and stopping condition. Start at the [owner needs](requirements.md#n1). Follow the relevant requirement to its design and cases. For example, [OWN-01](requirements.md#own-01) links the owner's words to [decision controls](architecture.md#c1) and [withdrawal of a requirement](verification.md#v04). Check the cited revision and evidence before assuming a capability exists. For work inside a project, use the [agent guide](../agent-guidance.md).

Keep each requirement in [requirements.md](requirements.md). Preserve its ID when it changes. Record the decision, date and reason. Check the affected design and cases. Tie new results to the tested revision. Keep open choices in the roadmap. A proposal or a test plan grants no authority to act.

## Where the decisions came from

These titles identify the original discussions and studies. The public software uses the [MIT license](../../LICENSE). Private project files, evidence and discussions remain under their owners' control.

| Date | Source | What changed |
| --- | --- | --- |
| 30 Dec 2026 | *ETRA architecture discussion* and *Versioning engineering decisions and their evidence* | The later proposal gave ETRA control of engineering history. Git revisions became inputs to a design. |
| 30 Dec 2026 | *How ETRA could carry engineering knowledge between projects* and *Project libraries and autonomous engineering in ETRA* | Editable project libraries took priority over shared definitions. Reuse stays private. Investigation reminders became optional. |
| 31 Dec 2026 | *ETRA specification 01* and *ETRA detailed technical design 01* | The requirements, architecture and verification programme established the original IDs. The technical design added proposed contracts and stress tests. |
| 31 Dec 2026 | *Independent requirements review*, *Planning exercise 01* and *How ETRA agents could choose engineering work* | Handoffs need a stopping condition. An assessment can end while the project still has open work. |
| 31 Dec 2026 | *ETRA experiment 01. Can a restricted worker do useful engineering?* and *ETRA 0.2.0 validation* | The isolation trial covered individual commands. The prerelease left owner validation and independent recovery open. |
| 31 Dec 2026 | Integration studies 01 to 03, *ETRA inside existing projects*, *T3 as the daily interface for ETRA* and *ETRA in T3 and the first workshop trial* | Failed restores challenged the use of folder setup alone. The studies proposed checks for T3 recovery, builds and stock. |
| 31 Dec 2026 | Owner direction on daily work and project adoption | T3 became the default target for daily work. The separate app keeps review and recovery. The [migration proposal](acceptance.md#v31) separates consent to copy from the decision to transfer authority after a verified restore. |
