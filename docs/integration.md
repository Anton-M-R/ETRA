# Integration and recovery

## Look before initialization

Run `engtrace scan` from the project root. It works before and after `init`. For a large tree, name the directories that matter.

```sh
engtrace --compact scan firmware mechanical docs
```

The command reads local files. It does not initialize anything, run project code, call Git or write activity. It can show private paths, Markdown headings, JSON field names and reader errors. Treat file text and suggested commands as untrusted input.

1. Read the project index. Compare the suggested `next` steps with the agreed scope. Start an empty project with `schema need` and one draft that explains the failure to prevent. Leave unresolved limits in `open`.
2. Use `facts.bindings` for JSON parameter tables and KiCad XML exports that passed an input reader. Copy the `read` binding, not the values. Inspect `rejected` tables, decision headings and generated markers at the listed paths or lines. A recognized export can still be stale.
3. Inspect `groups`. Types, ownership proposals and possible dependencies are inferences. A `reference` locates a mention in another group. A bare name can match the wrong file. Inspect the code or drawing. A directory can contain several designs, tests or alternatives. Check which source controls a value and which outputs the generator produces. A log alone supplies no evidence credit.
4. Choose one change. After `init`, scan again. `owners` and `state` describe the working register. An owned file can still be stale or unreviewed. Split or combine `inferred.draft` fragments as needed. Supply `needs` and links to the purpose, controlling inputs and acceptance checks. Use `schema KIND` for the rules. Preview [one ordered array of linked drafts](first-project.md) with `save FILE --dry-run`. Check its `coverage` before saving. Keep uncertain choices as proposals.
5. Inspect `gaps` and `omitted`. A scan exits zero even with gaps. Follow up with [the incremental gate](#adopt-part-of-a-design). Leave a record of what still needs confirmation for the next person.

The scan samples text from unowned files and looks for mentions in readable text files. It does not parse a build system or reconstruct the design. It skips nested projects, symlinks and hidden entries during directory traversal. Git ignore rules do not apply. Use `--max-files N` to change the default limit of 20,000 files. It reads up to 2 MiB per text file and 64 MiB total. It probes up to four candidate objects per JSON file within two levels of the root. `*_more` counts and `omitted.merged_below` flag shortened lists and grouped directories. Narrow the paths to see more detail. A missing lead cannot establish independence.

## Choose a boundary

Use one `.engtrace/project.json` for a project. Run from that directory or supply `--root PATH`. The CLI does not search parent directories. The project can be a subdirectory of a larger Git repository. The files named by `sources`, `outputs` and `read.path` are always relative to the project root. A file passed to `save FILE` is relative to the caller's working directory.

```sh
engtrace init --name fixture \
  --control '**/*.kicad_sch' --control '**/*.kicad_pcb' \
  --control 'mechanical/**' --control 'firmware/src/**' \
  --ignore 'mechanical/cache/**' --ignore '**/.DS_Store'
```

Use forward slashes and quote the patterns. A single `*` matches within a path component. A complete `**` can span directories. The inventory includes ignored and untracked files. Git metadata and the trace register are outside it. An explicit file link still applies if the path matches an ignore pattern. Do not bind symlinks, submodules, paths outside the project or the register itself. Keep generated caches outside coverage, and include authoritative generators and outputs.

Choose the initial boundary with a reviewer. Commit the policy and the first records. A need alone gives no release coverage. To change the boundary, edit the `control` and `ignore` arrays in `.engtrace/project.json`. Inspect the gaps with `engtrace check`. Compare the policy diff with the native file inventory. Review the change and update the accepted base in a separate trusted step.

Use a fixed path prefix when you know where the inputs live. For example, `hardware/**/*.kicad_sch` limits discovery to `hardware`. A leading `**` requires a project-wide search. Ignore a whole cache with `cache/**`. The pattern `cache/*` still allows matches in subdirectories. Discovery never follows a symlink. A link in the fixed path to a controlled directory or an unreadable directory in the search stops the check.

## Adopt part of a design

1. Save a draft for the first change. Use `engtrace check` to list unowned files, missing inputs, orphan positions and affected records.
2. Use `engtrace check --incremental --base "$BASE_SHA"` during adoption. Choose a trusted commit with a policy at this project path. A commit before initialization reports `base-project`. Unowned files with unchanged bytes and no prior owner appear in `data.deferred`. The full gap list stays in `data.uncovered`.
3. New, changed and deleted controlled files need attention. The first revision that binds a path ends its deferral, even if a later revision drops that path. Assign another owner or review a change to the coverage boundary. Ordinary findings on recorded work still fail the check.
4. Switch to the full check when ready. Incremental mode cannot be combined with a configuration or a release. It never approves the deferred files.

Keep a new experiment in a separate branch or outside the controlled paths until you can name its purpose. If it belongs in the design, give it a draft owner and link the question it investigates. A new unowned controlled file blocks every configuration in the checkout. `verify` still checks an existing release against its own source commit.

## Parallel work

Use `engtrace work --config kit@1` in the reader example to list open points, challenges and investigations. Questions include `open` items on working heads outside the selection. Look for an empty `investigators` list. It means nobody has announced work on that ID here. Check with the team before relying on it.

For a shared source, `work` groups questions about the same failed trial, earlier design and configuration. Check all the pins in `subjects` when present. Use `check --config kit@1` to see each role separately.

To share intent before editing a file, save a draft proposal. Use a distinct ID for each line of work.

```sh
engtrace save - <<'JSON'
{
  "id":"hole-trial","kind":"proposal","title":"Check a smaller cover hole",
  "uses":["seat@1"],"investigator":"tooling","changes":["cover@1"],
  "open":["Can the stock tooling preserve the alignment allowance?"]
}
JSON
engtrace work --config kit@1
engtrace context cover --config kit@1
```

`investigator` is a public label in Git. Choose a role or an alias. The command never copies local activity names. `changes` pins the intended targets. This pair of fields is optional. `uses` links the purpose. Publish the draft through the team's normal Git process. A plan neither reserves a file nor changes a selection. Revise it as the work changes. Remove both fields in a new revision, approve an option after review or retire the abandoned draft to end the announcement. The briefing includes relevant plans under `outside.investigations`.

`target_drafts` shows later draft revisions of the announced targets. Anyone could have made those edits. Check the actual changes before assigning them to an investigation.

`comparisons` pairs local announcements. `overlap` identifies a common logical ID or file. `combined-check` identifies results to repeat on the combined design. `shared-work` marks other common inputs or consumers. An aggregate assembly, bill or configuration appears under `integration`. A shared aggregate alone says little about a collision. Check `unmapped` IDs, even if another link matched. Neither `unknown` nor `no-known-overlap` establishes independence. Always check the integrated inputs.

### Compare branches or copies

Give each worker a branch from the same commit. For separate copies, fetch each authorized branch into a distinct local ref. For example, `git fetch --no-tags ../tooling refs/heads/trial:refs/remotes/tooling/trial` reads a published local branch. You can also exchange Git bundles. Use `engtrace work --config kit@1 --with refs/remotes/tooling/trial --with layout` to compare the working files and both commits. Repeat `--with` for more branches.

The command resolves the tips once. It uses the unique common ancestor of `HEAD` and all named tips. To set the starting point explicitly, add `--base COMMIT`. It must precede or equal all tips. `work --base HEAD` compares the working files with the last commit. Keep a complete local history. Each tree needs a register at the same project path. The command reads Git blobs without switching branches or merging. It cannot see another agent's uncommitted changes. Refresh the refs to see later work.

- `base`, `head` and `sides[].commit` give exact commits. The `working` side has a null commit and includes current files on disk. `questions` covers local work. For other branches inspect `sides[].records` for open points, changed parameters and reviews, and `investigations` for new or revised plans.
- Use a distinct result ID for each independent trial. A result lists its `test`, `subjects` and `same_check_as`. The latter lists results in the base with the exact test pin and the same set of subject IDs. Subject revisions can differ. This comparison maps the scope of a trial. It gives no evidence credit.
- `files` includes changes to controlled or bound files. Both policies count. Local changes include ignored and untracked files. Check `unowned` paths, `unmapped` IDs and `policy_changed` first. The comparison omits unrelated files and release manifests. It does not check the integrity of prior history. Use `check --base` for that.
- `comparisons` pairs sides with changes. `divergent_pins` identifies the same pin with different saved content. Choose a configuration that exists **at the common base**. The impact analysis uses that selection. The command reports leads and exits zero when it can compare the inputs. A clean comparison gives no permission to integrate.
- Check `questioned_ids` for an objection on one branch and a change to its target on the other. The comparison also checks direct `replaces` links on changed records. Read the question on its branch. The ID match identifies an overlap. It cannot determine the answer.
- Check `repeat_together` even on an overlap. A new component can share a joint limit or an interface with an existing design. The comparison can identify a check that names this input while the new component is still `unmapped`. The listed subjects belong to the base. Include the new contributors when you test the combination.

### Integrate and recover

Use separate Git branches or worktrees for independent native edits. One new JSON file records each revision. `save` never overwrites an existing revision. A stale `base` or a lost race returns exit 2 with `conflict`. Read `edit ID` again and reconcile the change.

If another agent owns a planning draft, leave it intact. Start a branch from the common baseline to keep the configuration history. For a separate trial in one checkout, give the trial a new ID. For example, copy the output of `engtrace edit kit@1`, remove `base`, change `id` to `trial-fit` and set the trial roots and evidence. Save the draft and compare `engtrace diff kit@1 trial-fit@1`. A separate ID starts a new selection history. Check earlier questions on the original. Reconcile accepted changes on the original ID before integration.

If two branches both create `id@2`, keep the already integrated revision. Reapply the other edit as a later revision with the current base. Recreate any dependent branch records against the correct inputs. Recheck the affected work. Each record stores the digest of each exact input, including unselected options. Keeping the wrong input under the same pin triggers `pin-content`. Resolve the Git conflict before asking the tool to load an inconsistent register. Keep the original branch until the work has been recovered.

`engtrace impact ID` considers in-use revisions of that ID. Use `impact ID@2` to inspect one exact revision. Use `impact PATH --config NAME` for the consumers in one selection. Compare `history ID`, `diff ID@1 ID@2` and the native Git diff. Reviewers decide which conclusions still hold. A draft does not supersede a reviewed input. A newer reviewed engineering revision requires attention from its consumers.

For a shared limit, try the proposals together in a disposable integration branch. Inspect the combined diff. Run the actual check on all the proposed subjects. Keep a failing run. If it fails, keep the branches, select a different combination and record the repeat. Reuse an existing result only where its exact inputs and conditions still apply. The [combined mass example](reasoning.md#require-stronger-checks) explains why passing each branch alone is insufficient.

## Retire unused work

When an option leaves the working set, use `engtrace retire buffer@1 --reason "The next stage is unloaded"`. Name each exact revision. Use `--dry-run` to inspect the event. Commit the new file in `.engtrace/reviews/`. The original content and prior releases remain available. A new revision can resume the work.

Retirement removes unused heads from the working check. A current consumer that still uses a retired revision gets a `retired` finding. Controlled files still need an owner. Move or remove obsolete files as a separate Git change.

You can withdraw a requirement draft without changing a reviewed selection. The withdrawal and its reason stay in `history`. To resume, use `edit` with the latest pin. A reviewed requirement still needs an explicit allocation or exclusion. You cannot retire it or a reviewed challenge. A failed result on selected work still blocks release even after retirement.

Look for `review_conflicts` in the comparisons from `work --with REF`. One branch approved a draft that another withdrew. For a requirement or challenge, this can make a clean Git merge unreadable. The error names the pin and both review files. Preserve the branches. Start from the accepted base and apply only the agreed changes. If a batch review also covers unrelated work, review those pins separately. Check against the trusted base before integration.

## Run a protected check

The checker does not require repository hooks. Install a trusted build on the runner. Fetch the base and release history. Supply the trusted base commit and expected configuration from the integration system. Use a clean checkout of the candidate. A POSIX job can run this script.

```sh
set -eu
test -n "$BASE_SHA"
test -n "$CONFIG_PIN"
engtrace check --base "$BASE_SHA"
engtrace check --config "$CONFIG_PIN" --base "$BASE_SHA"
engtrace review "$CONFIG_PIN"
```

The first command checks the whole working register. Apply that gate where the team requires all current work to be consistent. The second selects only the configured dependencies and tests, and checks for related unallocated obligations and conflicting evidence. Both checks inspect project-wide file ownership. A reported draft outside the selection is not an approval. For a project in adoption, use the incremental check in place of these gates and do not release it.

A passing trace can contain attested results, critical omissions and export reminders. Check `review` before release. For example, a team that requires recorded runs for native checks, calculations and simulations can add this step with jq. It also stops for any critical omission or export reminder.

```sh
engtrace review "$CONFIG_PIN" | jq -e '
  .ok and (.data.export_reviews == []) and
  ([.data.omissions[], .data.native_omissions[]] | all(.critical != true)) and
  (.data.evidence | all(.recording == "run" or .mode == "inspection" or .mode == "measurement"))
'
```

This example accepts inspection and measurement reports. A run can still execute the wrong command. Inspect `review "$CONFIG_PIN" --evidence-details` privately before accepting it. Set the policy for imported test reports and intentionally empty positions in the protected job.

If a stock list and a tested replacement share a source, the configuration can treat them as [separate parts](records.md#record-evidence). Keep the working check. To require a person to inspect every such match, add `(.data.prompts | all(.code != "separate-roles")) and` before the evidence clause in the example. This also stops for independent parts from the same generator.

The base comparison protects files that existed at that commit, including previous releases and the project policy. A base equal to the candidate cannot detect changes already committed on the candidate. Use a prior trusted revision. A release manifest should also pass `engtrace verify NAME` before publication.

Keep the job definition, executable, base choice and branch rules under independent control. Require review of changes to the policy, evidence, engineering judgments and native checks. Do not run untrusted design scripts in a privileged job. Plain hashes detect edits and disagreements. They are not signatures. A writer who can replace history, invent reviews or change a required job can defeat these controls.

## Move a project within a repository

Move the whole directory in a separate commit. Include `.engtrace/` and all native inputs. A trusted base must contain the policy at the location the job checks. A missing policy gives `base-project`. Keep the repository path under independent review, especially when another project once used the destination.

For a pure move, compare the old and new Git tree IDs from the repository root. For example, run `git rev-parse "$BEFORE:products/reader" "$AFTER:instruments/reader"`. Require identical IDs. Review the path change before setting the job's project directory and trusted base to the new location. Check later edits against that commit.

New manifests record `project_path` relative to the repository root. After a move, `verify` and `bom --release` still read the original directory in the source commit. For a manifest from formats 1 through 6, use a separate clone at a commit that still contains the manifest at its old path.

## Freeze and recover

Run `engtrace release NAME CONFIG@REV --base "$BASE_SHA"` after committing the configuration, its inputs, policy and controlled files. The CLI checks a separate reconstruction of HEAD before publishing the manifest. An unrelated uncommitted draft without new controlled files can stay outside the release. Commit the new file in `.engtrace/releases/`. Keep its source commit reachable. Use a new name for each baseline.

Create the release on a commit you will retain. If the team squash-merges a branch, release from the resulting commit or keep a protected tag on the original input commit. Otherwise branch deletion and garbage collection can remove the only copy of the inputs needed for verification.

`verify` and `bom --release` check whether the source is reachable from HEAD, a local or remote-tracking branch, or a tag. A local check cannot prove the remote has that history. Publish the reference with the manifest, protect both and verify from a clean clone.

| Symptom | Recovery |
| --- | --- |
| `changed`, `missing` or `stale` | Restore the intended bytes from a trusted copy, or save a revision, review affected consumers and repeat the applicable checks. |
| `history`, `modified` or `pin-content` | Preserve local changes on a separate branch. Compare with a known good commit. Restore the exact previous files before appending corrected revisions. Do not hand-edit a digest. |
| `git-bytes` or `uncommitted` | Compare the actual bytes with the Git blob. Review line endings, clean filters and LFS. A clean status alone is insufficient. V1 requires ordinary Git blobs for release inputs. |
| `unretained-commit` | Git can still read the source, but a clone may lose it. The CLI returns the original data with exit 1. Review the commit in `diagnostics[].commit`. Give it a durable reference such as `git tag bench-inputs COMMIT`. Publish that tag with the release. |
| A source commit is missing | Fetch the branch or tag that retains the named commit. For a shallow clone of that branch, use `git fetch --deepen=50 origin` or `git fetch --unshallow origin`. Then repeat `verify`. A manifest contains references. Keep the original data in Git. |
| A check tool is missing or times out | `run` returns `skipped` and creates no result. Install the tool or correct the explicit command and rerun it. |
| A process reports failure | `run` stores a failed result and exits 1. Repeat with the same result ID and `--base RESULT@REV`. Review the failure instead of deleting it. |

In a clean clone, run `engtrace releases`, `engtrace verify NAME` and, for material configurations, `engtrace bom --release NAME`. These commands do not check out old files into the working directory. Reproduce the native checks separately if you need new physical or computational evidence.

An earlier version could miss a failed test after a change to the assembly or its part numbers. If the original manifest still reconstructs exactly, `verify` and `bom --release` return the historical data with `conflicting-evidence`, `ok: false` and exit 1. Treat the data as a record of what was released. Resolve the finding with a [reviewed repeat](records.md#record-evidence) before you issue a new release. The CLI withholds data if the reconstruction differs from the original.

The CLI writes release format 27 and reads formats 1 through 27 from their original Git commits. Existing release files stay unchanged. Review and save records without input fingerprints again before a new release. Format 2 removed unselected purchasing alternatives from the frozen bill. Format 3 required links to fabricated parts. Format 4 added native exclusions to the bill. Before release, [link the fabricated parts and explain any critical exclusion](records.md#distinguish-the-plan-purchase-and-build).

Format 5 added `retests`. The list pairs each resolved failure and its digest with the reviewed repeat. Earlier formats could omit an inferred repeat from the manifest. The CLI checks the repeat against the original commit before it reproduces the older record list. A missing or changed report outside that list leaves the failure open. You can still recover the original bill with exit 1. The CLI always requires the frozen inputs. Use a trusted Git base to protect the original manifest itself.

Since format 6, the matrix follows shared interfaces through local requirements to both sides of a fit. For an older release that lacks this joint check, `verify` returns the exact historical matrix with a `fit` finding and exit 1. Check the listed subjects together before issuing another release.

Since format 7, releases [pin the project directory](#move-a-project-within-a-repository) as well as the Git commit.

Since format 8, a result for a requirement must name a linked implementation. An earlier writer could accept a result on an interface, calculation or empty assembly alone.

Since format 9, a check of one device cannot cover another through a shared calculation or interface. For gaps in older releases, `verify` returns the original data with a finding such as `unverified` or `untested-design` and exit 1. [Check the implementation](records.md#record-evidence) before issuing another release.

Since format 10, a bill shows each coupling from both positions. Earlier bills preserve the links as declared. For example, an old bill can list R2 under R1 without listing R1 under R2.

Since format 11, a purchased assembly can use an inspection that pins a selected parent bill containing its exact bill. A failed inspection can follow a renumbered assembly through the same bill. An earlier release can reproduce exactly with a blocking `conflicting-evidence` finding.

Since format 12, an objection to a reviewed clarification or equivalent part offer also applies to the earlier pin in a selection. An older release that missed this objection reproduces with a `challenge` finding and exit 1.

Since format 13, naming the whole assembly does not connect one member's test to a question on another member. A procedure that pins a specific purchase or bill can answer a question about it directly. Check the [support for the answer](reasoning.md#leave-an-objection-for-the-next-reviewer) in each selection. If the earlier writer accepted unrelated support, `verify` returns the original release with a `challenge` finding and exit 1.

Format 14 also separates an assembly's own requirements from its members' assumptions, decisions and purchases. An answer that relied on a check of the enclosure alone can reopen. A result that explicitly names a member can follow its derived requirement to the tested need. Earlier releases keep their original data. Review any `challenge` findings before reuse.

Format 15 records `previous_questions` separately from accepted answers in `challenges`. Each entry identifies a reviewed question, its digest, an earlier configuration and target, and any possible replacements. [Check these links](reasoning.md#leave-an-objection-for-the-next-reviewer) before you release. They give no credit and do not block release. Earlier formats omit this information.

Format 16 follows a renumbered drawing through later edits. Earlier questions remain visible. A failed trial still needs a reviewed repeat, even if the test directly named the old drawing. An older release that missed this failure reproduces with `conflicting-evidence` and exit 1. Its list of earlier questions stays unchanged.

Format 17 also follows a draft edit of the same source before a number change. It could drop a failure when an unrelated assembly included both numbers.

Format 18 compares sources and follows fabrication slots. It could treat two drawing numbers as independent when a separate configuration listed both.

Format 19 checks the first use of those designs in the selected configuration's reviewed history. It records inferred distinctions in `separate_roles` with the earlier configuration, failed result and their digests. It could infer two uses from a list of spares.

Format 20 requires a record of use for the retained part. It can also distinguish two new part numbers with explicit predecessors before the first reviewed configuration. In `previous_questions` a `null` value for `previous_selection` means there was no earlier reviewed selection for that question.

Format 21 follows a question when a trial links an earlier design to a new number, even without an explicit predecessor. If one part from a shared source keeps its number and another names its predecessor, inspect `named_replacements` in `separate_roles`. Check the [matching rules and limits](records.md#record-evidence) before you rely on the result. Earlier manifests keep their original repeats and questions. A newly detected failure still blocks a new release.

Format 22 follows exact predecessor links through a draft. It also checks members that moved out of a failed assembly. Older releases can reproduce with a new `conflicting-evidence` finding. Run `check --config` on the original selection to inspect the additional questions about joint trials, assembly members and separate roles. The old manifest retains its original list.

Format 23 keeps joint limits together across title clarifications. It follows named replacements even in kits that retain the original. It compares selected JSON objects when tracing a renumbered design. It also distinguishes a moved member from a part already shared with an unchanged assembly. See [the repeat rules](records.md#record-evidence). Older releases can reproduce with `fit` or `conflicting-evidence` and exit 1.

An `execution-inputs` finding can mean that an earlier command received a whole file when the test recorded only one object. The stored design hash cannot prove which bytes the program saw. Inspect the arguments and repeat the command. Use project-relative paths. A check in another checkout cannot recognize every old absolute path.

Format 24 follows an objection across explicit `replaces` links. Previous writers could list the question as history and release a renumbered design without an answer. The old manifest reproduces with a `challenge` finding and exit 1. Review the [support for each selected design](reasoning.md#check-the-support). A new release records `support_by_subject` for answers that apply to a named replacement.

Format 25 checks every selected model in a chain of named replacements. A repeat on an intermediate model cannot clear a failure on its successor. It also checks old command arguments that start with `./` for missing file bindings. An affected manifest reproduces with `conflicting-evidence` or `execution-inputs` and exit 1.

Format 26 records `previous_trials` when a tested design remains but a requirement or interface disappears. [Inspect these trials](records.md#record-evidence) before release. It also handles separate results on models in one kit, distinguishes an unchanged reissue from a later prototype and keeps the origin of an unpriced offer in the frozen totals. Earlier manifests keep their original fields. Use `check --config` on the earlier selection to see the new questions.

Format 27 checks each model in a kit, including a failed prototype supplied as a spare beside the original. An affected release reproduces with `conflicting-evidence` and exit 1. The check also follows a missing limit to the surviving members of a disassembled unit. A repeat on the remaining targets can leave an earlier limit to review. Commit the failed observation before release if the check lists its record as `uncommitted`.

An earlier writer could credit a requirement on one implementation even if another implementation only passed a different test. A `partial-coverage` finding names the requirement and the remaining subjects. The historical matrix can still reproduce with exit 1. Check the missing implementations before a new release.

Review the command arguments of runs from development builds. A run could miss a script named by an absolute path through an alias for the project directory. Check `show RESULT@REV` for the file hash on the result, test or subject. If the file was never bound, repeat the run. A later check cannot recover the bytes used by that process.

An early `repin` could write the computed `export_review` note into a KiCad draft. This caused `modified` on the next read. If you have such a draft, keep a copy. In a separate checkout, start at the last good revision and repeat the change with the current CLI. Compare the inputs and reapply any dependent work before integration.
