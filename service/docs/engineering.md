# Engineering checks in a checkpoint

Put [etra.json](../examples/engineering/power/etra.json) at the root of the captured tree.
Use `{"op":"engineering","checkpoint":"…","previous":"…"}` with the service API.
The service accepts a root model of up to 2 MiB. It verifies both checkpoints and rejects duplicate JSON keys.
Omit `previous` for one selection. Compare two selections to see the impact of additions, edits and removals.

The Rust entry point is `etrad::engineering::evaluate(&input)`. It consumes
`{"document": <parsed etra.json>, "files": {"path": "lowercase SHA256"}, "previous": {"document": …, "files": …}}`.
The caller supplies actual checkpoint file hashes. The evaluator reads no files and runs no commands.
Only `"schema":"etra.engineering/1"` is supported. All sections are optional maps keyed by unique project ID.
The smallest document contains just the schema. It gives an uncovered scope finding.

The report has `findings` (an array with `title`, `severity`, `subject` and `reason`),
`occurrences`, `checks`, `assessments`, `runs`, `uncovered`, `bill`, `dependencies`, `lessons`, `impact`
and an optional one-line `investigation`. Read `checks[check_id].modes[mode]` for contributors,
bounds and a `criterion` of `met`, `violated` or `unresolved`. A comparison applies only to its stated basis.
Every report is advisory. It never grants physical credit, changes a decision, holds stock or issues an order.

## Try the examples

From the repository root, build the service and capture a synthetic project in a temporary directory.
Keep the store outside the project. The command captures the whole example directory.

```sh
export CARGO_TARGET_DIR="$PWD/target/etrad"
cargo build --manifest-path service/Cargo.toml --locked
etrad="$CARGO_TARGET_DIR/debug/etrad"
store="$(mktemp -d)/store"
"$etrad" create "$store"
save=$("$etrad" open "$store" capture baseline service/examples/engineering/power --request-id power-1)
base=$(printf '%s' "$save" | jq -er .checkpoint)
jq -n --arg checkpoint "$base" '{op:"engineering",checkpoint:$checkpoint}' |
    "$etrad" api "$store" | jq '{checks,findings}'
```

The allocation totals 6 W and violates the 5 W budget. The estimate totals 4.99 W.
Change the loss from `"0.04"` to `"0.06"` in a scratch copy to get 5.01 W.
Replace its `value` with `"min":"0"` to model an unknown nonnegative loss. The estimate then has no finite upper bound.

Capture [timing](../examples/engineering/timing/etra.json) with its CSV file for a comparison against a trace.
Capture [workshop](../examples/engineering/workshop/etra.json) for a joint bill. Use a distinct proposal and request ID for each example.

## Assembly and dependencies

IDs are nonempty strings. Reserve `file:` for checkpoint paths and `$` for derived results.
Give a changed method, installation or imported source a distinct revision ID. The checkpoint preserves the entire selection.
Unknown sections, fields, versions, duplicate IDs across sections and containment cycles cause an error.
Missing premises and unsupported calculations appear in the report.

* A `definitions` entry can declare a `revision`, a list of `roles` and a `parts` map from item ID to positive integer quantity.
  An `occurrences` entry binds one `definition` to an optional `parent` occurrence. Omit the parent for a root.
  Specify each installed position once. Reuse the definition at any position. A position adds its own roles.
  Its optional `modes` list restricts participation along the whole subtree. An empty list adds no restriction.
* Each current or historical `installations` entry gives `unit`, `occurrence`, `configuration` and `at`.
  Close an earlier entry with `ended` before assigning the unit or position again.
  Use UTC times in `YYYY-MM-DDTHH:MMZ` or `YYYY-MM-DDTHH:MM:SSZ` format.
  A measurement must occur at or after installation. An ended installation cannot support the current configuration.
* Definitions, occurrences, quantities, checks and generic `records` take a `uses` list of premise IDs.
  Reference a file as `file:relative/path`. A generic record requires a `kind`, such as `function`, `proposal`, `claim` or `test`.
  Keep rejected alternatives in this graph when their grounds matter.
  A file dependency tracks edits. It cannot verify a value transcribed from the file.
