# Record a build

Use `etrad api STORE` or `Project::api` with owner access. An agent needs access to this owner interface. A worker grant does not give that access.

A batch pins an existing checkpoint. It does not follow a proposal head. The [engineering model](engineering.md#assembly-and-dependencies) at that checkpoint supplies the positions and planned item IDs. Recording an observation leaves the design, its bill, stock and owner decisions unchanged. Every response sets `physical_credit` to `false`.

## Try five boards

Run this example at the repository root with Rust and `jq`. It keeps only the two heater positions on each synthetic board. The [service test](../tests/manufacturing.rs) also covers the other 60 surface-mount placements, 35 leads, individual trials and a joint trial.

```sh
set -eu
cargo build --locked --manifest-path service/Cargo.toml
etrad="$PWD/service/target/debug/etrad"
demo="$(mktemp -d)"
cd -P "$demo"
pwd
mkdir design
cat > design/etra.json <<'JSON'
{
  "schema":"etra.engineering/1",
  "definitions":{"board":{},"heater":{"parts":{"standard":1}}},
  "occurrences":{
    "card":{"definition":"board"},
    "H1":{"definition":"heater","parent":"card"},
    "H2":{"definition":"heater","parent":"card"}
  },
  "items":{
    "standard":{"unit":"each","location":"lab"},
    "alternate":{"unit":"each","location":"lab"}
  }
}
JSON
"$etrad" create history
plan=$("$etrad" open history capture sensor design --request-id plan-1 | jq -er .checkpoint)
jq -n --arg checkpoint "$plan" '{
  op:"manufacturing.create",request_id:"new-1",batch:"pilot",checkpoint:$checkpoint,
  units:{SN1:"card",SN2:"card",SN3:"card",SN4:"card",SN5:"card"}
}' | "$etrad" api history

"$etrad" api history <<'JSON'
{
  "op":"manufacturing.record","request_id":"assembly-1","batch":"pilot","expected_version":0,
  "source":"assembly sheet 7","at":"2026-12-01T10:15Z","confirm_plan":true,
  "lots":{"standard":"A","alternate":"B"},
  "observations":{"SN5":{
    "H1":{"state":"installed","item":"alternate"},
    "H2":{"state":"installed","item":"alternate"}
  }}
}
JSON
echo '{"op":"manufacturing.inspect","batch":"pilot"}' | "$etrad" api history |
  jq '.units | map_values(.positions.H1)'
```

SN1 through SN4 match the plan. SN5 has the alternate item at both positions. The example has no linked checks or observations, so evidence applicability remains unresolved.

## Bind the plan

`manufacturing.create` requires a new batch name, a checkpoint UUID and a nonempty `units` map. Each key is a serial number unique in this project. Its value is an occurrence ID. Several serials can use the same design subtree. If the checkpoint has an active installation for a serial, the chosen subtree must include that installation.

The service verifies the retained model and files. You can record only fitted positions in the chosen subtree. This excludes extra positions, spares and alternatives. Each position must identify one item with quantity one. Give the two heaters separate occurrence IDs even if they share a definition. A grouped quantity cannot identify the part that changed. Missing design pins, ambiguous positions and subtrees without fitted items block creation.

## Confirm installations and record changes

Creation returns version 0. Every position starts unobserved. Each `manufacturing.record` requires the batch, its `expected_version`, a nonempty `source` and an observation time `at` in UTC. Use `YYYY-MM-DDTHH:MMZ` or `YYYY-MM-DDTHH:MM:SSZ`. The time cannot go backwards at a position.

Set `confirm_plan` to `true` only for the first record and only if the source confirms all positions except the listed observations. Otherwise omit it. Without this confirmation, the service changes only the listed positions. Use the actual occurrence IDs as keys under each serial.

| Observation | Result |
| --- | --- |
| `{"state":"installed","item":"alternate","lot":"B"}` | Compare the actual item ID with the planned ID. Report `matched` or `substituted`. |
| `{"state":"unlisted","description":"marking X42","lot":"B"}` | A part was present without a known item ID in the plan. Retain the description and flag the difference. |
| `{"state":"empty"}` | No part was installed at this position. |
| `{"state":"unobserved"}` | The record gives no installation information for this position. |

For `installed`, use an ID in the pinned model's `items` map. This includes substitutes absent from the fitted bill. For `unlisted`, supply a nonempty description. The actual item ID stays null.

A lot is an observed label. The optional `lots` map supplies a default per item ID for this request. An unused default is an error. Omit `lot` to use the default if present. Set `"lot":null` to record an unknown lot even when a default exists. An explicit lot label overrides the default.

For example, record an inspection of two positions without changing the others.

```json
{
  "op":"manufacturing.record","request_id":"inspection-2","batch":"pilot","expected_version":1,
  "source":"bench log 8","at":"2026-12-02T09:00Z",
  "observations":{"SN5":{"H1":{"state":"empty"},"H2":{"state":"unobserved"}}}
}
```

Each write needs a fresh `request_id` across manufacturing operations in this store. An identical retry returns the original receipt. Changing the body under that ID gives `request_mismatch`. A stale version gives `batch_version_changed`. Inspect the current batch before submitting a revised record. A rejected request changes no positions.

## Compare against the pinned plan

Use `{"op":"manufacturing.list"}` to find the batches in this store. It returns `batches` in creation order, each with `batch`, `checkpoint` and the latest `version`.

Use `{"op":"manufacturing.inspect","batch":"pilot"}` for the latest record. Add `"version":1` to read the first confirmation after later edits. The result names the checkpoint and manifest. Each unit lists the planned and actual item, state and lot by position. A recorded position includes the source, time and request ID of its last observation.

`affected_checks` maps each engineering check to the positions that need review. The service follows dependencies from a position and its enclosing assemblies up to the unit root. This includes checks that use an assembly quantity. Sharing a parent alone does not implicate a sibling position. The result also includes checks whose evidence needs review. A dependency path alone cannot order a retest.

`evidence` lists the checkpoint trials that name this serial and a subject in its subtree. Read `checkpoint_applicability` for the original assessment. A position is relevant if it is at, above or below a tested subject, or if it affects the trial's check on that unit. A joint trial includes all its subjects, even on other units. Subjects outside the batch appear in `missing_subjects`. A shared check alone cannot link an unrelated trial to a unit.

Each trial lists relevant positions that differ, lack confirmation or have a record later than `captured_at`. The last group also appears in `after_trial`. A later inspection or a swap back to the planned item cannot establish what was installed during the trial.

A trial shows `unchanged` only if it was applicable in the checkpoint, every subject is present and all relevant records matched the plan at or before capture. Otherwise its applicability is `unresolved`. The unit also remains unresolved if any position differs, any trial is unresolved or no trial links to the unit. This comparison cannot prove installation continuity, verify the source, qualify a substitute or authorize a release.
