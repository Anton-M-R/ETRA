# Change a shared dimension

Start in a fresh [reader example](../README.md#try-a-complete-project) without `--native`. Run the blocks in order in the same shell. Keep the Python environment that created the example. This exercise also uses `jq` for JSON edits.

## Find the affected work

The [interface file](../examples/reader/mechanical/interface.json) sets the hole diameter to 3.6 mm. Find the requirement behind it, the designs that use it and the result that covers them.

```sh
engtrace why mount --config kit
engtrace impact mechanical/interface.json --config kit
engtrace show fit-run@1
cat checks/fit.py mechanical/model.py
```

`why` leads to `seat@1`. Both posts need at least 0.10 mm of radial clearance. The [model](../examples/reader/mechanical/model.py) uses the smallest hole, the largest post and the largest offset between their centers. The original calculation gives 0.17 mm.

`impact` lists the carrier, cover and fit test. It also reaches the test result, assembly, bill of materials and configuration. The electrical calculation has no link to this dimension.

<details>
<summary>Optional. Keep the original design as a Git release.</summary>

Run these commands only in the new reader directory. Use a Git identity that can commit there.

```sh
git init -q
git add .engtrace checks electrical mechanical
git commit -qm "Record bench inputs"
engtrace release bench kit@1
git add .engtrace/releases/bench.json
git commit -qm "Freeze the bench configuration"
engtrace verify bench
engtrace bom --release bench
```

After you change the hole diameter, repeat `engtrace verify bench`. It reads the original inputs from Git.

</details>

## Try a smaller hole

Change the diameter to 3.4 mm and save a draft of the interface. Check the original selection against the new file.

```sh
set_hole() {
  file=mechanical/interface.json
  jq --argjson mm "$1" '.parameters.hole.value = $mm' "$file" > "$file.new" &&
    mv "$file.new" "$file" &&
    engtrace edit mount | jq -e .data | engtrace save -
}
set_hole 3.4
engtrace report kit@1 --output ../reader.html || test "$?" -eq 1
```

The report command exits with 1 because it found problems. Open or reload `reader.html` in the parent directory. In **Review**, scroll to **Verification** and select **Locate two opposed posts**. The report marks `fit-run@1` for review. The previous pass used the 3.6 mm holes. The electrical result, `ratio-run@1`, still applies.

The warning tells you to repeat the calculation. It does not predict whether the new holes fit. Preview the affected consumers in the selection. For the first trial, draft only the two designs and the test. Review both previews before you write.

```sh
engtrace repin --replace mount@1=mount@2 --config kit@1 --dry-run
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
engtrace matrix kit@2
engtrace history fit-run
```

The matrix now credits `fit-run@3` for `carrier@3` and `cover@3`. It still credits `ratio-run@1` for the divider. Inspect `retests` in the check for the failed trial and the reviewed repeat. This check covers the calculation only. For native outputs, regenerate and inspect the solids, then save the changed designs explicitly before updating consumers.

## Limits of repin

The `--config` preview follows recorded inputs in dependency order. In the reader it proposes five drafts, including the assembly and bill. Read `manual` for work that needs a separate step. A newer revision, a retired record, a link from a generator or a review decision can stop a branch. Consumers beyond that point can appear as `manual-input`. Update a `source-owned` link at its source. Check an `indirect` link against the selected configuration and board compatibility. Review the configuration and test results separately.

The preview cannot write. Inspect `drafts[].inputs`, `drafts[].copied` and the proposed argument list in `apply`. Use the explicit pins you want. Omit the assembly and bill during the first trial in this example. For `changed-source`, inspect the consumer files for missing, unreadable or changed inputs. Independent branches can still appear in `apply`. Recheck the selection after writing.

`repin` changes exact links on the named consumers. It follows newly drafted revisions in the same request. It updates all matching placements in a bill, across variants. It preserves text, alternatives, exclusions and the original records. Use `edit` and `save` to change only one occurrence or adopt changed source files. Change imported links at their controlling source.

Read `unchanged_consumers` in the preview. It maps each replaced pin to the other current records that still use it directly. The list excludes retired records, stock and builds. Inspect each entry. An earlier selection can keep its pins. An unchanged test result might need a repeat. Use `impact` for indirect consumers.

The command cannot draft a decision, a compatibility claim, a test result, stock or a build. Inspect each change before approval. A preview validates the full request. The write repeats that validation. Each file is published separately. A concurrent writer or a disk error can stop the sequence after some drafts. Inspect `history` and the working diff before continuing from the recorded pins.