* `dependencies` maps each input to its consumers. `impact` lists a shortest `path` for each changed cause and reachable consumer.
  The evaluator compares raw file hashes and typed records separately.
  If only an item's `offer` changes, the report lists the item and its effect on `$bill` when the bill uses it.
  If a legacy pin binds that offer, the report also traces the change to the trial or run and its consumers.
  It walks both graphs to include removed links. It recomputes all selectors, including empty ones.
  The report always includes direct changes. It limits the propagated paths to 100,000 ID references in total.
  If `impact_truncated` is true, use `dependencies` in both selections to trace omitted paths.
  Cycles in premises supply no support. Use shared interfaces to describe physical feedback.

## Quantities and checks

A `quantities` entry has a project-defined `kind`, a `mode`, a `unit` and a `basis`.
Choose `allocation`, `estimate`, `assumption`, `bound` or `measurement`.
An optional `subject` identifies an occurrence or a definition.
Use decimal strings for a point `value` or one or both bounds `min` and `max`.
An omitted bound is unbounded. Add signed `errors` coefficients keyed by uncertainty origin.
Each variable spans −1 to +1. The same key denotes the same variable everywhere in a calculation.
For example, subtracting 8 mm from 10 mm cancels a shared `"errors":{"zero":"1"}` on both readings.

Use the same kind, basis, `reference`, `statistic`, `clock` and string map of `conditions` on each check and its inputs.
Omitted scope fields match only omitted or empty equivalents.
Use `include_kinds` on a sum to declare required additive terms such as a loss. Each mode must supply every listed kind.
Use `modes` for the required cases. Supply at least one inclusive `upper` or `lower` threshold.
An optional nonnegative `reserve` reduces the upper threshold. A negative upper margin means the maximum exceeds it.

The evaluator converts exactly within these groups. Units are case sensitive.

| Quantity | Units |
| --- | --- |
| Power, voltage, current | `kW W mW`, `V mV`, `A mA uA` |
| Time and length | `s ms us ns`, `m cm mm um` |
| Mass, pressure, frequency | `kg g mg`, `Pa kPa`, `Hz kHz` |
| Exact unit matches only | `1 ppm N N.s degC K ohm J rad count` and `local:<name>` |

One tick equals 0.000000001 of the base unit. Each term must fit in ±9223372036854775807 ticks.
Use at most 12 decimal places. A conversion that needs finer resolution stays unresolved.
No temperature offset, frame transform or time-series alignment is inferred.

Use `inputs` for a fixed list of quantity IDs. In sums, expand definition values through a selector. A `select` object can also specify a subtree `root`, required `roles` and an `expected` list of mandatory occurrence IDs.
All roles must match. A match adds one contribution per fitted occurrence for the check's kind, mode and basis.
An occurrence value overrides a definition default. Multiple matching values are ambiguous.
A new match automatically joins the calculation. A missing expected position leaves the check unresolved.
Keep `expected` independent of the quantities found. Without it the evaluator cannot infer omitted positions.

| `op` | Rule |
| --- | --- |
| `sum` | Add all terms. Reject a repeated term or a subtree and descendant that charge the same kind. |
| `difference` | Subtract the second explicit input from the first. |
| `all` | Check each term separately. All must meet the criterion. |
| `reciprocal` | Solve `x = offset - product / x` for nonzero dimensionless roots in the inclusive `domain` pair. Require exact roots. |

For a peak sum of estimates or allocations, supply a schedule only in the modes where it applies.
For example, `"schedule":{"normal":{"unit":"ms","period":"20","windows":{"A":["0","10"],"B":["10","20"]}}}`
requires exactly A and B. Each interval includes its start and excludes its end. Overlap or missing coverage invalidates the schedule.
The evaluator takes the largest case with the continuous explicit inputs. Other modes still sum all loads.
The declaration does not prove that the equipment follows the schedule.

With `"offset":"22","product":"120","domain":["1","30"]`, the solver retains both 10 and 12.
A criterion of `"lower":"12"` is unresolved. A physical domain of `["12","30"]` excludes 10 before the comparison.
Other nonlinear models require an external run.

Use `requires` for a list of child check IDs. Each mode's `support` combines its own criterion, required child support and required observations.
A check cited as a premise through `uses` must itself have `met` support for the same mode.
Missing or circular child support leaves the argument open. The local `criterion` remains visible.
A single required violation refutes a conjunction. A passing estimate remains an estimate.

## Evidence and external models

