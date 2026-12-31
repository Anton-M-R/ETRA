# ETRA product requirements

A solo owner describes an engineering outcome. Agents can start from an idea or an existing design. They work in native tools, compare alternatives and check the effects across disciplines. A fresh agent can continue without the old conversation. The owner can see what changed, what remains uncertain and which decisions need attention.

The owner should be able to change a design without listing its known dependencies again. A prototype can reveal an interaction that no model predicted. ETRA must keep the observation, question affected conclusions and carry the lesson into later work. No check can establish that every physical interaction is known.

## Owner direction

Use T3 Code first for everyday conversations and work. Keep visual review, owner decisions and recovery available independently of T3. Support different agent providers over time. Let an owner bring an existing project into ETRA with one request and review the proposed scope before the switch.

The owner can explore incompatible alternatives, withdraw a requirement and keep a direction with open issues. Each project has its own editable library. Reuse stays private. An optional prompt can suggest an investigation. The owner need not maintain a task list or resolve every open question.

### Owner needs

These are the outcomes behind the requirements. Each need has one stable ID.

| ID | Owner need |
| --- | --- |
| <a id="n1"></a>N1 | State a goal once. Let agents carry the work while the owner retains control of requirements, tradeoffs and authority. |
| <a id="n2"></a>N2 | Explore competing and nested changes freely. Keep inconsistent work visible and recover earlier choices, including the reasons for rejection. |
| <a id="n3"></a>N3 | Keep the parts of a complex system connected across disciplines. Find affected work without relying on the owner’s memory. |
| <a id="n4"></a>N4 | Use native engineering tools and existing projects. An agent’s choice of editor or interface must not decide whether controls apply. |
| <a id="n5"></a>N5 | Distinguish intent, prediction, verification, release and physical reality. Preserve the basis for consequential decisions. |
| <a id="n6"></a>N6 | Let each project develop its own knowledge. Reuse relevant lessons privately without silently changing another project. |
| <a id="n7"></a>N7 | Coordinate independent agents across providers. Preserve work across interruption and stop when further action would be unproductive. |
| <a id="n8"></a>N8 | Provide a working personal environment that remains usable at project scale, offline where possible and through failures and upgrades. |
| <a id="n9"></a>N9 | Know what to prepare, what each unit contains and which tests still apply. Use the same stock and order records across projects without counting parts twice. |
| <a id="n10"></a>N10 | Keep familiar projects, conversations and tools. Start, interrupt and resume daily work without managing copies by hand. Review and recover work even if T3 is unavailable. |

## Terms

| Term | Meaning |
| --- | --- |
| Goal and assignment | A goal states the outcome the owner wants. An assignment defines a result, limits and a stopping condition within that goal. The assignment can end while the goal remains open. |
| Selection | The exact revisions used together, including any omissions or unresolved choices. A checked selection names the checks it passed, their scope and their limits. Its conclusions can later come into question. |
| Proposal | An independently retained candidate with one or more exact parents. Another proposal can start from it. |
| Shared work and intent | Shared work is the common starting design for further edits. Intent is the direction the owner or a delegate has chosen. Either can contain unresolved issues. Advancing shared work grants no approval. |
| Definition, occurrence and unit | A definition describes a design. An occurrence is one use of it in an assembly. A unit is an individual physical item. |
| Evidence and verdict | Evidence is a retained observation or result. A verdict states what the evidence establishes for a claim. A waiver permits a defined exception without changing the evidence or verdict. |
| Release and as built | A release is an authorized publication of an exact selection for a stated purpose. The as-built record describes observations of identified units. Either can exist without the other. |
| Working copy and checkpoint | A working copy holds editable files. A checkpoint records the exact state ETRA captured, including any gaps. |
| Acknowledged capture | ETRA has confirmed durable storage of a specific revision. It can be partial. A save overwritten before observation may be lost. A backup has its own receipt and recovery point. |
| Protected operation | The actual worker can affect trusted state, policy, verification or owner approval only through authorized operations. Unrestricted access to those resources makes the controls advisory. |

## Status and scope

