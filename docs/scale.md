# Project size and shared work

## What the CLI reads

Each project query loads the register. The CLI checks the saved digests and builds an in-memory graph. A working check also discovers files and compares current inputs. A large project pays the cost of loading its history for each small question. A report can answer multiple inspection questions about a single snapshot.

For repeated agent work, keep a response for the duration of a read-only task. Query a position or an affected file directly for a small answer. Use `--compact` for less JSON whitespace. Run a fresh check after changes. Use `repin` to stage several explicit input changes in one process.

## Reproduce the scale exercise

Run from a source checkout with the installed CLI on PATH. The [fixture generator](../examples/scale.rs) uses the Rust writer. It refuses to reuse an existing directory. The numbers specify the sheet count, positions per sheet and assembly depth above the card bank. Setup writes thousands of separate files. It can take several minutes.

```sh
work=$(mktemp -d)
cargo run --release --locked --example scale -- "$work/medium" 10 100 32
cargo run --release --locked --example scale -- "$work/large" 100 100 128
cd "$work/large"
engtrace why part-7000 --config kit
engtrace impact native/bank-70.json --config kit
time engtrace check --config kit > "$work/check.json"
time engtrace bom kit --stock shelf > "$work/order.json"
```

The large project has 10,000 individual sensor positions. Every part has two commercial revisions. The bill specifies two of each card. A stock count lists one of each earlier offer. Expect 10,000 paths, EUR 2,000 installed and EUR 1,000 to buy. The synthetic inspection report exists for timing. It supplies no physical evidence.

## Measurements

These are observations from an Apple M3 with 16 GB of memory and a local disk. The CLI used an optimized Rust build at `f869c23`. Each entry is the median of five fresh processes. Timing includes loading, validation and writing the complete JSON reply to a pipe. It excludes parsing by the caller. Filesystem caches could remain warm. This is a workload with many distinct parts and one main need. A project with many cross-linked tests can cost more.

| Operation | 2,062 revisions, 32 levels | 20,338 revisions, 128 levels |
| --- | ---: | ---: |
| Show one part | 77 ms | 824 ms |
| Trace one part to its need | 91 ms | 855 ms |
| Inspect impact from one bank | 78 ms | 855 ms |
| Review the selection | 81 ms | 846 ms |
| Check the configuration | 80 ms | 977 ms |
| Expand the bill | 83 ms | 1,013 ms |
| Apply stock to the bill | 86 ms | 949 ms |

Small differences between adjacent rows are within normal variation. The first large `show` took 1.70 seconds. The stock calculation used to compare every item with every stock row. A run before the change took 27.7 seconds. Looking up the part ID first produced the same 8,992,424 bytes in the stock reply.

### Ask several questions at once

On the same large fixture at `653b706`, twenty separate `impact` queries took 16.65 seconds in one run. A client read `engtrace --compact graph --config kit` once, indexed file owners and walked reverse edges from each of the same twenty files. This took 0.88 seconds including JSON parsing. All the returned nodes and edges matched. The client read 1.86 MB of graph data instead of 0.39 MB of individual answers.

For a batch on a fixed snapshot, a local script can pass only the relevant results to the agent. This comparison used ordinary file dependencies. A graph walk alone can miss rules such as position coupling. Use the CLI to check actual selections, evidence and working changes.

### Compare published work

In one comparison on a packed clone of the large project, `work --config kit@1` with four `--with` refs took 4.47 seconds. The version at `981f015` took 20.19 seconds for the same 14,487 bytes. Reading the register directly from Git also reduced `verify` from 5.06 to 1.84 seconds for the same manifest. The comparison still loads each graph. Peak resident memory stayed near 570 MB. These are single runs with warm caches.

## Freeze and recover the large example

The Git checks also read committed inputs. In a separate run at `7202944`, the first commit had 20,440 files and loose Git objects. Checking the configuration against that base took 10.74 seconds. Freezing it took 14.43 seconds and about 532 MB of peak resident memory. The format 6 manifest occupied 10.06 MB. A fresh clone with packed objects reproduced the release in 6.38 seconds and the frozen bill in 6.31 seconds. These are single runs. Pack state and disk caches matter.