The [timing example](../examples/engineering/timing/etra.json) supplies a measurement, a prediction and a separate criterion.
Its 105 to 111 ms trace contradicts the 80 to 90 ms prediction and meets the 120 ms limit.
The `assessments` map retains each trial. Compare `applicability`, `agreement` and `criterion` separately.
A changed raw file makes the assessment stale. A reassigned unit or different mode is outside scope.
A pending intake, failed control or open challenge leaves the interpretation unchecked.
Conflicting observations stay in the report.

Bind `method` and `policy` IDs on the check. A measurement alone has no support.
In `methods`, give a test method its required `controls` list.
In `observations`, bind the check, method, policy, measured quantity, capture time, setup and status.
Supply the exact `subjects` map from each tested occurrence to its installation ID, unit, configuration and `design_sha256`.
Record the digest from `occurrences[id].design_sha256` for the tested selection.
The digest binds the position, its definition and each ancestor along the path.
It includes the item records named in `parts` except for each supplier's `offer`.
A change to a part's variant or quantity still invalidates the pin.
The digest follows `uses` through records to the hashes of referenced files.
An explicit file dependency still binds the entire file, even if it contains prices.
Observations and installation receipts have separate bindings. An unresolved design has no usable pin.

Version 0.2.0 included offers in design pins. The evaluator still accepts an exact match to the old digest.
It warns about the offer and lists the matching pins in `assessments[trial].legacy_design_pins`.
After an offer changes, the old pin alone cannot establish what was tested. Supplying `previous` does not change this.

