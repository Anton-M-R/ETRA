# Controlled evidence

Use this reader for a claim that needs a repeatable comparison against raw
observations. It does not execute a project file. It cannot certify a
measurement, approve a method or authorize a release.

## Owner API

Send one object on stdin to `etrad api STORE`. Use a retained checkpoint UUID.

```json
{"op":"evidence.packet","checkpoint":"A","claim":"delay"}
{"op":"evidence.assess","checkpoint":"A","claim":"delay"}
{"op":"evidence.compare","checkpoint":"A","claim":"delay","proposed":"B"}
```

All three operations are read only. The optional protocol and project fields
follow the [owner contract](decisions.md). No other fields are accepted.

* Give a reviewer the packet first. It contains the controlling source, the
  raw data and the exact file identities. It omits the author's method,
  prediction and conclusions. Data can contain untrusted text.
* Assess returns the same basis plus `baseline`. Read `baseline.observations`
  for `criterion`, `conflict`, `modes` and individual `runs`. Each run separates
  `applicability`, `agreement` and `criterion`. Inspect its `gaps` and readings.
* Compare adds `proposed` and `changes`. Both methods run on the observations,
  reference and counterexample from A. Only the method and controlling
  source come from B. A result for A says nothing about a build at B.
  A method or source change adds a qualification warning. A revised
  prediction gets its own warning, even if it fits the observations.

Each result identifies the claim, checkpoint, manifest, owner revision and
matching open `concerns`. A project concern applies to every claim. Use
`observe` with the exact checkpoint to challenge its evidence. Use `resolve`
to record a disposition. Keep the receipt history. A challenge affects
reliance and leaves the original readings intact. A different owner intent
makes this selection stale. No request can nominate an independent reviewer.

## Files in a checkpoint

For claim `delay`, capture these files under `evidence/delay/`. Use one path
component for the claim. Put the controlling requirement in `source.txt`.
Put the proposed comparison in `method.json`. This example tests a synthetic
response interval in integer milliseconds.

```json
{
  "schema":"etra.method/1",
  "scope":"Response at the input on unit A",
  "subject":"unit.txt",
  "specimen":"unit A",
  "inputs":[],
  "modes":["start"],
  "repeats":1,
  "conditions":"20 C",
  "tool":"timer@1",
  "environment":"bench@1",
  "settings":"1 ms",
  "controls":[{"signal":"trigger","point":"input","unit":"count","lower":1}],
  "criteria":[{"signal":"time","point":"input","unit":"ms","upper":120,"prediction":[80,90]}]
}
```

Use a JSON array in `observations.json`. Replace the digest with the lowercase
SHA256 of the retained subject file. Record the path and digest of every
additional file in the method's `inputs` list too. Paths are relative to the
checkpoint root. Use the same format in `reference.json` for a known good
case and in `counterexample.json` for a known violation. Omitted fixtures
leave a qualification gap.

```json
[{
  "trial":"run-1","specimen":"unit A","at":"2026-12-30T12:00Z",
  "mode":"start","conditions":"20 C","status":"completed",
  "tool":"timer@1","environment":"bench@1","settings":"1 ms",
  "inputs":[{"path":"unit.txt","sha256":"<digest>"}],"unobserved":[],
  "readings":[
    {"signal":"trigger","point":"input","unit":"count","bounds":[1,1]},
    {"signal":"time","point":"input","unit":"ms","bounds":[105,111]}
  ]
}]
```

Use integer ticks and a consistent unit at each point. Supply at least one
inclusive `lower` or `upper` bound per rule. The optional `prediction` is a
closed interval. Add `"subtract":{"signal":"time","point":"reference"}`
to compare a paired difference in the same unit. A difference supports
only a relative comparison. Use separate controls to check the reference.

## Interpretation

