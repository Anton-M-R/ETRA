# Local owner decisions

Run `etrad api STORE` with one JSON object on stdin. Send EOF after the object.
The Rust entry point is `Project::api(&mut self, request: &serde_json::Value)`.
Both interfaces return one object with `protocol: 1` and the `project` UUID.
CLI errors go to stderr with a nonzero exit. Access to this channel grants
owner control. Keep the executable, project store and owner session outside
the guest. No request field grants authority.

## Read operations

Use `{"op":"overview"}` for the first view and for authority checks. It reads
the decision history and draft metadata without opening retained objects.
It shows each historical check and release with `verification: "pending"`,
`current: false` and `available: null`. It includes known `invalidated_by`
IDs immediately. Pending means the client still needs to request verification.
There is no background job.

Use `{"op":"status"}` to verify the retained bytes. Both views include these fields.

| Field | Type and meaning |
| --- | --- |
| `revision` | Integer to use as `expected_revision` for the next decision. It starts at zero. |
| `authority_revision` | Revision of the last goal, selection, pause or undo. It starts at zero. |
| `undo_target` | Decision UUID for an untargeted undo, or null. |
| `intent` | Exact checkpoint UUID or null. |
| `goal` | Verbatim owner text. The empty string means no active goal. |
| `paused` | Boolean. A pause stops permission to start work. It does not confirm process exit. |
| `drafts` | Same array as `open STORE list`, with all prior heads. |
| `decisions` | Receipts in increasing revision order. Each has `id`, `revision`, `op`, `reason`, `request_id`, `recorded_at` (Unix seconds), `basis` and operation fields. |
| `concerns` | Open observations. Each has `id`, `text`, `checkpoint` (UUID or null), `revision`, `pending` and `reason`. |
| `checks`, `releases` | Historical receipts with `checkpoint`, `purpose`, `manifest`, `current` (boolean), `available` (boolean or null), `verification` and `invalidated_by` (array of observation IDs). |

Send `{"op":"compare","left":"<checkpoint>","right":"<checkpoint>"}` to
compare any two retained manifests. The result has `left`, `right`,
`revision` and `changes`. Each change has `path`, `kind` (`added`, `removed`
or `modified`), `before` and `after`. The last two are complete manifest
entries or null. An empty array means equal file selections.

## Owner writes

Each write requires a fresh nonempty string `request_id`, an integer
`expected_revision` from status and a nonempty string `reason`. Supply the
operation fields at the top level. Clients can include `protocol` and
`project` on any request. They must match the service and store.

| `op` | Additional fields | Effect |
| --- | --- | --- |
| `goal` | `text` (string) | Preserve the wording. Use the empty string to withdraw it. |
| `select` | `checkpoint` (UUID) | Set intent even with open concerns. |
| `pause` | `paused` (boolean) | Pause or resume work. |
| `undo` | Optional `target` (decision UUID) | Reverse the latest active goal, selection or pause, or the named decision. |
| `observe` | `text`, optional `checkpoint`, optional `observed_at` (Unix seconds) | Open a pending report. Omit the checkpoint for project scope. |
| `resolve` | `observation` (decision UUID), `text` (disposition) | Close a report. Retain the report and require fresh checks. |
| `check` | `checkpoint`, `purpose` | Have the service verify the retained inputs for this purpose. |
| `release` | `checkpoint`, `purpose`, `check` (decision UUID) | Record a fixed local publication on the exact current check. |

For example, the first decision on an empty project can be
`{"op":"goal","text":"Keep the upper edge fixed.","request_id":"goal-1","expected_revision":0,"reason":"Retain the mounting position."}`.
The result is the decision receipt with the new `revision` at the top level.
Read status again to refresh the view. Repeat an identical request to recover
a lost receipt, even if the revision has moved. A changed body under the same
ID fails with `request_mismatch`. On `refresh_required`, inspect status before
making another decision.

