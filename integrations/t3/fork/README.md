# ETRA Workbench on a Mac

Use your usual T3 agents and models with a saved ETRA checkpoint. Workbench
keeps its own projects, settings and conversations. Your existing T3 app
and its conversations stay in place. You can also use ordinary projects
in Workbench. Only projects you bind through [etra-fork](etra-fork) get
ETRA working copies and save receipts.

Use a provider you trust with this project. A turn can send the brief,
prompts, files and tool results to the provider and incur charges. The
provider and its tools run with their host permissions. ETRA selects the
working folder. It cannot stop a trusted agent from acting outside that
folder. Use the [isolated trial](../setup/README.md) if you need a provider
that runs under the macOS sandbox with a local model.

## Build once

Use Apple silicon, the Xcode Command Line Tools, Rust, Python 3.11 or later,
Git and the fork's Node and pnpm versions. The fork specifies Node 26.15.1
and pnpm 12.26.0. Keep Python, Node and the agent CLIs on `PATH`.

Use a checkout of the [etra branch](https://github.com/Anton-M-R/t3code/tree/etra)
of `Anton-M-R/t3code`. Its base is T3 Code v0.1.18. The 0.3.1 checks used
commit `b93b90e88`. Keep the existing checkout
if you already have this branch. Do not apply the offline trial patch.
In the fork root, run these commands.

```sh
export T3_FORK="$(pwd -P)"
pnpm --filter . --filter 't3...' --filter '@t3tools/desktop...' \
  --filter '@t3tools/scripts...' --filter '@t3tools/oxlint-plugin-t3code...' \
  install --frozen-lockfile --ignore-scripts
CSC_IDENTITY_AUTO_DISCOVERY=false node_modules/.bin/vp run dist:desktop:etra
test -f apps/server/dist/bin.mjs
test -x 'release/etra/mac-arm64/ETRA Workbench.app/Contents/MacOS/ETRA Workbench'
```

Keep the build and the unpacked ETRA 0.3.1 archive in place. Workbench is
a local build with its own app identity. It has no official T3 update feed.
Use the [update procedure](../../../docs/install.md#update-workbench) to
check an upstream release and rebuild.

The build has an ad hoc signature, so macOS treats each rebuild as a
different app. On the first start after a rebuild, macOS can ask for your
login password to use `ETRA Workbench Safe Storage`. Workbench waits until
you answer. Choose **Always Allow** if you just built the app.

A Homebrew pnpm can add `@pnpm/exe` lines to `pnpm-lock.yaml` during the
build. Run `git checkout -- pnpm-lock.yaml` before you merge an update.

## Bind a project

Start with the [disposable project](../../../docs/testing.md#disposable-project).
For an existing ETRA project, back up the store and working files first.
Each saved turn writes to the selected store. Use an owner terminal and
quit Workbench before you bind.

From the ETRA archive root, list the saved working copies. Replace the
paths and choose the exact `checkpoint` of the proposal you want. Unsaved
edits are absent from this checkpoint.

```sh
export T3_FORK=/absolute/path/to/built/t3code
fork="$PWD/integrations/t3/fork/etra-fork"
store=/absolute/path/to/store
printf '%s\n' '{"op":"native.list"}' | ./etrad api "$store" | python3 -m json.tool
"$fork" bind --name "Sensor hub" --store "$store" --checkpoint CHECKPOINT_UUID
"$fork" launch
```

The first bind creates `~/Library/Application Support/ETRA Fork`. For a
different profile, put `--home "/path/to/new folder"` before each command,
including `bind` and `launch`. Use a new folder name in an existing parent
outside Git repositories, sources, stores and other T3 profiles. You can
pass `--t3 PATH` before the command instead of setting `T3_FORK`.

## Work in T3

Open **Sensor hub** and choose **Project folder**. Leave the empty project
folder under `projects/` alone. Each independent conversation gets a
separate copy under `workspaces/`. Do not add a source, store or working
copy as another T3 project.

Choose your provider and model in T3. The desktop uses your normal home
directory. The agent CLI can use its existing sign-in. If it asks you to
sign in, use its regular sign-in flow. Do not copy credentials, settings
or conversation databases. You do not need a local model or a model port.

For a bound project, T3 limits the requested agent permissions to
`auto-accept-edits` or lower. Check the provider's actual permissions
before you allow a tool call. The [conversation terminal](../isolation/README.md)
has a separate sandbox. It can write to the assigned copy even when the
agent needs approval. Closing the terminal alone does not save edits.

The `t3` command in a terminal belongs to your existing T3 app. For
Workbench, run `t3/bin/t3` in its profile folder instead.

Check the opening and save receipts. Verify the changed files in ETRA.
For a [restart check](../../../docs/testing.md#check-the-saved-edit),
quit Workbench after the save. Run `"$fork" launch` again from the same
shell and reopen the conversation. Always use the launcher. Keep the
terminal open while Workbench runs.

To select a new starting point, quit Workbench and repeat `bind` with
the same name and store and a new checkpoint. Existing conversations keep
their files. To add another managed project, use another name and store.
To add an ordinary project, use T3's usual project picker.

## If a check fails

The launcher uses the fork's offline `project add` command for each new
project. It checks the T3 project ID and folder against `fork.json`, the
bridge registry and `t3/userdata/etra-required`. The server also remembers
the IDs and provider mode in its database.

If T3 cannot register an additional project, the launcher removes its empty
folder and the other projects still open. Fix the cause and repeat the bind.
If a bind stops midway or the records disagree, keep the files. Do not
remove a marker, change a database or start stock T3 on this profile.
For an interrupted first setup, choose a new home. For an existing
profile, restore a matching [backup](../../../docs/install.md#update-and-recover)
of the stopped profile. Preserve newer edits separately.
See [bridge recovery](../bridge/README.md#recovery) for a failed save.

### Restore a profile

If you only renamed the profile folder, rename it back. You can launch it
at once.

Copied files get a new folder identity, so ETRA does not trust them until
you check them. Put the copy at the original profile path and keep the
original stores in place.

1. Repeat `bind` for each project with the same name and store. The launch
   stays blocked until you have done this for every project.
2. Move the copied folder of each existing conversation out of `workspaces/`.
   ETRA restores the last save at the same path when you resume the
   conversation. Edits after that save stay in the folder that you moved.

If you also restored a store from a service backup, use a fresh profile
instead. Bind the restored store there and start new conversations.

## Verify the launcher

In an ETRA source checkout, build the local service first. The launcher
uses the archive's `./etrad` or the checkout's `service/target/debug/etrad`.
Set `ETRAD_BIN` before binding to choose another executable.

```sh
cargo build --locked --manifest-path service/Cargo.toml
python3 -B integrations/t3/fork/test_fork.py -v
ETRA_T3_TEST_FORK="$T3_FORK" python3 -B integrations/t3/fork/test_fork.py -v
```

The default tests run offline. The last command also runs the built T3
project CLI and the real bridge on disposable files. A stand-in desktop
checks the launch settings. These tests do not start a provider or
verify the desktop UI.
