# T3 bridge

`etra-t3` gives each T3 conversation its own ETRA working copy. T3 calls it
before a turn or terminal starts and after a turn ends. The bridge never writes
to the original project. It needs Python 3.11 or later on `PATH` and an `etrad`
with `native.check_path` and the `auto_sync` field of `native.fork`.

## Set up

Choose a saved checkpoint in an existing ETRA project. Then bind the T3 project:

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
A failed first bind does not create a registry.

Repeat bind to change `--checkpoint` or `--etrad`. A new checkpoint applies only
to new conversations. Bind refuses a different store. It accepts a
different workspace folder only before the first conversation starts.

## T3 contract

T3 runs the bridge without arguments and sends one JSON object on stdin:

```json
{"op":"prepare","project_id":"P","thread_id":"T","parent_thread_id":"PARENT","interrupted":false}
```

`op` is `prepare` or `capture`. `parent_thread_id`, `interrupted`, `terminal`
and `resume` are optional. Omit an absent field. At most one of the last three can
be `true`. `terminal` and `resume` apply only to `prepare`. The reply is
`{"managed":true,"cwd":"/abs/path","checkpoint":"UUID"}`, or `{"managed":false}` for a project without a binding. Each failure has a nonzero
exit, a message on stderr and no stdout. T3 must then stop the work.

A successful call can also write a short summary to stderr. A line that starts
with `etra-t3: not saved:` has the number of paths that ETRA cannot restore and up
to three examples. Show it to the user. A line that starts with `etra-t3: check:`
does the same for gaps in the saved files. Long names are shortened. Each line
names the proposal. For the complete `excluded` and `gaps` lists, run:

```sh
echo '{"op":"native.status","proposal":"PROPOSAL"}' | etrad api /abs/STORE
```

- **`prepare`** creates or checks the working copy. It saves edits that an
  earlier turn left behind and marks them as interrupted. A new child starts
  from its parent's present files, which are saved first. If the parent's turn
  is still open, new edits in that save are marked as interrupted.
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

Each successful call verifies all retained files of the returned checkpoint. The
Mac application's automatic sync does not save these working copies.

## Recovery

| Condition | Result |
| --- | --- |
| The bridge, `etrad` or T3 stopped | Repeat the call. Each step resumes. |
| The working copy is missing or empty | `capture` and new children fail. The next `prepare` restores the last saved files at the same path. A terminal cannot do this during an open turn. |
| Another folder or a link is in its place | All calls fail. Move it away. Return the original folder or let `prepare` restore it. If a restore already released the original folder, move that away too. |
| No saved file remains at its path, but something else does | All calls fail. Check the folder and move it away to restore. |
| Retained bytes in the store are damaged | All calls that use that checkpoint fail. Recover the store from a backup. |
| A saved path became a link or is unreadable | All calls fail. Correct the path in the working copy. |
| The workspace folder is missing or was replaced | All calls fail. Reconnect its disk, or repeat the same bind to accept the new folder. |
| The registry is missing or damaged | All calls fail. Restore a current copy. Files and saved work remain. |

Back up the registry with the store while no conversation runs.

After `recovery.restore`, ETRA disconnects all working copies. Bind a new T3
project to the restored store.

## Lost configuration

The bridge fails if the registry is missing, damaged or without bindings. A valid
registry can still lack one of its projects, for example after an old backup is
restored. The bridge then returns `{"managed":false}` for that project.

The patched T3 server closes this gap. Set `T3_ETRA_BRIDGE`, `T3_ETRA_REGISTRY`
and `T3_ETRA_PROJECT_IDS` for the server. The last one is a JSON array of every
bound T3 project ID, such as `["P1","P2"]`. T3 stops if only some of the three are
set, or if the list and the bridge disagree about a project. The bridge does not
read the list. Update it with each bind, and keep a copy with the registry backup.

Nothing detects the loss if all three variables are absent, or if a project is
absent from both the list and the registry. T3 can then use the original.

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

- The registry, the store and the bridge belong to the same user as T3. An agent
  with a shell can change them. This is protection against mistakes and lost
  folders. It is not a security boundary.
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

The tests run the executable against a real `etrad` with temporary projects:

```sh
cargo build --locked --manifest-path service/Cargo.toml
python3 -B -m unittest discover -s integrations/t3/bridge -v
```

Build `etrad` from this checkout. Set `ETRAD_BIN` to test another build.
