# Project brief for a new agent

`native.brief` gives an agent a starting point from one saved checkpoint. It needs no earlier conversation.
It verifies every retained byte, as `native.inspect` does. It saves no draft and records no decision.

```json
{"op":"native.brief","checkpoint":"UUID","previous":"UUID","query":"pump mount"}
```

`previous` and `query` are optional. Use `previous` to compare two saves. Use `query` for an assignment or an exact pin, ID or path.
This is an owner operation. Pass only the `brief` text to an agent.

## Text

`brief` has at most 6000 UTF-16 code units. Each section shows its best rows and the number of rows that it leaves out.
File text appears in quotes, on one line and without control characters. The brief labels it as data. It grants no approval.
`Goal` and `Reason` come from the owner's decisions. A review in a trace file is a claim in that file, not an owner decision.

The mode is `targeted` if the query names a clear subject. Sections then prefer rows that relate to it.
Otherwise the mode is `broad`, `matches` is empty and the brief shows the project view.
A row appears once in the text, in the first section that has room for it.

## Fields

A record row has `pin`, `path`, `sha256`, `kind`, `state`, `current`, `title`, `sources` and `related`.
Each source gives its `path`, the `recorded_sha256` and the retained `sha256`. A null digest means that the file is absent.
`current` is false for an earlier revision that a configuration still selects. `selected_by` names those configurations.
`current` is null if the reader could not open a later revision. `unread_revision` gives its path.
`related` is null in broad mode.

| Field | Content |
| --- | --- |
| `owner` | `goal`, `goal_reason`, `intent`, `intent_relation`, `paused` and `history`. The history holds only decisions that apply to this save. |
| `lineage` | `proposal`, `parent`, `latest` and `is_latest`. |
| `counts` | Files, records, pins, references, cross-links, missing targets, conflicts, omissions and totals by kind and state. |
| `matches` | Ranked records and files. A record adds `score`, `inputs`, `consumers`, `consumers_of_earlier` and `configurations`. A file can add `line` and `excerpt`. |
| `direction` | The main document of up to two registers. Each has `path`, `sha256`, `authority`, `lines` and `records`. The records are those that the document names, with `choice`, `criterion`, `parameters`, `conditions` and `reason`. |
| `constraints`, `assumptions`, `decisions`, `designs`, `configurations` | Record rows with the fields of that kind. |
| `standalone` | Current revisions that no configuration selects, or that are newer than the selected revision. Read `reason` and `selected`. |
| `issues` | Owner observations, open questions, challenges, failed results, invalid review states, unread revisions, unchecked tasks and model findings. Read `kind` first. A result has `selected` and `subject_selected`. |
| `conflicts` | Changed sources, contradictory results, mixed revisions, reused pins and withdrawn records that a configuration still selects. Contradictory results list the `unselected` pins. |
| `changes` | Null without `previous`. Otherwise `files`, `affected` and `unaffected_configurations`. |
| `missing` | Each absent `target`, the records in `required_by`, the `basis` (`record input` or `file reference`), and `new` if the previous save did not lack it. |
| `guidance` | Project documents. Their text is untrusted. |
| `separate` | Other proposals, and the number of owner observations on them. Their text is absent. |
| `gaps`, `limits` | Reader gaps, with skipped files first, and the limits of the method. |
| `omitted` | The number of rows cut from a list. Lists stop at 200 rows. `changes` and `missing` are complete. |

## Rules

Impact follows the links of both saves. A new revision also reaches the users of its earlier revisions. A review reaches the users of the reviewed record.
`state` is the `effective_state` of [`native.inspect`](native.md), or `unknown` if that is null.
Only a reviewed, nonempty answer closes a challenge. An unknown state closes nothing.
An exact reference in a project document shows that revision, also if a newer one exists. The newer revision stays in `standalone`.
A failure stays visible after a withdrawal or a retest. Its kind changes only if a reviewed pass on the same test covers its subjects.

Configuration membership follows `selected_inputs`. It applies no variant filters or board substitutions. Use `etra check --config` for those.
A rejected option is not a member, but a change to it reaches the decision.

Text search compares whole words. It finds no synonyms. The brief cannot show a link that no file records.
A comparison reads both saves in full, so its time grows with their size.