Before conversion, verify that each trial is `applicable` on the original tested checkpoint.
Check that each listed legacy pin matches the recorded pin for that subject.
Follow the [conversion order](#convert-legacy-pins-and-model-bases) below, even for a single trial.

For a sum with several contributors, use the selector's `root` as the measurement subject.
Record the installations of all contributors. Each contributor, including each explicit input,
must be the root or one of its descendants. A reading on one branch cannot establish the total.
An `all` check needs an applicable reading on every member. A trial can name only the measured member
or the complete installed set. Each reading covers only its own measurement point.
With one input bound to one occurrence, `all` compares the reading with that prediction.
With several inputs, `all` reports individual criterion results and leaves `agreement` unchecked.
This also applies when several inputs refer to the same occurrence.
If an explicit input lacks an occurrence subject, the evidence stays unresolved.
The report names that input in `uncovered` and keeps the calculation separate.
Read the mode's `evidence` field for the combined result.
Use `files` for the raw artifact paths and hashes. Record observed controls and any `challenges`.
Only `complete` intake can supply a comparison. A `compare_method` runs the proposed control rule separately on the same input.
This evaluator checks declared readings and pins. It does not parse the trace or establish reviewer independence.
Use the [evidence API](evidence.md) for controlled raw evidence comparisons and the [decision API](decisions.md) for owner actions.

A model method has a `model` object. The following excerpt shows the port and run format.
Replace the placeholder hashes with actual lowercase SHA256 values.

```json
{
  "methods": {
    "solver@1": {"model": {
      "executable": "solver.py", "environment": "Python 3.11.9",
      "settings": {"tolerance":"0.001"}, "scope": "normal",
      "inputs": {"input":"W"}, "outputs": {"heat":"W"},
      "files": {"solver.py":"<hash>"}, "neglected":["ambient drift"]
    }}
  },
  "runs": {
    "trial-1": {
      "method":"solver@1", "inputs":{"input":"power"}, "outputs":{"heat":"prediction"},
      "files":{"output.json":"<hash>"}, "status":"converged", "diagnostics":"iteration 3"
    }
  }
}
```

Bind each port to one quantity in the method's mode and declared unit. Outputs must be estimates.
Pin the executable and its supporting files in the manifest. Pin the output artifacts in the run.
Record observation `gaps` explicitly. The evaluator returns `basis_sha256` for the manifest, transitive inputs, bindings, outputs and file identities.
Transitive item inputs exclude `offer`.
A run without a matching recorded digest is stale. After checking the original run against the exact basis,
record that digest on the run. Never refresh a stale digest to hide a changed input.
A matching run is a candidate. The evaluator cannot authenticate the execution or prove that the declared inputs were complete.
Retain `failed`, `ambiguous`, `timeout`, `nonconverged`, `missing_input` and `unavailable` attempts with their diagnostics.
These attempts supply no numerical result. They do not erase applicable measurements.

### Convert legacy pins and model bases

Version 0.2.0 also included offers in model bases. Verify all affected trials and runs on the original checkpoint before editing.
Check the trial pins as described above. Each affected run must have a legacy model basis warning and be a `candidate`.
Stop if you cannot verify any input or original match.

Keep the original checkpoint and start a draft from it. Convert each input before its consumers.
If a definition or occurrence uses a model output, convert the run before the trial. If a model uses a trial, convert the trial first.
Use the latest draft report only while all edits are these conversions. Reevaluate after each edit.
For a trial, copy `occurrences[port].design_sha256` to `observations[trial].subjects[port].design_sha256`.
For a run, copy `runs[id].basis_sha256` to the same field in the draft. Use the actual IDs.
An upstream conversion can make a downstream digest stale. Take its replacement from the updated report.
Verify that all affected trials are `applicable` and all affected runs are `candidate` before changing an offer.

## Discovery and project lessons

In `records`, use lists of `interfaces` and `native_facts` for stable shared identifiers.
Use `reads` for observed relative file paths and `gaps` for missing readers or other coverage failures.
Inspect `candidates` on demand. A shared ID or undeclared read can suggest a relationship.
The optional `investigation` line never runs work or changes a verdict.

A `links` entry has `from`, `to`, `reason` and a `status` of `declared`, `established`, `hypothesis` or `dismissed`.
Supply `refute` for an observation that could disprove a hypothesis. The first two statuses add dependencies.
For a scoped dismissal list the exact `premises`. Record the returned `scope_sha256` after review.
The dismissal reopens if either endpoint or a listed premise changes or disappears.

Keep reusable rules in the project's `lessons` map. For example, add this entry to the power example and supply a
temperature bound for each sensor to check applicability.

```json
{
  "hot-fixture": {
    "source":"trial@4", "revision":"local@2", "fork_of":"input@1", "status":"proposed",
    "roles":["load"], "modes":["normal"], "versions":["v2"],
    "question":"Can fixture heat bias the input?",
    "counterexample":"Independent trace at the receiver input",
    "when":{"kind":"temperature","unit":"degC","above":"40"},
    "requires":"thermal"
  }
}
```

The optional `versions` list matches exact definition revisions. Omit it for all versions.
The optional `when` uses one bound in the specified mode. Missing or straddling bounds leave relevance unknown.
An `adopted` rule exposes a missing check or unknown applicability. A `correction` flags matching local uses for review.
A `local`, `proposed` or `disputed` rule only shows matches. Status describes this document's policy inputs.
The evaluator cannot authorize adoption. It searches only the supplied selection and cannot discover or notify other projects.
Use the [project library](library.md) to retain packages, record adoptions and exchange corrections.
A copied lesson in a draft cannot change those records.

## Joint bill

The [workshop example](../examples/engineering/workshop/etra.json) defines two jobs that need 12 studs.
Six are available, including four held for the first job. Six missing studs require two packs of four.
The EUR 2.90 subtotal includes a EUR 0.40 line fee. The unpriced pad keeps the bill incomplete.

Use a separate item ID for each purchasing unit, location, variant and substitution class.
An occurrence defaults to `fitted`. A `spare`, `tooling`, `alternative`, `proxy` or `option` usage excludes its entire subtree.
The bill retains these paths separately. It pools fitted demand across roots before applying stock and rounding packs.
A lot has an item, location, observed usable quantity and observation date.
A reservation ID identifies one receipt with `lot`, `job` (root occurrence), positive `quantity` and `state`.
Held and allocated quantities consume the lot. Use `held`, `allocated` or `released`.
Excess holds for one job cannot fill another job's demand. An overcommitted lot supplies no available quantity.

Give an offer a date, positive pack size, price per pack, currency and tax scope.
The optional fee applies once per purchased line. Read `subtotal_by_tax[currency][tax]` for each price scope.
The report gives `subtotal[currency]` only when all lines in that currency use the same tax scope.
Mixed scopes leave that subtotal unresolved.
It does not convert currencies, compute tax, choose substitutes or confirm current inventory.
The bill is a planning estimate from the checkpoint. Run
`etrad open PROJECT bill CHECKPOINT --stock STOCK_STORE` to compare it with
the [current bill](library.md#current-bill). This leaves the saved observations and receipts unchanged.