The release kept the full purchase count. The current stock observation reduced a separate order to EUR 1,000. Editing bank 70 then invalidated the one inspection report that covered all 100 banks. The check identified that bank as the cause. It showed all 100 implementations without current evidence. The frozen release still verified. Use separate checks where independent results must survive a change to another bank.

In a second fixture, each group of ten banks shared a clock. Two selections had the same bill and acceptance criteria. One used a single result for the entire design. The other used one inspection per bank and a joint timing result per group. These counts show banks with current evidence for the common reading requirement.

| Change | One combined result | Separate results |
| --- | ---: | ---: |
| No change | 100 | 100 |
| One bank | 0 | 99 |
| One shared clock | 0 | 90 |

Changing one bank also invalidated its group's timing result. Keep a joint check for a shared limit even if the individual checks pass. Split checks only where the procedure can justify independent results.

## Index decision

Keep Git as the source of truth. Use the in-memory index for ordinary projects. For frequent small reads on a project of this size, a local SQLite index of an immutable revision is worth building in a later version.

A separate SQLite experiment indexed the 20,338 raw records, file owners and 10,637 edges for one selection. Its database took 18.4 MB. A build including the CLI graph took 1.73 seconds without competing writes. A concurrent fixture generation increased that to 8.15 seconds. With the database already open, one stored record took about 0.005 ms. A recursive query for the affected pins took 0.12 ms. Both answers matched the corresponding CLI data. Neither timing includes process startup, graph rendering or a freshness check.

Discovering and reading file metadata alone took 270 ms. Rereading and hashing the record files took 578 ms. Timestamps alone cannot establish that the tree is unchanged. An index would need to distinguish the Git tree, project root, selection, tool version and schema. Local edits, new files, deletions, reviews and branch changes must invalidate affected answers. Rebuild a missing or inconsistent index. Keep working checks and releases independent of cached conclusions.

## Share a design between repositories

A pin identifies a revision inside one register. Two projects can both have `joint@1` with different content. For a common design with frequent joint changes, use a single register at the common root. Each configuration must account for the project needs. For independent products, keep separate registers.

For a separate supplier project, export the agreed interface as a regular file. Pin the supplier repository, commit and export path in `origin`. Commit the exact export in the consumer repository. Bind it with `read` or `sources`. Keep a list of consumers with the supplier. Compare each pinned export on update. This makes the boundary explicit. The CLI neither fetches the supplier nor discovers consumers in other repositories.

In one synthetic exercise, a service project released a camera attachment. A second project imported its interface. A proposed spacing change in the first project left the second project's pinned snapshot unchanged. Updating the export in the second project put nine selected records under review, including both mechanical designs. The working view also flagged an existing unit for inspection. Its recorded build stayed unchanged.

## Adopt part of an existing machine

The consumer in that exercise started with 440 controlled files across hardware, software, models, supply data and a legacy archive. Separate branches added the optical and control work. An incremental check deferred 432 unchanged files after the merge. A new board, edited source and deleted model each blocked the next incremental check. An unrelated note and cache had no effect.

The draft bill contained two stations, an estimated camera count, a missing quote and a separate build observation. The inspection bill showed one short installation and six paths with no observation. Its estimate kept EUR and USD separate. The full check still blocked release on coverage, open limits, draft decisions and missing evidence. Follow the [adoption procedure](integration.md#adopt-part-of-a-design) to choose the trusted base.

A stock count is an observation. It makes no reservation. In the exercise, one job needed four studs and the other needed eight. Both used the same count of six. Separate orders would have bought only one pack of four, leaving two studs missing. Allocate the stock once across jobs. With four reserved for service and two for the machine, the machine ordered two packs of four. Record the allocation and lot at the stock owner. Share the allocated quantities with each project.
