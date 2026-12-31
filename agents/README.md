# Agent coordination

The service in `service/src/agents.rs` holds delegations, claims, grants, cost
reservations and retained results. The Python files here are its clients.
`etra_mcp.py` gives one worker a narrow MCP interface. `etra_host.py` runs
delegated work for the owner. Both need Python 3.11 or later and nothing else.

Every operation goes through `etrad api STORE` with one JSON object on stdin.
The [owner contract](../service/docs/decisions.md) defines the transport, the
goal, pause and the other owner decisions.

## Protection

`agent.status` reports `"protection": "advisory"`. Access to `etrad`, the store
or the host command is owner access. A grant limits a worker only while the
worker has no other route to the store, such as a shell under the same user.
Run a worker in the restricted guest, or give it only the MCP tools. ETRA
cannot detect an unrestricted shell.

## How work runs

1. The owner sets a goal and calls `agent.delegate` with a mode, questions,
   models, limits and data scope.
2. The host asks `agent.next`, creates the assignment and calls `agent.start`.
   The reply has the attempt, a grant and a complete brief.
3. The worker holds the grant. It can read, propose and submit.
4. The owner evaluates a submitted result. Acceptance covers the deliverable
   only. It adds no engineering credit, changes no intent and releases nothing.

| `mode` | What ends the work |
| --- | --- |
| `assess` | An accepted answer for each question. Workers cannot submit design files. |
| `alternatives` | An accepted result for each question. Selection stays with the owner. |
| `pursue` | The owner accepts a result with `goal_met`, or a limit or blocker stops it. |

`assess` and `alternatives` are complete when each question has an accepted
answer, even if other assignments are still queued.

Each delegation is pinned to `authority_revision` from the owner status. A
`goal`, `select`, `pause` or `undo` decision moves it and permanently revokes
every earlier delegation and grant. Resuming after a pause does not restore
them, even if no agent call happened in between. Draft captures and
observations do not revoke. The owner delegates again to continue. Earlier
results appear in the new brief as predecessor material. A new brief includes
the content of an earlier attempt only when the new delegation covers the read
scope that was recorded on that attempt. Otherwise `predecessor.attempts` marks
it `withheld`, and its `question`, `approach` and `reason` are null.

In an ordinary brief, `predecessor.results` starts with the accepted answers of
the assignments in `depends_on` from the same delegation, even if they answer
another question. A review stays independent. Its brief has the reviewed result
in `reviewing` and no predecessor results or attempts.

`basis.concerns` includes open observations from both inputs of each merge in
the assignment base's history. A shared observation appears once. If the
delegation excludes its checkpoint, the brief marks it `withheld` and sets
`text` to null. After an upgrade, use `agent.brief` to refresh a live attempt.
Replaying `agent.start` returns the original brief.

`recovery.backup` and `recovery.restore` end all grants in the copy. If a store
was copied in another way, call `agent.recover` before any other agent work. It
also marks every outstanding action unknown and removes the raw grants from
saved receipts. If it is the first agent call on the copy, this includes
reservations of expired attempts, because the original store can have sent them.
Settle them later with `agent.settle`. In a normal store the receipt of
`agent.start` keeps the grant for a lost reply, so protect the store file.

## Request rules

Each write needs a nonempty `request_id`. An identical retry returns the first
receipt with `"replayed": true`. A different body fails with
`request_mismatch`. Unknown fields are refused. Times are Unix seconds and
durations are seconds. Errors start with a code, such as `revoked: ...`.

| Code | Response |
| --- | --- |
| `refresh_required` | Read status again. New records or a new revision exist. |
| `revoked`, `denied` | Stop. Submit retained work if any. It is kept as late. |
| `duplicate_claim` | The message names the equivalent open assignment. |
| `effect_unknown` | Reconcile the named action. Never resend it. |
| `budget_exceeded`, `exhausted` | A limit of the delegation is reached. |
| `model_unavailable` | The exact model is not delegated. ETRA never substitutes. |

## Owner and host operations

These use the owner channel. Requests that carry a `grant` are refused here.

