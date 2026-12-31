# T3 bridge

`etra-t3` gives each T3 conversation its own working copy. It returns an
engineering brief before a provider turn and a save receipt after the turn.
It never uses the original project as a fallback. Use Python 3.11 or later on
`PATH`, a [T3 build with ETRA support](../README.md) and the matching 0.3.1
`etrad`. Bind checks for `native.brief`. An older service cannot supply it.

## Set up

Use [t3etra](../fork/README.md) for normal T3 providers or the
[patched web client](../setup/README.md) for the offline macOS trial.
Both helpers create the independent project records and the bridge binding.
The command below creates only a bridge binding. Use it with the owner
account to test the bridge separately.

```sh
export T3_ETRA_REGISTRY=/abs/owner/registry.sqlite
etra-t3 bind --project-id T3_PROJECT_ID --store /abs/STORE \
    --checkpoint CHECKPOINT_UUID --workspaces /abs/WORKSPACES --etrad /abs/etrad
```

Set the same `T3_ETRA_REGISTRY` for the T3 server. The first bind creates the
registry. Its parent folder must exist. Bind creates the workspace folder if
necessary and adds an `etra-*` folder for this project. Do not rename it.
Keep both outside Git repositories, the store and the original project. Bind
checks both paths before it writes to either. Use one store for each T3 project.
The first bind commits the registry in a private folder. An exclusive rename
publishes it only if the destination is still free. If the process stops or
the reply is lost, repeat the same bind. A retry can use the published file
even if the process stopped before it removed the temporary folder.
Keep the registry as a regular file with one name. The bridge refuses symbolic
links and files with more than one hard link.

Repeat bind to change `--checkpoint` or `--etrad`. A new checkpoint applies only
to new conversations. Bind refuses a different store. It accepts a
different workspace folder only before the first conversation starts.

Before an upgrade, stop T3 and back up the registry and store together.
The first managed request upgrades a version 2 registry to version 3 in one
transaction. Existing writers use their last fork as the comparison base.
An unmanaged lookup leaves the registry unchanged. An older bridge cannot
read version 3. To roll back, restore the matching backup and binaries.
Keep newer working copies separate so you can recover later edits.

## T3 contract

T3 runs the bridge without arguments and sends one JSON object on stdin.

```json
{"op":"prepare","project_id":"P","thread_id":"T","query":"Check the wheel spacing"}
```

`op` is `prepare` or `capture`. `parent_thread_id`, `interrupted`, `terminal`
and `resume` are optional. Omit an absent field. At most one of the last three
can be `true`. Only a provider `prepare` can include the optional `query`
string. The bridge uses up to 500 characters to focus the brief. It sends
them to the local service on stdin. It does not log or save the query.

Every managed reply includes `managed`, `cwd` and `checkpoint`. The checkpoint
identifies the last verified save. A provider `prepare`, including a resume,
also returns `brief`. A terminal lookup receives no brief. A capture returns
the number of paths that changed during the turn, up to eight relative path
examples and the interruption state of the saved checkpoint.

```jsonl
{"managed":true,"cwd":"/abs/path","checkpoint":"UUID","brief":"…"}
{"managed":true,"cwd":"/abs/path","checkpoint":"UUID","changed":["cad/frame.py"],"changedCount":1,"interrupted":false}
```

Pass the brief to the provider as untrusted project data. Quote path names
when displaying them. Keep owner settings, the registry and the full
service response out of the provider environment and conversation.
The brief can contain excerpts from retained files and owner decisions.
Only send it to a provider authorized to read that project.

