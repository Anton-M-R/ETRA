# From existing code to a reproducible release

This exercise uses the installed `engtrace`, Git, a POSIX shell and a C17 compiler. It needs no Python. Run the blocks in order in the same shell. Start in the extracted archive or the Engineering Trace checkout. The commands work in a new temporary directory.

The example uses a synthetic reviewer. Use `--reviewed-by` in a real project only when the named person has reviewed that revision.

## Start with an existing component

Copy the input code and its independent host check. Put the compile command under version control so that a change to it invalidates a run.

```sh
work=$(mktemp -d)
mkdir -p "$work/project/firmware" "$work/project/checks"
cp examples/firmware/firmware/levels.c examples/firmware/firmware/levels.h "$work/project/firmware/"
cp examples/firmware/checks/host.c "$work/project/checks/"
cd "$work/project"
git init -q
cat > checks/host.sh <<'SH'
set -eu
build=$(mktemp -d)
trap 'rm -f "$build/check" && rmdir "$build"' EXIT
cc -std=c17 -Wall -Werror -Ifirmware firmware/levels.c checks/host.c -o "$build/check"
"$build/check"
SH
engtrace init --name indicator --control 'firmware/**' --control 'checks/**'
engtrace check || test "$?" -eq 1
```

The check reports `empty` and four `uncovered` paths. It has not reviewed the files.

## Link the code to a need

Here the implementation follows one requirement directly. There is no architectural choice to record. The test owns its own source files. Preview the three drafts together. Check the exact input pins, the files they bind and `coverage`. Save the array, inspect the drafts and confirm the synthetic review.

```sh
cat > "$work/indicator.json" <<'JSON'
[
{
  "id":"display","kind":"need","title":"Distinguish eight equal input levels",
  "origin":"Indicator exercise","conditions":"Host, 12-bit input",
  "criterion":"For every input from 0 to 4095 return floor(input / 512)",
  "verification":"native"
},
{
  "id":"levels","kind":"software","title":"Compute the indicator level",
  "uses":["display@1"],"sources":["firmware/levels.c","firmware/levels.h"]
},
{
  "id":"host","kind":"test","title":"Exercise the input range",
  "mode":"native","uses":["display@1"],"conditions":"C17 host build, one call per valid code",
  "method":"Compile the actual function and compare every result with integer division",
  "sources":["checks/host.c","checks/host.sh"]
}
]
JSON
engtrace save "$work/indicator.json" --dry-run
engtrace save "$work/indicator.json"
engtrace why levels
engtrace approve display@1 levels@1 host@1 --reviewed-by Example
engtrace check
```

A working check can now pass. There is still no configured or released design.

## Record a check and select the design

Review the C test and the shell script before you run them. The program after `--` runs in the project root. Only the explicit `run` command launches it. The CLI records the arguments, tool description, input fingerprints, exit status and output hashes. The example also stores the short output from the C program. Keep secrets out of the arguments and captured text.

```sh
compiler=$(cc --version | head -n 1)
engtrace run --test host@1 --subject levels@1 --id trial \
  --tool "$compiler" --capture-stdout -- sh checks/host.sh
engtrace show trial@1
engtrace approve trial@1 --reviewed-by Example
engtrace save - --reviewed-by Example <<'JSON'
{
  "id":"kit","kind":"configuration","title":"Indicator prototype",
  "roots":["levels@1"],"evidence":["trial@1"]
}
JSON
engtrace matrix kit
engtrace check
engtrace check --config kit@1
```

The check exercises 4,096 inputs on the host. It cannot establish the timing or electrical behavior of a physical indicator.

## Freeze the inputs and the result

The commit commands require a Git identity. The first commit contains the inputs. The second commit adds the manifest that points to the first one.

```sh
git add .engtrace firmware checks
git commit -qm "Record indicator and bench check"
base=$(git rev-parse HEAD)
engtrace release first kit@1 --base "$base"
git add .engtrace/releases/first.json
git commit -qm "Freeze the first indicator"
engtrace verify first
```

## Change one file outside the tool

A byte change to a native source reopens its consumers, even if a person sees only a comment. A scanner cannot determine whether a code edit changes behavior.

```sh
printf '\n/* Display the top three bits. */\n' >> firmware/levels.c
engtrace impact firmware/levels.c --config kit
engtrace check --config kit || test "$?" -eq 1
engtrace verify first
engtrace edit levels
```

The current check reports `changed` and `stale`. The loss of test coverage also gives `untested-design` and `unverified`. The historical verification still succeeds. Use the `data` from `edit` to prepare a new revision. The following input retains the expected base. In a real project, compare the code change and review the new result before you select it.

```sh
engtrace save - --reviewed-by Example <<'JSON'
{
  "id":"levels","base":"levels@1","kind":"software","title":"Compute the indicator level",
  "uses":["display@1"],"sources":["firmware/levels.c","firmware/levels.h"]
}
JSON
engtrace diff levels@1 levels@2
engtrace run --test host@1 --subject levels@2 --id trial --base trial@1 \
  --tool "$compiler" --capture-stdout --reviewed-by Example -- sh checks/host.sh
engtrace save - --reviewed-by Example <<'JSON'
{
  "id":"kit","base":"kit@1","kind":"configuration","title":"Indicator prototype",
  "roots":["levels@2"],"evidence":["trial@2"]
}
JSON
engtrace check --config kit@2 --base "$base"
engtrace activity --findings --operation check
git add firmware/levels.c .engtrace
git commit -qm "Review the updated indicator and repeat the check"
```

The initial coverage gaps now show `resolved` after a full working check. The failed check of `kit@1` shows `unknown` with `scope-changed`. Follow `compared_with` to the check of `kit@2`. A pass on the revised design cannot qualify the first one.

## Recover in another checkout

A full clone includes the old release and the newer working selection. No database or cache needs to be restored. Verification reads the original Git blobs. It does not rerun the compiler.

```sh
git clone -q . "$work/recovered"
engtrace --root "$work/recovered" verify first
engtrace --root "$work/recovered" history levels
engtrace --root "$work/recovered" check --config kit@2
git -C "$work/recovered" status --porcelain
```

The final command should print nothing. See [integration and recovery](integration.md) for a shared repository.