| `op` | Fields (optional in brackets) | Effect |
| --- | --- | --- |
| `agent.delegate` | `expected_revision`, `purpose`, `mode`, `deliverable`, `stop_rule`, `questions`, `models` [`checkpoints`, `read_paths`, `destinations`, `budget`, `max_attempts`, `expires_in`, `worker_may_open`, `acknowledge_unknown`] | Creates `delegation`. Needs an active, unpaused goal. |
| `agent.assign` | `delegation`, `question`, `approach`, `next_check` [`role`, `base`, `reviews`, `strongest_alternative`, `known_gaps`, `depends_on`] | Creates `assignment`. |
| `agent.accept` | `assignment` | Makes a worker's proposal, or a parked assignment, ready. |
| `agent.next` | `delegation` | `action` is `start`, `assign`, `wait` or `stop`, with a `reason`. |
| `agent.start` | `assignment`, `provider`, `model` [`lease_seconds`, `workspaces`] | Returns `attempt`, `grant` and `brief`. Pass `workspaces` from `native.sync`. |
| `agent.report` | `attempt`, `process` [`handle`, `reported_model`, `note`] | Records what the host observed: `launched`, `running`, `exited` or `unknown`. |
| `agent.stop` | `reason` and one of `attempt`, `assignment`, `delegation` | Revokes authority. Reports process state and effects separately. |
| `agent.reserve` | `attempt`, `destination`, `operation`, `input_sha256`, `maximum` | Holds the maximum cost. Returns `action`. |
| `agent.dispatch` | `action` | Rechecks authority, budget and unknown actions, then records dispatch intent. Send only on a direct reply without `replayed`. |
| `agent.settle` | `action`, `outcome`, `evidence` [`actual`, `provider_reference`, `reported_model`] | `settled` (needs `actual`), `not_sent` or `unknown`. |
| `agent.evaluate` | `assignment`, `result`, `disposition`, `reason` [`acknowledged`, `goal_met`] | `accepted` or `rejected`, for the timely answer only. `goal_met` applies to `pursue`. |
| `agent.status` | [`delegation`] | Delegations, assignments, attempts, effects and result summaries. |
| `agent.result` | `result` | One complete retained result. |
| `agent.lookup` | `request_id` | The original receipt after a lost reply, always with `replayed`. |
| `agent.recover` | `reason` | Revokes every active delegation. Marks each outstanding action unknown. |

`agent.next`, `agent.status`, `agent.result` and `agent.lookup` are reads.
`agent.lookup` takes the ID of the original request.

Delegation fields:

- `models` is a list of `{"provider","model","reported_as":[...]}`. Use
  `reported_as` when the provider reports a dated name for the same model.
- `checkpoints` lists the drafts a worker can read. `read_paths` lists path
  prefixes inside them. An empty string permits every path. Both default to
  none.
- `destinations` lists external services that can receive this data. It is
  empty by default. `budget` is `{"unit","limit"}` with an integer limit.
- `max_attempts` defaults to 3 and `expires_in` to 28800.
- `worker_may_open` lets a proposal on a delegated question start without
  another decision. It has no effect in `assess` mode.
- `acknowledge_unknown` accepts only the IDs of actions that are `unknown` now.
  Any other ID, such as a reserved, dispatching or settled action, fails with
  `invalid_request`. A delegation with a budget must list every unknown action,
  or it fails with `effect_unknown`. The delegation keeps this list. An action that
  becomes unknown later, in any delegation, blocks spending until it is settled
  or a new delegation accepts it.

`role` is `ordinary`, `alternative` or `review`. One open assignment can exist
per question, approach and base. An alternative needs a different approach. A
review names the result in `reviews`. The attempt records whether the reviewer
used a different model or only a fresh session.

The worker's own `reported_model` is a claim. A name outside the delegation at
any point blocks acceptance, unless the host confirmed the model itself.

## Worker operations

Each carries a `grant`. Nothing else is available to a worker.