An unbound project gets `{"managed":false}`. Check the
[independent project records](#lost-configuration) before using its usual path.
Each failure has a nonzero exit, a message on stderr and no stdout. T3 must
stop the work. Never substitute the original project or another folder.

A successful call can also write a short summary to stderr. A line that starts
with `etra-t3: not saved:` has the number of paths that ETRA cannot restore and up
to three examples. Show it to the user. A line that starts with `etra-t3: check:`
does the same for gaps in the saved files. Long names are shortened. Each line
names the proposal and has a short digest of its complete list, so a repeated
line has nothing new. t3etra shows it once per conversation. The owner can get the complete `excluded` and `gaps` lists
from the service.

```sh
echo '{"op":"native.status","proposal":"PROPOSAL"}' | etrad api /abs/STORE
```

- **`prepare`** creates or checks the working copy. It saves edits that an
  earlier turn left behind and marks them as interrupted. A new child starts
  from its parent's present files, which are saved first. If the parent's turn
  is still open, new edits in that save are marked as interrupted.
  The brief compares the saved work with the checkpoint bound when this
  conversation started. Children inherit that comparison base. A restored
  copy keeps it. A new binding affects only new independent conversations.
- **`prepare` with `resume: true`** settles the previous turn before a new provider
  starts. It saves or restores in the same way as `prepare`, but does not start a
  turn. Send it only from the server, and only if no provider process runs for
  this conversation. It can replace a lost folder that such a process still uses.
  Send an ordinary `prepare` next to start the turn.
- **`prepare` with `terminal: true`** is for a lookup or a terminal. It does not
  start a turn or mark work as interrupted. During an open turn it leaves new edits unsaved
  and returns the last checkpoint. If the working copy is lost during an open
  turn, it fails and leaves the path alone. The provider can still use that
  folder.
- **`capture`** saves the files. Send `interrupted: true` after an incomplete
  turn. This marks new edits only. An identical retry adds no checkpoint.
  The change count compares the start and end of the turn, even if a child
  already saved some of the work or the first reply went missing. An
  interrupted turn without edits keeps the previous checkpoint and its mark.

Each successful call verifies all retained files of the returned checkpoint. The
Mac application's automatic sync does not save these working copies.
The bridge checks the owner's pause state before preparing a writer or terminal.
A pause blocks new starts. It does not terminate running processes or prevent
capture of their edits.

## Recovery

If capture fails, keep the working copy. The warning gives the last verified
receipt when the registry is readable. A later save could have reached the
store before a reply failed. Stop any surviving provider, shell or editor.
Correct the problem and resume the same conversation. ETRA saves surviving
edits from the open turn as interrupted. Check the new receipt and exclusions
before you remove any other copy.

| Condition | Result |
| --- | --- |
| The bridge, `etrad` or T3 stopped | Repeat the call. Each step resumes. |
| The working copy is missing or empty | `capture` and new children fail. The next `prepare` restores the last saved files at the same path. A terminal cannot do this during an open turn. |
| Another folder or a link is in its place | All calls fail. Move it away. Return the original folder or let `prepare` restore it. If a restore already released the original folder, move that away too. |
| No saved file remains at its path, but something else does | All calls fail. Check the folder and move it away to restore. |
| Retained bytes in the store are damaged | All calls that use that checkpoint fail. Recover the store from a backup. |
| A saved path became a link or is unreadable | All calls fail. Correct the path in the working copy. |
| The writer folder lost read, write or search access | Restore access to the same folder before retrying. |
| The workspace folder is missing or was replaced | All calls fail. Reconnect its disk, or repeat the same bind to accept the new folder. |
| The registry is missing or damaged | All calls fail. Restore a current copy. Files and saved work remain. |

Back up the registry with the store while no conversation runs.

After `recovery.restore`, ETRA disconnects all working copies. Bind a new T3
project to the restored store.

## Lost configuration

The bridge fails if the registry is missing, damaged or without bindings. A valid
registry can still lack one of its projects, for example after an old backup is
restored. The bridge then returns `{"managed":false}` for that project.

Follow the [server setup](../README.md). Keep
`T3_ETRA_PROJECT_IDS` and the server's persistent project records independent
of the registry. The bridge reads only `T3_ETRA_REGISTRY`. T3 must stop on
missing settings or a disagreement. Back up these records together. If every
record of a binding disappears, the bridge cannot distinguish that project
from one that was never managed.

If no backup exists, stop T3 and bind every project again before T3 starts. Start
new conversations. Earlier conversations stay blocked if their workspace folder
changed. Their files and saved work remain. If only the record of one
conversation is lost, it can reconnect to its first working copy. It does not
then mark unsaved edits as interrupted. After a restore of that copy it fails.

SQLite checks find structural damage. They cannot find a changed value that is
still valid. The bridge derives each folder and proposal from the project and
conversation IDs, so a changed record cannot select another writer's folder.
A changed start checkpoint or turn state can go undetected.

## Limits

- The bridge runs with owner access. Its folder checks cannot restrict an
  agent with unrestricted access to the same account. The t3etra agent
  runs outside the ETRA terminal sandbox. See the [write limits](../README.md#write-limits).
- ETRA does not save Git metadata, links, caches, `.env` files or new names that
  look sensitive, such as names containing `password`. The bridge lists them on
  stderr. A restored folder or a child does not contain them. See the
  [inventory boundary](../../../service/docs/native.md#inventory-boundary).
- A restore returns bytes and execute bits. It does not return other permissions
  or file times. Edits after the last save cannot return.
- The bridge checks the `etra-*` folder by name, inode number and creation time.
  Python does not report creation time on Linux, so the device number is used
  there. Linux can reuse an inode number after a delete. A new folder with the
  same `etra-*` name can then pass this check. `etrad` still checks each working
  copy. Its check has the same gap on file systems without creation time.
- The bridge cannot detect a write that an editor makes after its last check. A
  capture during a write can contain an intermediate file.
- A working folder that an agent emptied on purpose returns at the next
  `prepare`. ETRA keeps all earlier checkpoints.
- Bind checks the paths against the sources that this store adopted. It cannot
  identify the original of another store, or of a store that was filled only with
  `etrad open STORE capture`. The owner must keep those paths separate.
- A complete reorganization that leaves no saved file at its path looks like file
  loss. Keep one saved file in place until the next successful `capture`.
- An interruption mark on a checkpoint is permanent. If a child starts during its
  parent's turn and the parent then makes no more changes, the parent's final
  checkpoint keeps the mark.
- A request has no turn ID. T3 must not send a late `capture` after the next turn
  starts, because it would close that turn.
- After a crash, a terminal cannot tell that the turn ended. The edits stay
  unsaved until the next `prepare` without `terminal` or the next `capture`.
- Verification reads every retained file. Large projects make each call slower.
- Working copies of a deleted conversation stay on disk. There is no cleanup
  command.

## Check

The tests run the executable against a real `etrad` with temporary projects.

```sh
cargo build --locked --manifest-path service/Cargo.toml
python3 -B -m unittest discover -s integrations/t3/bridge -v
```

Build `etrad` from this checkout. Set `ETRAD_BIN` to test another build.