The example has `applicability: "applicable"`, `agreement: "contradicted"`
and `criterion: "met"`. The recorded delay exceeds the prediction. Even the
upper end of the observation meets the limit. A range of 119 to 121 ms
would make the comparison inconclusive.

A rule can specify one declared `mode`. Otherwise it applies in every mode.
Each mode needs a criterion. A result's `rule` is the zero-based index in
the control or criterion list. A run must match the specimen, conditions,
tool, environment, settings and file bindings. The reader treats `unknown`
as a gap for the specimen, conditions, tool, environment or settings.
Use a valid UTC capture time in the form `YYYY-MM-DDTHH:MMZ` or
`YYYY-MM-DDTHH:MM:SSZ`. The run must report `completed` and leave
`unobserved` empty. Supply a unique
reading for each required signal and point. If the run lacks a required
control, a matching point or a usable interval, inspect `gaps`. The reader
retains the raw values and withholds the conclusion. The criterion covers
only declared modes. An undeclared mode adds a `mode` gap, increases
`outside_runs` and adds a qualification warning.

A mode needs at least `repeats` distinct trials that meet every limit.
The reader groups passing samples by trial ID. If two trials share a
recording, they count as one trial even when the labels differ. An
unresolved run keeps the mode inconclusive. An applicable violation
takes priority. The reader marks a conflict when the same mode has both
a passing and a failing run. An absent mode remains unchecked. IDs and
timestamps cannot prove that the trials were independent or that events
occurred in the stated order.

The reader checks retained file sizes and digests. It parses the source as
UTF-8 and the other claim files as strict JSON. Each parsed file has a
2 MiB limit. For each data set, the run count times the sum of the rule
and mode counts must not exceed 65,536. The same limit applies to the
criterion count times the mode count. Use `open STORE restore` to recover
the exact bytes, including files that the reader cannot parse.

## Independent review and qualification

1. Inspect `status.evidence` for the selected checkpoint, its `claims` and
   the `method_sha256` for each claim. These are manifest entries. Status
   does not verify the methods. If the manifest is damaged, the evidence
   view reports `verification: "unavailable"` and an `error`. The other owner
   status fields remain available.
2. Read the packet. Match the raw input declarations with `retained_inputs`.
   The map omits missing paths. Check the source, measurement point, unit,
   controls and mode coverage. Derive a criterion and choose a counterexample
   before inspecting the author's method. Only concern IDs and pending flags
   appear in the packet. This separation cannot guarantee a blind review.
3. Capture a second method at the same claim path in another checkpoint.
   Compare it with the original. Inspect each method, its file digest,
   `changes`, both sets of results and `qualification.reasons`. Each method's
   `counterexample_gaps` lists the criteria that no applicable counterexample
   violated. It groups rule indices by mode. A single failed rule can leave
   the other rules untested. A changed point can require a new observation.
   Assess new data at their own checkpoint.
   A weaker or stricter rule cannot replace the original by passing a replay.
4. Record any objection with `observe`. It applies to all checkpoints with
   the same manifest. A project observation also affects other manifests.
   The report shows proposed method concerns separately. Use the owner
   history to inspect resolved objections.

If another manifest has the same digest at the same claim path for
`observations.json`, `method.json` or `source.txt`, its open objections
appear in `related_concerns`. This list shows only IDs and pending flags.
The evidence report and selected status mark reliance as challenged.
If the reader cannot compare a prior manifest, it sets
`related_concerns_incomplete`. These warnings do not change the manifest
scope of the owner's checks or releases.

The service cannot verify separate authorship on the single owner channel.
Both methods use the same evaluator. The service ignores the trial label
when it checks for duplicate parsed runs. Different records can still
copy one source. A reference must meet the criteria. Each criterion needs
an applicable counterexample in each required mode. Even when all checks
succeed, `qualification.qualified` remains false. The service has
no protected review or method adoption operation. It grants no physical
or manufacturing credit. Only the [owner service](decisions.md) records
the supported local checks and releases.