| `op` | Fields | Effect |
| --- | --- | --- |
| `agent.brief` | none | Current brief. Moves the attempt's basis to the present. |
| `agent.heartbeat` | [`lease_seconds`] | Extends the lease, up to the end of the delegation, and lists relevant new records. It never shortens a lease. |
| `agent.files` | `checkpoint` | Permitted manifest entries and the count withheld. |
| `agent.read` | `checkpoint`, `path` [`offset`, `limit`] | Verified bytes as `text` or `base64`, up to 65536 at a time. |
| `agent.propose` | `request_id`, `question`, `approach`, `next_check`, `reason` [`role`, `reviews`, `known_gaps`] | Proposes an assignment on the same base. |
| `agent.submit` | `request_id`, `outcome`, `summary` [`evidence`, `limits`, `next_check`, `files`, `trigger`, `reported_model`] | Retains a result. |

`outcome` is `progress`, `answered`, `failed` or `blocked`. All but `progress`
end the attempt. `files` is a list of `{"path","text"}` proposals against the
base. `trigger` names the `observe` or `resolve` that would reopen a blocked
question, for example `{"op":"observe","checkpoint":"<uuid>"}`. The question then stays parked until
a matching decision arrives, and reopens once for it. A `resolve` matches the
checkpoint of the observation that it closes.

A submission after revocation or expiry is kept with `standing: "late"`. The
reply contains no new records, and its model report is ignored. Other
values are `current`, `refresh_required` with `new_records`, and `superseded`
after a later goal, selection, pause or undo. Late and superseded results cannot be accepted.

## Host command

```sh
python3 agents/etra_host.py STORE COMMAND ...
```

It finds the service in `ETRAD_BIN`, then `../etrad` next to the `agents`
directory, then `etrad` on `PATH`. Each success prints one JSON object on
stdout. A failure prints `error: CODE: detail` on stderr and exits with 1.
A usage error exits with 2. `STORE` is an existing project store.

| Command | Purpose |
| --- | --- |
| `describe` | List each adapter and what it supports, cannot do, or has not confirmed. |
| `delegate FILE` | Send the `agent.delegate` fields in a JSON file (`-` for stdin). The command adds `request_id` and `expected_revision` if they are absent. |
| `handoff DELEGATION --provider P --model M --out DIR` | Reconcile working copies, start the next assignment and write an offline package. Needs no key or network. |
| `collect DIR` | Submit `DIR/result.json` and end the attempt. |
| `run DELEGATION --adapter A --model M ...` | Repeat until the delegation stops. Needs `--allow-network` for a paid provider. |
| `draft RESULT PROPOSAL DESTINATION` | Fork the base into a new directory with `native.fork`, apply the proposed files and save a new draft. It selects nothing. |

### External and offline handoff

`handoff` accepts `--approach`, `--next-check` and `--base` for a question that
has no assignment yet, and `--lease SECONDS` (default 86400). `--provider` and
`--model` must match the delegation exactly. The output has `attempt`,
`assignment`, `lease_expires`, `directory` and `files`. It does not print the
grant. `DIR` must be new, with an existing parent. It contains:

| File | Content |
| --- | --- |
| `BRIEF.md` | Instructions for a fresh worker, with the full brief. |
| `brief.json` | The same brief as data. |
| `files/` | A copy of each file the delegation permits. Edits here change nothing in ETRA. |
| `mcp.json` | MCP server configuration for this attempt. |
| `grant` | The worker's grant, mode 0600. It is a secret until the lease ends. |

A connected worker uses the tools from `mcp.json`. An offline worker writes
`result.json` in `DIR`:

```json
{"outcome": "answered", "summary": "A 2.5 mm opening leaves 0.5 mm.",
 "evidence": ["files/opening.txt"], "limits": ["Not measured."],
 "next_check": "Measure the plug.", "files": [{"path": "opening.txt", "text": "width_mm=2.5\n"}],
 "reported_model": "the model name the worker observed"}
```

The fields are those of `agent.submit`. Only `outcome` and `summary` are
required. `collect` prints the submit reply. Repeating it returns the same
receipt with `replayed`. If the owner intervened in the meantime, the result is
kept and `standing` is `late`. `handoff` returns the error `stopped: REASON`
when nothing is ready.

