# macOS worker isolation

Use the [isolated T3 installation](../README.md) with a disposable project.
The [launcher](etra-isolate) applies a macOS Seatbelt profile to the whole
Codex app-server or terminal process before it starts. Children inherit the
profile. The launcher has no unrestricted mode.

| Role | Assigned copy | Other writable files | Network |
| --- | --- | --- | --- |
| `terminal` | Read and write | Terminal home and scratch files | None |
| `provider` | Read and write | Provider home, scratch files and session | One local TCP port |
| `provider-readonly` | Read only | Separate home and scratch files, same session | One local TCP port |

The terminal remains a separate writer when a provider is read only.
Each home is a private sibling of the copy. The two provider modes share
the writer's Codex history so the same conversation can resume. Treat all
these files as worker data. ETRA does not capture them as engineering
history. Keep owner files, credentials, the registry and the store outside
the workspaces and software directories.

## Launch contract

Only the trusted server selects the role, writer and executable. It must
verify the project and checkpoint through the [bridge](../bridge/README.md).
Set `T3_ETRA_ISOLATE` to the absolute path of the packaged launcher. Pass
separate arguments. Use the canonical path and decimal device and inode
numbers from the verified directory.

```text
etra-isolate terminal WRITER DEVICE:INODE -- /absolute/shell [ARG ...]
etra-isolate provider WRITER DEVICE:INODE -- /absolute/codex app-server
etra-isolate provider-readonly WRITER DEVICE:INODE -- /absolute/codex app-server
```

Use pipes, a PTY or `/dev/null` for standard streams. The launcher closes
other descriptors and replaces the environment. It checks the writer and
rejects hard links. Tools that need hard links can fail. If a link was
already present, stop the workers and replace the named link with an
independent copy before you resume. Keep the original data for comparison.

For Codex, pass `T3_ETRA_RESPONSES_PORT` from the trusted server. The
launcher selects `http://127.0.0.1:PORT/v1` as the base URL for provider
`etra`. T3 selects the model. The endpoint must accept Responses requests
without a client credential. Use a trusted local model or a dedicated
proxy. Keep it running until all workers stop. Every provider child can
reach that port. The policy cannot check the listener's identity, restrict
HTTP paths or enforce a cost limit. Never use a port that serves host tools.

Start a new process for each writer and access mode. Stop the previous
process before changing access. Use Codex `externalSandbox` with restricted
network access inside this profile. A second Seatbelt profile failed with
exit code 71 on the test Mac. Never retry outside the launcher.

The profile hides the writer's top-level `.codex` directory from Codex.
The launcher disables apps, plugins, hooks and web search. Do not pass
account settings, host MCP servers or host actions to the worker. Use
`$ETRA_NATIVE_RUN` for the [read-only native helper](../../../qualification/native/README.md).

## Check the boundary

Run the [tests](test_isolation.py) from the ETRA root. Use Python 3.11 or
later for the tests. The launcher needs `/usr/bin/python3` and
`/usr/bin/sandbox-exec`. Test again after an OS or tool update.

```sh
ETRA_TEST_CODEX="$(command -v codex)" python3 -IB integrations/t3/isolation/test_isolation.py -v
```

The tests use disposable markers, child shells, a real Codex app-server
and a local synthetic Responses service. They skip Codex when
`ETRA_TEST_CODEX` is absent and skip the KiCad check without KiCad.
They skip the suite outside macOS. A skip supplies no evidence. See the
[local model trial](../live/README.md) for a generated command.

The KiCad check uses a board outline with no findings. KiCad 10.0.0 also
aborted on a populated test board with and without schematic parity.
The crash reached a macOS GUI call. See [KiCad issue 25411](https://gitlab.com/kicad/code/kicad/-/work_items/25411).
Treat an aborted check as incomplete. Do not grant the worker GUI access.

## Limits

The OS restricts these processes. T3, the bridge, the owner session and
the endpoint remain trusted. The launcher does not authenticate a caller
or authorize a path. External editors, independent shells and other
server actions retain their own permissions. The profile permits reads of
system and tool files. It relies on stable paths. Do not move or replace a
writer, its parent or its mounts while any worker or child can still run.

This trial cannot qualify owner approval or protection from an unrestricted
agent on the same account. [V19](../../../docs/specification/verification.md#v19)
and [T05](../../../docs/specification/verification.md#t05) remain blocked.
[V30](../../../docs/specification/acceptance.md#v30) also requires checks
outside the launcher.