The numbered requirements below are proposals for acceptance of the full product. Each is mandatory within this proposal. They imply neither owner approval nor support in a particular build. The [milestone matrix](roadmap.md#milestones) maps the 0.3.0 implementation and its gaps to the cases. A narrower prerelease scope leaves the requirements unchanged.

Each row links to its primary owner need, the lead [architecture component](architecture.md) and each applicable case. The [verification cases and additional trials](verification.md) and [acceptance cases](acceptance.md) describe how to test the requirements. A link gives no test result.

The proposed scope includes KiCad, mechanical CAD, firmware from source through build, simulations, bench results, joint bills of materials and multiple providers. The design must accommodate other disciplines. A project used for a trial defines no special product type.

## Functional requirements

### Owner decisions

| ID | ETRA must meet this requirement | Need | Lead | Cases |
| --- | --- | --- | --- | --- |
| <a id="own-01"></a>OWN-01 | Preserve the owner’s original words and revisions. Show interpretations, unresolved ambiguity, assumptions, preferences and mandatory requirements separately. Only an authorized decision can change an agreed limit. | [N1](#n1) | [C1](architecture.md#c1) | [V04](verification.md#v04) [V21](verification.md#v21) [T01](verification.md#t01) |
| <a id="own-02"></a>OWN-02 | Show the current answer, uncertainty, selection, evidence scope and last refresh. Identify the assigned result, why it matters now, what would end the assignment, the next useful action and who may choose it. Flag decisions reserved for the owner. | [N1](#n1) | [C1](architecture.md#c1) | [V21](verification.md#v21) [V26](verification.md#v26) [T04](verification.md#t04) [T09](verification.md#t09) |
| <a id="own-03"></a>OWN-03 | Let the owner compare alternatives visually, inspect sources, change or withdraw a goal or requirement, pause work and undo a decision. Preview the consequences. Keep these controls and recovery available without T3, an active agent, record IDs or a command prompt. | [N1](#n1) | [C1](architecture.md#c1) | [V04](verification.md#v04) [V17](verification.md#v17) [V21](verification.md#v21) [T03](verification.md#t03) |
| <a id="own-04"></a>OWN-04 | Group routine effects by cause and count. Let the owner inspect every item. Before a batch action, expose changes to goals, limits, methods and verdicts, critical gaps, disputed evidence, uncertain approvals and irreversible effects. Block bulk confirmation if coverage is unknown. | [N1](#n1) | [C1](architecture.md#c1) | [V15](verification.md#v15) [V21](verification.md#v21) [T03](verification.md#t03) [T09](verification.md#t09) |
| <a id="own-05"></a>OWN-05 | Show shared work, selected intent, the last combination that passed named checks, exact releases and observations of built units separately. Show absent states and later challenges explicitly. | [N5](#n5) | [C1](architecture.md#c1) | [V01](verification.md#v01) [V05](verification.md#v05) [V21](verification.md#v21) [T03](verification.md#t03) |

### History and concurrent work

| ID | ETRA must meet this requirement | Need | Lead | Cases |
| --- | --- | --- | --- | --- |
| <a id="his-01"></a>HIS-01 | Give each object a permanent identity and each statement revision its own address. Record source, author or unknown attribution, scope, premises and reasons to reopen a decision. Show gaps in the reasoning. | [N2](#n2) | [C2](architecture.md#c2) | [V03](verification.md#v03) [V05](verification.md#v05) [V06](verification.md#v06) [T10](verification.md#t10) |
| <a id="his-02"></a>HIS-02 | Start a proposal from any retained selection, including another proposal. List its parents, siblings, descendants and differences from both its base and current intent. Keep it separate until selected. | [N2](#n2) | [C2](architecture.md#c2) | [V03](verification.md#v03) [V04](verification.md#v04) [T03](verification.md#t03) |
| <a id="his-03"></a>HIS-03 | Combine selected contributions across proposals and repositories. Keep both sides of each unresolved conflict in the new proposal, including files the system cannot interpret. Carry relevant findings from all parents. Reassess the combined design even when edits affect different records. | [N2](#n2) | [C2](architecture.md#c2) | [V03](verification.md#v03) [V24](verification.md#v24) [T08](verification.md#t08) |
| <a id="his-04"></a>HIS-04 | Allow an authorized change of intent with open engineering issues. Show affected decisions, rejected options, choices that lost their justification and remaining objections. Removing one objection never selects an alternative or grants verification credit. | [N2](#n2) | [C2](architecture.md#c2) | [V04](verification.md#v04) [V05](verification.md#v05) [T03](verification.md#t03) |
| <a id="his-05"></a>HIS-05 | Undo by creating a successor with selected earlier choices. Retain later independent edits, observations and competing proposals. Identify ambiguous reversals and physical actions that cannot be undone. | [N2](#n2) | [C2](architecture.md#c2) | [V03](verification.md#v03) [V04](verification.md#v04) [V21](verification.md#v21) [T10](verification.md#t10) |
| <a id="his-06"></a>HIS-06 | Reconstruct a decision with the information available then. Assess it separately with later corrections. Track when each statement applied and when it became known to each relevant selection. | [N5](#n5) | [C2](architecture.md#c2) | [V05](verification.md#v05) [V14](verification.md#v14) [T02](verification.md#t02) [T03](verification.md#t03) |
| <a id="his-07"></a>HIS-07 | Exchange revisions and missing content without choosing a winner by arrival order. Distinguish an unavailable dependency from a deletion and a partial capture from a complete selection. | [N2](#n2) | [C2](architecture.md#c2) | [V02](verification.md#v02) [V03](verification.md#v03) [V27](verification.md#v27) [T10](verification.md#t10) |

### Native engineering work

| ID | ETRA must meet this requirement | Need | Lead | Cases |
| --- | --- | --- | --- | --- |
| <a id="nat-01"></a>NAT-01 | Inventory an existing project without running its code or writing to it. Account for native sources, existing trace records, local differences, unknown formats, exclusions and missing items. Support incremental adoption and state what remains outside coverage. | [N4](#n4) | [C3](architecture.md#c3) | [V01](verification.md#v01) [V26](verification.md#v26) [T09](verification.md#t09) [T10](verification.md#t10) |
| <a id="nat-02"></a>NAT-02 | Give concurrent human and agent writers isolated copies. Try to capture each observable save automatically. Retain the exact bytes of acknowledged saves. Reconcile surviving edits at restart, handoff and before verification, even without notifications, client calls or a launcher. | [N4](#n4) | [C3](architecture.md#c3) | [V02](verification.md#v02) [V16](verification.md#v16) [V20](verification.md#v20) [T05](verification.md#t05) |
| <a id="nat-03"></a>NAT-03 | Preserve direct edits to generated files before regeneration. Record native format, reader capability, linked revisions, units, coordinate frames and export provenance. Mark unknown or mixed inputs and withhold affected conclusions. | [N4](#n4) | [C3](architecture.md#c3) | [V02](verification.md#v02) [V11](verification.md#v11) [V24](verification.md#v24) [T05](verification.md#t05) |
| <a id="nat-04"></a>NAT-04 | Relate schematic and board occurrences to mechanical and electrical interfaces and released exports. Compare actual patterns in the correct frames. Preserve uncertainty about feature identity after reordering or renaming. | [N4](#n4) | [C3](architecture.md#c3) | [V10](verification.md#v10) [V11](verification.md#v11) [T05](verification.md#t05) |
| <a id="nat-05"></a>NAT-05 | Support local and hosted parametric assemblies through exact sources, configurations, placements and resolved links. Distinguish a retained neutral export, an editable native model and a reproducible build. | [N4](#n4) | [C3](architecture.md#c3) | [V11](verification.md#v11) [V24](verification.md#v24) [T05](verification.md#t05) |
| <a id="nat-06"></a>NAT-06 | Trace the firmware repository revision, local changes, dependencies, target, toolchain and configuration to the built image. Require separate evidence of deployment on an identified unit. | [N4](#n4) | [C3](architecture.md#c3) | [V12](verification.md#v12) [T05](verification.md#t05) |
| <a id="nat-07"></a>NAT-07 | Bind simulations and instrument observations to actual inputs, method, environment, tool settings, run status, raw results and limits of interpretation. Record unobserved inputs explicitly. | [N4](#n4) | [C3](architecture.md#c3) | [V12](verification.md#v12) [V13](verification.md#v13) [V25](verification.md#v25) [T02](verification.md#t02) |

### Adopting an existing project

| ID | ETRA must meet this requirement | Need | Lead | Cases |
| --- | --- | --- | --- | --- |
| <a id="mig-01"></a>MIG-01 | From one request, let an agent inventory the project without changing it and propose what to adopt. Include nested repositories, loose files, local edits, sensitive exclusions and gaps. Obtain owner consent for the exact scope and destination before copying. Stop if the inventory changes. | [N10](#n10) | [C3](architecture.md#c3) | [V31](acceptance.md#v31) |
| <a id="mig-02"></a>MIG-02 | Stage a separate draft for review. Retain the original bytes, provenance and links. Flag conflicts on reimport. Imported approvals remain historical. Verify a restore against the source. Then transfer authority only if the owner explicitly accepts the transfer. This decision is separate from consent to copy. Cancellation or refusal leaves the original authoritative. Hand off the working copy and gaps. Allow cancellation, export, detachment and rollback without writing to the original or losing later work. | [N10](#n10) | [C3](architecture.md#c3) | [V31](acceptance.md#v31) |

### Daily work in T3 Code

| ID | ETRA must meet this requirement | Need | Lead | Cases |
| --- | --- | --- | --- | --- |
| <a id="t3-01"></a>T3-01 | Keep the usual project, conversations, editor paths and normal start and resume actions. Supply relevant work, differences from intent, constraints and open decisions without special prompts or manual folder selection. Use the assigned files for edits, terminals, previews and undo in projects with or without Git. Leave unmanaged projects unchanged. | [N10](#n10) | [C1](architecture.md#c1) | [V28](acceptance.md#v28) |
| <a id="t3-02"></a>T3-02 | Give each independent writer an isolated copy of its exact starting selection before its first tool runs. Capture the parent’s latest files on disk for a child that continues its work. Preserve concurrent alternatives. Defer updates that could overwrite human edits, including unsaved work. | [N10](#n10) | [C3](architecture.md#c3) | [V29](acceptance.md#v29) |
| <a id="t3-03"></a>T3-03 | Capture surviving changes, including in-scope ignored and binary files, even without ETRA tool calls. On interruption, restart or provider change, recover the same work and conversation. Show incomplete saves, failures, exclusions, the last receipt and how to resume. Keep partial work distinct from a complete checkpoint. | [N10](#n10) | [C3](architecture.md#c3) | [V29](acceptance.md#v29) [V30](acceptance.md#v30) |

### Engineering reasoning and change

| ID | ETRA must meet this requirement | Need | Lead | Cases |
| --- | --- | --- | --- | --- |
| <a id="eng-01"></a>ENG-01 | Distinguish each definition, assembly occurrence and physical unit. Preserve identity through changes of role or placement. Reject containment cycles in a resolved assembly. Allow feedback through interfaces. | [N3](#n3) | [C4](architecture.md#c4) | [V06](verification.md#v06) [V08](verification.md#v08) [V12](verification.md#v12) [T08](verification.md#t08) |
| <a id="eng-02"></a>ENG-02 | Trace requirements through any assembly depth to functions, allocations, interfaces and intended checks. Establish support for a parent requirement from all contributors, combination rules, margins and relevant modes. Show missing obligations. | [N3](#n3) | [C4](architecture.md#c4) | [V03](verification.md#v03) [V06](verification.md#v06) [V07](verification.md#v07) [V22](verification.md#v22) [T01](verification.md#t01) [T08](verification.md#t08) |
| <a id="eng-03"></a>ENG-03 | When a premise or set membership changes or disappears, update affected claims, calculations, files, tests, bills, proposals and investigations. Include previously empty sets. Show the causal path. Reuse existing results only after establishing applicability separately for the computation and its conclusion. | [N3](#n3) | [C4](architecture.md#c4) | [V04](verification.md#v04) [V10](verification.md#v10) [V11](verification.md#v11) [V22](verification.md#v22) [T03](verification.md#t03) [T08](verification.md#t08) |
| <a id="eng-04"></a>ENG-04 | Use typed quantities, units, reference points, tolerances, operating modes and time bases. Distinguish allocations, assumptions, estimates, bounds and measurements. Carry shared uncertainties without counting them twice. Require defensible bounds for worst-case claims and an agreed risk criterion for statistical acceptance. | [N3](#n3) | [C4](architecture.md#c4) | [V07](verification.md#v07) [V13](verification.md#v13) [V25](verification.md#v25) [T01](verification.md#t01) |
| <a id="eng-05"></a>ENG-05 | Support project-specific physical models and solvers. Evaluate coupled models with explicit solution criteria. Withhold unsupported conclusions if solutions disagree, accuracy is inadequate or the justification is circular. Resolve a bound when every admissible value gives the same answer. | [N3](#n3) | [C4](architecture.md#c4) | [V07](verification.md#v07) [V13](verification.md#v13) [T02](verification.md#t02) |
| <a id="eng-06"></a>ENG-06 | Produce a consolidated bill of materials for an exact configuration. Separate fitted demand, alternatives, spares, tooling, purchases, observed stock and reservations. Retain the contributing positions, prices, currency, pack rules and unresolved costs. | [N3](#n3) | [C4](architecture.md#c4) | [V08](verification.md#v08) [V22](verification.md#v22) [T07](verification.md#t07) |
| <a id="eng-07"></a>ENG-07 | Find possible dependencies from native data, observed inputs, shared interfaces, unexpected results and agent investigations. Distinguish established links, hypotheses and scoped dismissals. Revisit a dismissal when its premise changes. | [N3](#n3) | [C4](architecture.md#c4) | [V09](verification.md#v09) [V10](verification.md#v10) [V14](verification.md#v14) [V25](verification.md#v25) [T02](verification.md#t02) [T08](verification.md#t08) |
| <a id="eng-08"></a>ENG-08 | Allow an investigation of missing relationships on demand. Limit a periodic suggestion to one optional line with a reason. Skipping it has no effect on acceptance and starts no work. | [N3](#n3) | [C4](architecture.md#c4) | [V09](verification.md#v09) [V18](verification.md#v18) [V21](verification.md#v21) [T04](verification.md#t04) |
| <a id="eng-09"></a>ENG-09 | Record each subsystem’s own functional needs, quality goals and constraints. Ask why each element is necessary. Allow unknowns in drafts. Before adopting an element permanently, flag weak reasons, duplication and missing or obsolete evidence. | [N3](#n3) | [C4](architecture.md#c4) | [V35](acceptance.md#v35) |
| <a id="eng-10"></a>ENG-10 | Develop a versioned, nonbinding idea into a detailed design. For a schematic, track component roles, estimated ranges and dependencies. Derive critical limits and retain their basis. Keep a provisional bill at each stage. Trace each PCB revision to its optimization goal, exact schematic and drawings. Apply the same progression to CAD constraints and other disciplines. | [N3](#n3) | [C4](architecture.md#c4) | [V35](acceptance.md#v35) |

### Evidence, learning and release

| ID | ETRA must meet this requirement | Need | Lead | Cases |
| --- | --- | --- | --- | --- |
| <a id="evd-01"></a>EVD-01 | Assess each claim independently, even when one result supports several claims. Show separately whether evidence applies, whether observation agrees with prediction and whether the criterion is met. Distinguish contradiction, inconclusive evidence, unchecked scope and stale results. Retain conflicting observations and flag relevant pending reports even before the raw data arrive. | [N5](#n5) | [C5](architecture.md#c5) | [V05](verification.md#v05) [V10](verification.md#v10) [V13](verification.md#v13) [T02](verification.md#t02) [T03](verification.md#t03) |
| <a id="evd-02"></a>EVD-02 | Bind every verdict to the exact subjects, method, policy, evidence, conditions and selection. A file match, successful command, agent vote, simulation or waiver alone cannot establish physical performance. | [N5](#n5) | [C5](architecture.md#c5) | [V12](verification.md#v12) [V13](verification.md#v13) [V15](verification.md#v15) [V25](verification.md#v25) [T02](verification.md#t02) [T05](verification.md#t05) |
| <a id="evd-03"></a>EVD-03 | Require independent evaluation of consequential claims and changes to acceptance methods, stricter or looser. A successor continuing the author’s work cannot supply independent review. Distinguish independent analysis from copies of one source. Compare both verdicts on common evidence where applicable. Otherwise explain the gap and qualify the new method on independent references. Keep challenges and counterexamples. | [N5](#n5) | [C5](architecture.md#c5) | [V13](verification.md#v13) [V15](verification.md#v15) [V19](verification.md#v19) [T06](verification.md#t06) |
| <a id="evd-04"></a>EVD-04 | Release only an exact, retained candidate for an explicit purpose with the required checks and valid authority. Record exceptions and uncovered scope. A relevant pending report blocks unsupported release. A later correction must flag current reliance without rewriting the release. | [N5](#n5) | [C5](architecture.md#c5) | [V05](verification.md#v05) [V15](verification.md#v15) [V19](verification.md#v19) [V20](verification.md#v20) [T03](verification.md#t03) [T05](verification.md#t05) |

When a prototype contradicts a prediction, keep the raw observations and competing explanations. Check whether the fixture could hide or create the effect. Define controls, independent repetitions, stop conditions and what each outcome changes before proposing a trial. If the result warrants a revision, keep the failed variant and seek an independent retest. Preserve the lesson with its scope, trigger, evidence and counterexamples. A cause can remain unknown.

### Project knowledge and private reuse

| ID | ETRA must meet this requirement | Need | Lead | Cases |
| --- | --- | --- | --- | --- |
| <a id="lib-01"></a>LIB-01 | Provide a versioned, independently editable library per project. Let agents combine roles and define quantities, methods, obligations and failure cases for objects and combinations without changing the core. Keep experimental rules separate from adopted checks. Retain scoped lessons from failures, even with no known cause. | [N6](#n6) | [C6](architecture.md#c6) | [V06](verification.md#v06) [V14](verification.md#v14) [V15](verification.md#v15) [T02](verification.md#t02) |
| <a id="lib-02"></a>LIB-02 | Search permitted projects automatically for prior work. Let the owner disable discovery per project. This stops future exchange with that project and preserves previously adopted copies. Retain relied-on methods, source revisions, scope, counterexamples and available supporting material locally. Bind assumptions to the new project and check them again. | [N6](#n6) | [C6](architecture.md#c6) | [V09](verification.md#v09) [V14](verification.md#v14) [V27](verification.md#v27) [T02](verification.md#t02) [T07](verification.md#t07) |
| <a id="lib-03"></a>LIB-03 | Let an agent keep an item local, propose a generalization, link equivalents within scope or preserve disagreement. Retain cross-project judgments through search rebuilds. Apply adopted rules to matching local uses. | [N6](#n6) | [C6](architecture.md#c6) | [V14](verification.md#v14) [V15](verification.md#v15) [T06](verification.md#t06) [T07](verification.md#t07) |
| <a id="lib-04"></a>LIB-04 | Route corrections to known users of a result and other matching configurations, even without an existing link. Respect local variants and decisions. Show the search boundary, offline gaps and unresolved relevance. Preserve valid observations. | [N6](#n6) | [C6](architecture.md#c6) | [V05](verification.md#v05) [V14](verification.md#v14) [V27](verification.md#v27) [T02](verification.md#t02) [T07](verification.md#t07) |

### Agent execution and handoff

| ID | ETRA must meet this requirement | Need | Lead | Cases |
| --- | --- | --- | --- | --- |
| <a id="run-01"></a>RUN-01 | Derive work from an active goal, even with no issue list. Before assignment, give a fresh agent the objective, authority, base revision, constraints, recent work, evidence gaps, next useful check and stopping rule. Separate owner instructions from prior advice. Aim for a safe, useful contribution within minutes of a short prompt without prior chat. | [N7](#n7) | [C7](architecture.md#c7) | [V16](verification.md#v16) [V18](verification.md#v18) [V26](verification.md#v26) [T01](verification.md#t01) [T04](verification.md#t04) |
| <a id="run-02"></a>RUN-02 | Support assignments and handoffs across distinct providers. Record the requested and reported provider and model, capabilities, attempt and outcome. Never silently substitute a requested model or report uncertain delivery as confirmed. | [N7](#n7) | [C7](architecture.md#c7) | [V16](verification.md#v16) [V17](verification.md#v17) [T04](verification.md#t04) [T05](verification.md#t05) |
| <a id="run-03"></a>RUN-03 | Coordinate time-limited claims on a question and approach. Prevent accidental duplicate active assignments under one authority. Allow explicit alternatives and independent review. Resume interrupted work from retained state. | [N7](#n7) | [C7](architecture.md#c7) | [V03](verification.md#v03) [V16](verification.md#v16) [V18](verification.md#v18) [T04](verification.md#t04) [T05](verification.md#t05) |
| <a id="run-04"></a>RUN-04 | Limit automatic work and planning by scope, budget and time. Workers cannot extend their own allocations. Extensions require fresh justification and authorization. After failure, pursue useful alternatives within the grant. Stop at the assigned result, supersession, exhaustion or a named blocker. Reopen blocked work only on a relevant change. Resume the wider goal only under an explicit plan. Open issues alone never start work. | [N7](#n7) | [C7](architecture.md#c7) | [V17](verification.md#v17) [V18](verification.md#v18) [V26](verification.md#v26) [T04](verification.md#t04) |
| <a id="run-05"></a>RUN-05 | On intervention, revoke affected authority before accepting late results. Report revocation, actual process state and pending effects separately. Retain late output on its original basis. Require current authority for a new action. | [N7](#n7) | [C7](architecture.md#c7) | [V16](verification.md#v16) [V17](verification.md#v17) [V19](verification.md#v19) [T03](verification.md#t03) [T05](verification.md#t05) |
| <a id="run-06"></a>RUN-06 | Reserve bounded external costs before dispatch. Preserve uncertain actions and reservations across restart. Reconcile or obtain a new authorized decision covering the risk before retrying an action with an unknown outcome. | [N7](#n7) | [C7](architecture.md#c7) | [V17](verification.md#v17) [T07](verification.md#t07) |

The time in [RUN-01](#run-01) is a usability goal without a fixed deadline. From an empty project, the agent can compare alternatives, estimate a first bound, identify interfaces and prepare a native proposal with a check that distinguishes the options. Keep any proposed threshold separate from the owner’s limits. Reversible drafts within delegated scope need no routine owner review.

Identify the next observable result, what it could change and what waiting could cost. Prefer the least costly credible action. Keep a reason and a trigger for deferred work. Deferral changes no requirement, hold, verdict or approval. For advice alone, stop with an answer or a precise account of the missing evidence, even with resources left. For a continuing goal, reconsider useful alternatives within the remaining authority. Update known consequences even while agent work is paused.

### Manufacturing and shared stock

| ID | ETRA must meet this requirement | Need | Lead | Cases |
| --- | --- | --- | --- | --- |
| <a id="mfg-01"></a>MFG-01 | Pin each build to its planned revision. Compare planned and observed parts by serial number and position. Record the source and time. Include the lot when known. Allow batch confirmation with explicit exceptions. Distinguish unobserved, deliberately empty, matched, substituted and unidentified parts. Keep the history through rework and design changes. | [N9](#n9) | [C5](architecture.md#c5) | [V32](acceptance.md#v32) |
| <a id="mfg-02"></a>MFG-02 | After substitution or rework, identify affected checks and explain which evidence still applies to each unit and joint test. Preserve independent results. A price change alone cannot invalidate a physical test. A dependency path alone cannot require a retest. A later inspection cannot prove what was fitted during a trial. | [N9](#n9) | [C5](architecture.md#c5) | [V32](acceptance.md#v32) |
| <a id="mfg-03"></a>MFG-03 | Combine demand across jobs and projects. Keep the saved bill alongside a dated current bill. Use one shared stock record for counts, location, units, consumption and reservations. Keep unknown counts distinct from zero. Recheck availability before reserving. Prevent double allocation and round to packs after aggregation. Withhold purchase quantities when availability is unresolved. | [N9](#n9) | [C6](architecture.md#c6) | [V33](acceptance.md#v33) |
| <a id="mfg-04"></a>MFG-04 | Link each order line to the jobs it covers. Distinguish physical shortages from demand covered by pending orders. Track notices, partial receipts, mismatches, refunds and corrections with sources. Count only confirmed receipts, once. Refunds reopen uncovered demand. Preserve correction history and flag unknown coverage. After recovery, reconcile counts, orders and reservations before committing stock. | [N9](#n9) | [C6](architecture.md#c6) | [V33](acceptance.md#v33) [V34](acceptance.md#v34) |

## Protection requirements

| ID | ETRA must meet this requirement | Need | Lead | Cases |
| --- | --- | --- | --- | --- |
| <a id="tru-01"></a>TRU-01 | Apply the same selection and verification rules to native edits, graphical actions, API, CLI and MCP requests. In protected operation, prevent workers from approving their own work, changing protected policy, overwriting history or acting as the owner. | [N4](#n4) | [C5](architecture.md#c5) | [V02](verification.md#v02) [V15](verification.md#v15) [V19](verification.md#v19) [T05](verification.md#t05) |
| <a id="tru-02"></a>TRU-02 | Show actual protection. Refuse protected claims if a worker can write trusted state or control the approval session. Identify who authorized each action, for whom, within which limits, for what purpose and whether the authorization is still current. | [N5](#n5) | [C5](architecture.md#c5) | [V17](verification.md#v17) [V19](verification.md#v19) [V21](verification.md#v21) [T05](verification.md#t05) |
| <a id="tru-03"></a>TRU-03 | Restrict search, transfer, exports and provider context to authorized data. Keep public sharing off by default. An option to enable public sharing by explicit consent is outside the current scope. Report inaccessible information without revealing restricted material. | [N6](#n6) | [C6](architecture.md#c6) | [V16](verification.md#v16) [V27](verification.md#v27) [T07](verification.md#t07) |
| <a id="t3-04"></a>T3-04 | Stop writes if the project, writer, copy, base or permissions cannot be verified. Recheck on resume and provider change. Never fall back to the original, an empty folder or a substitute. Enforce the actual worker’s permissions across providers, terminals, editors, child tasks and other tools. Prompts and working directories alone provide no protection. | [N10](#n10) | [C5](architecture.md#c5) | [V30](acceptance.md#v30) |

## Operating requirements

| ID | ETRA must meet this requirement | Need | Lead | Cases |
| --- | --- | --- | --- | --- |
| <a id="ops-01"></a>OPS-01 | Install and open a project on a clean supported machine without a shared network service. Allow offline local review, drafts and available checks. Show unavailable external capabilities and the last synchronization. | [N8](#n8) | [C8](architecture.md#c8) | [V23](verification.md#v23) [V26](verification.md#v26) [V27](verification.md#v27) [T10](verification.md#t10) |
| <a id="ops-02"></a>OPS-02 | Preserve acknowledged revisions through process interruption. Commit a protected selection only against its expected predecessor, current authority and relevant premises. Recheck the basis for verification or release separately from intent. A retry of the same request cannot create a second decision. | [N8](#n8) | [C2](architecture.md#c2) | [V03](verification.md#v03) [V17](verification.md#v17) [V20](verification.md#v20) [T03](verification.md#t03) |
| <a id="ops-03"></a>OPS-03 | Export and restore a self-contained project to a declared recovery point. Verify retained bytes and history. List missing external capabilities. Expire live grants and reconcile shared obligations. Preserve earlier releases through upgrades and rollback. Keep newer work retrievable. | [N8](#n8) | [C8](architecture.md#c8) | [V20](verification.md#v20) [V23](verification.md#v23) [V27](verification.md#v27) [T07](verification.md#t07) [T10](verification.md#t10) |
| <a id="ops-04"></a>OPS-04 | Return consistent results on the large fixture under concurrent activity. Report slow or incomplete work without silently truncating the answer. Rebuild derived indexes without changing engineering history or verdicts. | [N8](#n8) | [C8](architecture.md#c8) | [V21](verification.md#v21) [V22](verification.md#v22) [T08](verification.md#t08) |
| <a id="ops-05"></a>OPS-05 | Demonstrate the full owner and agent workflow on independent copies of the controller and machine reference projects. Include direct native edits, interrupted handoff, selective verification, owner intervention and restore. Repeat from raw sources without prepared links. Also start from an empty project and test learning from a prototype. | [N8](#n8) | [C8](architecture.md#c8) | [V26](verification.md#v26) [T01](verification.md#t01) [T02](verification.md#t02) [T05](verification.md#t05) [T09](verification.md#t09) |

## Assumptions and open choices

The reference setting is one owner on a local computer. Ordinary local work should require no public catalogue, hosted ETRA service or second computer running continuously. Recovery after device loss assumes a separate, verified backup. A hosted CAD model may still need vendor access for editing. Identify those dependencies for each project.

The reference host for the proposed trials is a Mac with Apple silicon. The storage engine, isolation mechanism, provider versions and performance targets are design or trial choices. Declare mandatory tools and supported operations before qualification. A missing mandatory capability keeps readiness open. A missing optional capability limits the claim for that operation. No confidence score or productivity multiplier establishes success.

The specification grants no permission to migrate a project, buy parts, publish or share data, operate hardware or run a physical trial. A planning result or a product test cannot approve an engineering design. Accounting, supplier order execution and factory scheduling are outside this scope.