### Connect an external agent

Pass `mcp.json` to an MCP client and give it `BRIEF.md` as the first prompt.
Disable the client's own shell, file and web tools. Otherwise the worker has
owner access through the shell and the work is advisory. The client owns its
login, cost and data transfer. ETRA neither starts it nor limits its cost.
`etra_mcp.py` accepts protocol 2026-07-28 and the older `initialize` handshake
from 2025-11-25, 2025-06-18 and 2024-11-05. It has six tools: `etra_brief`,
`etra_heartbeat`, `etra_files`, `etra_read_file`, `etra_propose` and
`etra_submit`.

### Use a paid provider

This command sends the brief and every file that the model reads to the
provider. It costs money.

```sh
export OPENAI_API_KEY=...      # or ANTHROPIC_API_KEY for --adapter anthropic
python3 agents/etra_host.py STORE run DELEGATION --adapter openai --model MODEL \
    --allow-network --price-input USD --price-output USD
```

All of these are necessary: `--allow-network`, a key in the environment, prices
in USD per million tokens, the provider in `models` and in `destinations`, and
a budget with the unit `usd_micros`. The service never sees the key.

Before each call the host reserves the largest cost that your prices allow. It
counts one token per request byte, 8192 tokens for hidden provider input, and
`--max-output-tokens` (default 16000). A long run therefore needs a budget well
above its real cost. The bound is wrong if your prices are too low or if the
provider charges for something else.

The host sends each request once. A lost reply leaves the action `unknown` with
its full hold, and the run stops with `effect_unknown`. Check the provider's
records, then call `agent.settle`. A reply that names another model revokes the
attempt and parks the work. For Anthropic, refusal fallbacks stay off because
they would let another model answer.

The output is the last `agent.next` reply plus `attempts`. Other stop reasons
are `not_sent`, `provider_refused`, `budget_exceeded`, `no_submission` and
`turn_limit`. Text without a submission is kept as progress. `--lease` defaults
to 1800, `--timeout` to 600 and `--max-turns` to 24. Keep the lease above the
timeout.

### Let a model run commands

`run --guest` adds one tool, `etra_guest_run`. It runs a command through the
[protected worker](../worker/README.md) in a new guest and keeps the files as a
draft. The guest gets the complete base tree, and the model sees the end of
each log. The delegation must therefore permit every path with `""` and use a
mode other than `assess`. It also needs a checkpoint, and each assignment needs
a `base`. Otherwise the host stops with `missing_input` before it starts an
attempt or sends a request. The host checks authority every `--poll` seconds and
interrupts the guest after a revocation. There is no host shell tool.

The host passes `ETRA_WORKER_HOME` and `ETRA_WORKER_MAX_JOBS` to the worker. Set
the first if the tool image is not in `~/.etra-worker`, and the second to change
the number of VMs that can run at the same time. The host does not pass provider
keys.

## Limits

- The protection is advisory. The service cannot tell the owner from another
  program that runs under the same user.
- A pause prevents the next call. It cannot recall one that is in progress. The
  model works without a check between calls, and only the next call is refused.
- ETRA detects exact duplicate questions after case and space changes. It does
  not detect two texts with the same meaning.
- Hosted providers can keep data under their own terms. `store: false` is set
  for OpenAI.
- `agent.next` handles one delegation. There is no scheduler, background
  process or shared limit across projects.
- No live provider call has been made. The adapters follow the published
  formats and are tested against a local stand-in.

## Tests

```sh
cargo test --locked --manifest-path service/Cargo.toml --test agents
ETRAD_BIN=/absolute/path/to/etrad python3 agents/tests/test_agents.py
```

The Python tests use only the loopback interface and temporary stores. They can
run one class at a time, for example `test_agents.py BrokerTests`.

`LiveGuestTests` runs commands in real VMs through `worker/etra_worker.py`. Only
the provider is simulated. The tests are skipped unless `ETRA_AGENTS_LIVE_HOME`
names a worker home where `setup` has made the default image. Use a separate
home, because the job records stay there.
