# Change a shared dimension

Start in a fresh [reader example](../README.md#try-a-complete-project) without `--native`. Use the same Python environment that created the example. This exercise also uses `jq` for JSON edits. The controlling dimension is the cover hole diameter. The acceptance check requires 0.10 mm of radial clearance at the worst combination of dimensions.

## Try a smaller hole

Inspect the reason for the interface, the affected records and the existing method. Keep the two designs and the test in step. The script tests the same inputs that a user can inspect in the register.

```sh
engtrace why mount --config kit
engtrace impact mechanical/interface.json --config kit
engtrace show fit-run@1
cat checks/fit.py mechanical/model.py
```

Try 3.4 mm. Record the change at its source. Use `repin` to propose new drafts of selected consumers in dependency order. Name exact input revisions and exact current consumers. Review the preview before you write.

```sh
set_hole() {
  file=mechanical/interface.json
  jq --argjson mm "$1" '.parameters.hole.value = $mm' "$file" > "$file.new" &&
    mv "$file.new" "$file" &&
    engtrace edit mount | jq -e .data | engtrace save -
}
set_hole 3.4
engtrace repin --replace mount@1=mount@2 carrier@1 cover@1 fit@1 --dry-run
engtrace repin --replace mount@1=mount@2 carrier@1 cover@1 fit@1
tool=$(python3 --version)
engtrace run --id fit-run --base fit-run@1 --test fit@2 \
  --subject carrier@2 --subject cover@2 --tool "$tool" \
  --capture-stdout -- python3 -B checks/fit.py || test "$?" -eq 1
engtrace show fit-run@2
```

The result is a failure at 0.0700 mm. Keep this revision. A failed trial with later subjects does not disqualify an earlier release. The working interface has changed, so the earlier working selection no longer matches its file.

## Repeat the check

Try 3.5 mm. The draft at 3.4 mm is the base of each changed record. The earlier configuration and bill still refer to the first design.

```sh
set_hole 3.5
engtrace repin --replace mount@2=mount@3 carrier@2 cover@2 fit@2
engtrace run --id fit-run --base fit-run@2 --test fit@3 \
  --subject carrier@3 --subject cover@3 --tool "$tool" \
  --capture-stdout -- python3 -B checks/fit.py
engtrace diff fit-run@2 fit-run@3
engtrace repin --replace carrier@1=carrier@3 --replace cover@1=cover@3 \
  --replace fit-run@1=fit-run@3 device@1 materials@1 kit@1
engtrace check --config kit@2 || test "$?" -eq 1
```

The calculated clearance is now 0.1200 mm. The gate blocks the draft selection. Review the dimension, both consumers, the procedure, the observation and the assembly changes. For this synthetic exercise, accept the 0.0200 mm margin and the unchanged cost estimate. Keep real supplier or fit questions open until you have answers.

```sh
engtrace diff mount@1 mount@3
engtrace review kit@2
engtrace bom kit@2
engtrace approve mount@3 carrier@3 cover@3 fit@3 fit-run@3 \
  device@2 materials@2 kit@2 --reviewed-by Example
engtrace check --config kit@2
engtrace history fit-run
```

Inspect `retests` for the failed trial and the reviewed repeat. The electrical result remains unchanged. This check covers the calculation only. For native outputs, regenerate and inspect the solids, then save the changed designs explicitly before updating consumers.

## Limits of repin

`repin` changes exact links on the named consumers. It follows newly drafted revisions in the same request. It updates all matching placements in a bill, across variants. It preserves text, alternatives, exclusions and the original records. Use `edit` and `save` to change only one occurrence or adopt changed source files. Change imported links at their controlling source.

Read `unchanged_consumers` in the preview. It maps each replaced pin to the other current records that still use it directly. The list excludes retired records, stock and builds. Inspect each entry. An earlier selection can keep its pins. An unchanged test result might need a repeat. Use `impact` for indirect consumers.

The command cannot draft a decision, a compatibility claim, a test result, stock or a build. Inspect each change before approval. A preview validates the full request. The write repeats that validation. Each file is published separately. A concurrent writer or a disk error can stop the sequence after some drafts. Inspect `history` and the working diff before continuing from the recorded pins.
