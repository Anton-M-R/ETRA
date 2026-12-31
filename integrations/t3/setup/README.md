# Run the offline T3 trial on a Mac

Use this setup for Codex with a local model. For your usual providers,
use [ETRA Workbench](../fork/README.md) in a separate profile.

Use [etra-t3-start](etra-t3-start) from the ETRA 0.3.1 source or unpacked
archive. Keep the directory in place. The launcher uses its service,
bridge, isolation tool and native checks. It builds a separate T3 web app
with its own home. Your installed T3 app, accounts and settings stay separate.

Use a disposable ETRA store and a saved checkpoint for the first trial.
The bridge creates a writer for each conversation and saves checkpoints
**in the selected store**. Never select a live store for a trial.
T3 gets an empty project folder. Do not add a source folder, import
sessions, or sign into a provider.

## Install once

Use macOS with `/usr/bin/sandbox-exec`, Python 3.11 or later, Git, Node,
pnpm and the standalone Codex CLI on `PATH`. T3 specifies Node 26.15.1
and pnpm 12.26.0. This build also ran on Apple silicon with Node 24.22.2
and pnpm 11.19.0, which selected the pinned pnpm version. We used Codex
0.180.0. For a local GGUF model, install `llama-server` on `PATH`.
The [local model helper](../live/local_model.py) was tested with version
1.1.1. A local model needs support for tool calls.

Run these commands from the archive or source root. In a checkout, set
`ETRAD_BIN` to the absolute path of the [service you built](../../../README.md#build-from-source).

```sh
start="$PWD/integrations/t3/setup/etra-t3-start"
"$start" install
```

The installer downloads [T3 Code v0.1.18](https://github.com/pingdotgg/t3code/tree/54edf6af83e72fefa86c2977afdd762b9075101c)
and verifies the Git commit. It applies the [ETRA patch](../t3-v0.1.18.patch),
installs the locked build dependencies and builds the client and server.
Allow several minutes for the build. On our test Mac the installation used
3.4 GiB. The temporary package cache used another 4.4 GiB. If you have the Git
tag locally, `install --source /path/to/repository` clones it into the new
home. The package download still needs network access.

The default home is `~/Library/Application Support/ETRA T3`. To use
another location, put `--home "/path/to/new folder"` before each command,
including `install`. Use a new folder name in an existing parent outside
repositories, projects, stores and profiles. Each home holds one project.

## Select a saved checkpoint

To list saved work in your test store, run the following command.
Choose the `checkpoint` of the proposal you want. Unsaved changes in its
working folder are absent from this checkpoint.

```sh
store=/absolute/path/to/test-store
printf '%s\n' '{"op":"native.list"}' | "${ETRAD_BIN:-./etrad}" api "$store" | python3 -m json.tool
"$start" bind --store "$store" --checkpoint CHECKPOINT_UUID
```

The offline T3 command creates the **ETRA** project. The launcher compares its
ID with the bridge registry and the separate `etra-required` file before each
launch. The managed server also records the ID in its database. It rejects
unmanaged work. Do not run its server directly.

## Start a session

From the same directory, this is the only command you need after setup.

```sh
integrations/t3/setup/etra-t3-start launch --model /absolute/path/to/model.gguf
```

Use a trusted local file. The launcher starts an offline model server on
`127.0.0.1` for this session. It uses one slot and a 16,384-token context.
We tested Qwen3.5-4B-Q4_K_M. Other models can differ in tool support and
chat templates.

T3 starts on a separate loopback port and prints a one-time pairing URL.
Keep this URL private. If Google Chrome is installed in Applications, the
launcher opens it with a separate browser profile. If T3 asks for a
**Pairing token**, paste only the text after `#token=` and select **Continue**.
You can also add `--no-browser` and open the full URL in a private window.

Open a new conversation in **ETRA**. Use **Project folder** and Codex.
Check the model name before sending. The composer can show **Full access**.
The [macOS isolation launcher](../isolation/README.md) still limits the worker.
Wait for the save notice before you stop.
Press Control-C in the launch terminal to stop T3 and the model it started.
Closing the browser window alone leaves the server running.

### Use a model server you already operate

Use a trusted local Responses API on `http://127.0.0.1:PORT/v1`. Its operator
can read prompts and file contents. The launcher checks TCP availability.
It cannot verify the operator or the model. Never forward the port.
The server must work without giving the worker credentials.

```sh
"$start" launch --responses-port 8080 --model-name MODEL_ID
```

You can also set `T3_ETRA_RESPONSES_PORT` and `T3_ETRA_MODEL` before
`launch`. The launcher leaves this external service running when T3 stops.

## Check the result and recover

For a real trial, ask the model to write a short line to a new file.
Check the save notice. Run `native.list` again. The new `t3-` proposal
must have its own destination and a saved checkpoint. Verify the file in
that destination and check the original remains unchanged. Stop T3, launch
it again and reopen the same conversation. Check that the edit is still there.

- To start new conversations at a different checkpoint, stop T3 and repeat
  `bind` with the same store. Earlier conversations keep their writers.
- If the first bind stops early, repeat it. A matching registry and project
  let `bind` repair a missing or incomplete marker. If the registry is lost
  or the IDs disagree, restore a matching backup. Keep the installation
  home and store together in backups. Stop T3 and the writers first.
- If a save fails, preserve the writer. See [bridge recovery](../bridge/README.md#recovery)
  before moving files. Never empty the project placeholder to recover work.
- If the patch or server changes, keep the old home. Use a new home with
  the matching archive. Do not copy accounts, settings or databases from
  another T3 installation.

The launcher keeps the project placeholder empty except for Finder metadata.
The [write limits](../README.md) still apply. The model service, T3 server
and owner tools run on the trusted side. The worker restrictions do not
protect against another process that runs as the owner.

## Verify the launcher

In a checkout, build the local service first. The launcher looks for the
archive's `./etrad`, then `service/target/debug/etrad`. Set `ETRAD_BIN`
before binding to select another executable.

```sh
cargo build --locked --manifest-path service/Cargo.toml
python3 -B integrations/t3/setup/test_setup.py -v
```

The default tests run offline. To include a real T3 build, bind, two server
starts and recovery checks, supply a local Git repository with the tagged
commit. The test downloads dependencies and creates its own test store.
It uses a loopback socket for readiness and does not send a model request.

```sh
ETRA_T3_TEST_SOURCE=/path/to/t3code python3 -B integrations/t3/setup/test_setup.py -v
```