The service holds an exclusive lock during each operation, including a full
file check. In the CLI, `pause` and `observe` wait up to three seconds for the
lock. Other operations extend the wait in steps of three seconds while the
modification time of `project.sqlite` advances, up to 12 seconds in total.
The Rust call `Project::open` does not wait. A `store busy` error means that
the request did not run. Retry with the same request ID and body. In particular,
a failed `pause` leaves work authorized and a failed `observe` creates no
pending report. Confirm the receipt. If the retry returns `refresh_required`, refresh the
overview and submit the decision on that basis with a new request ID.

The service rejects duplicate keys, unknown action fields and unsupported
operations. A draft and an owner decision cannot share a request ID. Captures
and branches advance the draft sequence independently. They do not change
intent or advance the owner revision. On a draft-only store, reads leave
the schema unchanged. The first decision adds the decision tables in its
transaction. The optional protocol and project fields do not affect the
identity of a retry after the service validates them.

Each receipt records the owner, reason and prior `basis`. The basis includes
the previous revision, draft sequence, intent, active goal decision ID,
pause state, authority revision and open observation IDs. A selection also
records the manifest. Undo adds a receipt with `target` and `reverses`. It keeps unrelated
changes. A later active choice of the same kind causes `undo_conflict`.
Observations, releases and external actions cannot be undone.

## Verification scope

The service supports `source-review` for byte integrity of the retained source
and `restore` for a verified local test restore. Use the same purpose for the
check and release. A release only records the local decision. It sends nothing.
Other purposes, including physical performance and manufacturing, are
unsupported. The service accepts no client verdict.

For `source-review`, the service verifies the manifest digest and reads every
object to check its size and SHA-256 digest. For `restore`, it additionally
materializes a private tree under staging and compares a new capture with the
original entries. This can require another copy of the files. Each test
reserves a new `staging/.etrad-<project-uuid>.restore-<random>` directory.
Before copying files the service marks the private directory and its `tree`
child by device and inode. On reopen it clears an interrupted copy only if
both directories still match the marker. It removes the tree before the
marker. Unmarked directories, symlinks and unrelated names remain untouched.
They do not block retries.

Each check records the method version,
evaluator, outcome and scope. Release repeats verification and requires the
recorded check for this exact checkpoint, even if a branch has identical files.
Both operations return `physical_credit: false`. Release allows no exceptions
and records an empty `exceptions` array.

The receipt time and revision record when the service learned of an observation.
Use `observed_at` for the time of the event. An observation only acknowledges
the text. A scoped report affects every checkpoint with that manifest. Use
project scope when the affected inputs are unknown. Open reports block checks
and releases in scope. A later report makes an earlier result noncurrent,
even after resolution. A new check is necessary. Status reads the checked
objects again. It reports `verification` as `verified` or `unavailable`. If
verification fails, it sets `available` and `current` to false. Check
`current` before relying on an earlier result. The original decision remains
in `decisions` with its original outcome.

## Integrating service modules

Register each module in `service/src/lib.rs`. Add its supported operations
to the match in `Project::api` in `service/src/api.rs`. Return an object.
The common handler checks the project and protocol and adds them to the
response. Each module must reject unknown action fields and validate its
own authority. For example, route `evidence.*` to `self.evidence_api(request)`.
To include the evidence view in `status`, pass the assembled owner state to
`self.evidence_status(&status)`. Do not call `status()` from that view.

Use `self.api_revision()?` to read the current revision. On a dependent write,
check the original receipt first. Check the expected revision under an
immediate transaction. Call `self.bump_revision()?` once inside that
transaction and commit the receipt with the change. The project lock covers
one local operation. Do long work before the transaction.

Read `self.overview()?` for authority without checking file bytes. Keep
object readers and evidence evaluation out of this path. Pin the assignment
to `authority_revision` when granting it. Recheck
the generation and `paused` before each dispatch and before accepting work.
Any successful `goal`, `select`, `pause` or `undo` advances the generation,
even if the owner returns to the previous value. A resume requires new
authority. Check relevant intervening observations separately against the
assignment basis. Preserve late output as a draft on its original basis.
