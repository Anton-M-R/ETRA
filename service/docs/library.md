# Project libraries and shared stock

For the [current bill](#current-bill), select the project and stock stores on the
command line. For library requests, send one JSON object to `etrad api STORE` on
stdin. The Rust entry point is `Project::api`. The API adds
`protocol` and `project` to each flat response. This is an owner channel. It
gives a worker no rights. A request opens and locks only STORE. Projects
exchange packages by value, so no request reads another project's path.

Each write needs a nonempty `request_id` and `reason`. Reads take neither.
An identical retry returns the original receipt. A changed body returns
`request_mismatch`. Library request IDs are separate from draft and decision
request IDs. The service refuses unknown fields. IDs are lowercase UUIDs, except
stock action IDs. Times are Unix seconds. A field marked `?` is optional.

## Local library

| `op` | Fields | Result |
| --- | --- | --- |
| `library.save` | `content`, `entry?`, `expected?`, `base?`, `correction?` | `entry`, `revision`, `number`, `parent`, `origin`, `correction`, `missing` |
| `library.fork` | `from` (revision) | The same receipt, for a new local entry. |
| `library.adopt` | `entry`, `revision` (null withdraws), `expected?` (adopted revision) | `entry`, `revision`, `previous`, `missing` |
| `library.status` | | `entries`, `bindings`, `grants`, `sources` |
| `library.show` | `revision` | The record with `head`, `local`, `adopted`, `missing`, `correction` and `related_from`. |
| `library.history` | `entry` | `revisions`, `adoptions` |
| `library.compare` | `left`, `right` (revisions) | `changes` by content field, each with `before` and `after`. |
| `library.artifact` | `revision`, `name` | `sha256`, `size`, `hex` |
| `library.receipt` | `request_id` | `recorded`, `conclusive`, and the original `receipt` if there is one. |

Omit `entry` for a new entry. To edit one, supply `entry` and its head as
`expected`. Every edit is a new revision. The adopted revision stays in force
until `library.adopt` replaces it. An imported entry is read-only. Fork it to
edit it. After you take a newer upstream revision into account, name it as `base`.

```json
{
  "op": "library.save", "request_id": "rise-1", "reason": "First hot test.",
  "content": {
    "kind": "method", "title": "Cable temperature rise",
    "applies_to": {
      "roles": ["cable"],
      "conditions": {"ambient": {"unit": "degC", "max": "40"}}
    },
    "requires": [], "relations": [],
    "artifacts": [{"name": "trace", "checkpoint": "<uuid>", "path": "trace.csv"}],
    "body": {"steps": "Any JSON that the project needs."}
  }
}
```

`kind`, `title` and `body` are required. The service gives `kind` and `body`
no meaning. `requires` lists revision IDs. A relation is
`{"type":"equivalent","revision":"<uuid>"}` with any type. Use a relation to
keep an equivalence, dispute or counterexample. An artifact comes from a retained
checkpoint. Give only its `name` to keep it from the previous revision.

A condition uses `min` or `above`, `max` or `below`, and a `unit`. Or it uses
`any_of` with text values. Numbers are plain decimal strings of any length.
There is no unit conversion. Different units give an unknown match.

## Local use and corrections

| `op` | Fields | Result |
| --- | --- | --- |
| `library.bind` | `subject`, `expected?` (previous `binding`), `roles?`, `conditions?`, `uses?` (revisions), `notes?`, `active?` | The complete binding with its new ID and `missing`. |
| `library.review` | `checkpoint?` | `subjects`, each with `rules` and `corrections`, and `coverage`. |
| `library.dispose` | `correction` (revision), `subject`, `action`, `premises?` | `action`, `premises`, `binding` |

A binding records local facts anew. A fact needs a `basis` and either `value` or
`min` and `max`, for example `{"unit":"degC","value":"22","basis":"measurement"}`.
Text has a `value` and no unit. Omitted roles are unknown. An empty list means none.
A checkpoint adds the occurrences and roles of its `etra.json`, also without
a binding. See [Engineering checks](engineering.md).

Each rule has a `match` of `inside`, `outside` or `unknown`, and `reasons`.
Its `effect` is `obligation`, `question` or `excluded` for an adopted revision,
and `lead` for other matching heads. An entry without a scope cannot be adopted.

To correct an entry, save its next revision with
`"correction":{"affects":<scope>,"reason":"…"}`. Without roles in `affects`, the
service uses the roles of the entry. A review checks every active subject, whether or
not a link exists. A use is `linked` through its revisions, their forks and `requires`.

| `effect` | Meaning |
| --- | --- |
| `assess` | The correction applies. |
| `question` | A role or condition is not established. |
| `excluded` | A recorded fact puts the subject outside the scope. |
| `incorporated` | Every linked revision already contains the correction. |
| `settled`, `deferred` | A current disposition exists. |

`action` is `accept`, `adapt`, `dispute`, `defer` or `dismiss`. A dismissal must
name recorded conditions as `premises`. A disposition reopens when its premises,
the roles or the uses change. Without premises, any condition reopens it.
A correction never edits or replaces a local revision.

## Permitted reuse

| `op` | Fields | Result |
| --- | --- | --- |
| `library.grant` | `destination` (project), `entry` (or `*`), `access`, `allow`, `onward?` | The grant. |
| `library.discover` | `destination`, `text?`, `roles?`, `conditions?` | `results` without `body` or files. |
| `library.export` | `destination`, `revision` | `package` |
| `library.import` | `package` | `package` (its ID), `added`, `present`, `corrections`, `missing` |
| `library.acknowledge` | `destination`, `package` (ID) | The same two fields. |
| `library.pending` | | `pending` corrections, each with `destination`, `revision` and `allowed`. |

There is no sharing without a grant. `search` and `transfer` are separate.
The latest grant for an entry overrides the latest grant for `*`. A `*` grant
covers all current and future entries. The search result discloses the kind, title,
scope, adoption state and IDs. It does not tell the receiver about hidden entries.

A package holds the exact revision, the references and files that the grants permit,
all known corrections of those entries, and a list of missing material. It does not say
why a reference is unavailable. The IDs and text in a permitted entry are part of that
entry. Read the entry before you grant it. Local reasons, bindings, adoptions and
dispositions stay out. The file limit is 16 MiB in each package. The record limit is 1 MiB.

Imported material stays available without its source. The receiver, and any
fork there, can pass it on only if the source set `onward`. The source numbers its
decisions about each entry and receiver as `policy`. A refusal ends only with a later
decision, in whatever order the packages arrive. A tie refuses. Withdrawal stops later
exports, and a narrower grant also refuses a retry of the wider export. Neither can
erase a copy.

A grant works only in the store where you made it. In a `cp -R` copy or a restored
backup, `active` is false for each old allowance, and refusals stay in force. Grant
again what the new store may share. An old grant for one entry blocks that entry until
you grant the entry itself again. This check cannot protect the files. A raw copy
contains all private material, so restrict access to it. Use `recovery.backup` for backups.

To route corrections, read `library.pending` in the source. Export each allowed item,
import it at the receiver, then acknowledge the returned package ID. An item stays
pending until then. `sources` and `coverage` show when each source last arrived.

Use a separate store as the personal library. Create it with `etrad create` at a path
that you choose. It has the same operations and no access of its own.

## Shared stock

| `op` | Fields | Result |
| --- | --- | --- |
| `library.stock.open` | | Makes this store the stock authority. |
| `library.stock.observe` | `usable`, `observed_at`, and `lot` or `item`, `location`, `unit` | The lot balance. |
| `library.stock.reserve` | `holder` (project), `purpose`, `lines` of `lot` and `quantity` | `receipt` |
| `library.stock.settle` | `action`, `expected`, `outcome`, `consumed_at?`, `used?` | `receipt` |
| `library.stock.demand` | `checkpoint` | `jobs`, `demand`. Send this to each project store. See [Combined bill](#combined-bill). |
| `library.stock.bill` | `plans` of `demand` and `jobs?` | One bill for the selected jobs of several projects. |
| `library.stock.status` | | `authority`, `certain`, `generation`, `lots`, `actions`, `received`, `orders` |
| `library.stock.retain` | `receipt` | Keeps a historic receipt in the holder's project. |
| `library.stock.recover` | `former_writer_retired` | `generation`, `uncertain` (count) |
| `library.stock.reconcile` | `all_receipts_supplied`, `holders` (project to receipts) | `generation`, `added`, `uncertain` (actions) |
| `library.stock.reinstate` | `receipt` | `receipt` |

Open the stock authority in the personal store only. Quantities are whole numbers of
the declared unit. A reservation holds all its lines or none. Its `request_id` is
the `action` ID. After a lost reply, repeat it or use `library.receipt`. Do not use a
new ID. The hold stays until you settle it.

`expected` is the current status, `held` or `uncertain`. `outcome` is `held`,
`uncertain`, `released` or `consumed`. Consumption needs `consumed_at` and `used`. It
frees the rest of the hold. If a later count already reflects it, the service does
not subtract it again. Equal times count as later consumption, which can only
understate the stock. A count below the commitments shows a `shortage` and blocks new
promises on that lot.

Use the [current bill](#current-bill) to check a plan against these balances.
Reservations still require a separate request. It checks availability again.
No operation buys anything or places an order.

A copied or restored authority reports `certain: false` and refuses stock writes. This
includes a copy from before `library.stock.open`. Take it over in this order.

1. Retire the former writer. Then run `library.stock.recover`. Open holds become uncertain.
2. Read `received` from `library.stock.status` in every project that can hold stock.
3. Send all these receipts to `library.stock.reconcile`, for example
   `{"holders":{"<project>":[<receipt>]},"all_receipts_supplied":true}`. Use an empty array
   for a project without receipts. The service refuses a list that lacks a known holder.
   It adds each missing action. Open actions return as uncertain, closed ones as history.
4. Count each lot again. A count from before the recovery is refused.
5. Check each restored order that is still pending. Record its missing receipts and refunds,
   then [confirm it](#orders-and-receipts).
6. Settle each uncertain hold.

A pending order that nobody confirmed since the recovery blocks new reservations of its item
at its location with `order_uncertain`. This includes orders of other projects. The lot then
shows `order_check_required: true`. Other lots stay usable after their own count.

Until step 3, every reservation fails with `reconciliation_required` and
`library.receipt` reports an absent request as `conclusive: false`. Afterwards, `conclusive`
rests on your statement that all receipts were supplied. It covers reservations only.
A copied store without a stock authority never gives a conclusive negative.

If a receipt surfaces later, use `library.stock.reinstate`. Its hold can expose a
`shortage`. If another write in this store already used its action ID, reconciliation and
reinstatement return `request_exists`. Leave that receipt out, finish the recovery, then
reserve the stock again under a new ID. To avoid this, reconcile before other writes. One
item at one location is one lot. If a recount gave it a new ID, the hold moves to that
lot. A different unit returns `lot_conflict`. If the receipts come from a newer recovery
than this copy, reconciliation raises `generation` and you must count again.

## Orders and receipts

These records describe orders that already exist. They do not buy, pay or schedule anything.
Send them to the stock authority.

| `op` | Fields | Result |
| --- | --- | --- |
| `library.stock.order` | `source`, `holder` (project), `job`, `item`, `location`, `unit`, `quantity`, `ordered?` | `order`, `holder`, `lot` |
| `library.stock.receive` | `order` (ID), `source`, `state`, `quantity`, `total?`, `at`, and for `confirmed` also `item`, `location`, `unit` | The same fields. |
| `library.stock.cancel` | `order` (ID), `source`, `quantity`, `total?` | The same fields. |
| `library.stock.correct` | `order` (ID), and `holder?`, `job?` or `quantity?` | The same fields and `previous`. |

For an order, `source` is the exact supplier order and line. `job` is the root occurrence
ID. `quantity` counts units for that job, not packs. If one line serves several jobs, record
each share with the same `source` and give the units of the whole line as `ordered`.
For a delivery or refund, `source` is its own document or parcel reference. If one parcel
or refund serves several shares of a line, record each part with the same `source` and
give the units of that line in the parcel or refund as `total`. Without `total`, the
`quantity` is all of it. A sum above the total returns `exceeds_source`. Another total
returns `source_conflict`. A checked total replaces the total of a notice. A rejection takes
nothing from the total. If a short parcel leaves a share without units, reject its notice.
That share stays pending.

If you recorded the wrong project, job or quantity, use `library.stock.correct`. It keeps the
order ID, the deliveries and the refunds, and it records no refund. Its receipt keeps the
`previous` values and your `reason`. The quantity cannot go below the received and
cancelled units, and the shares cannot exceed `ordered`.

| `state` | Meaning |
| --- | --- |
| `reported` | A notice, or a delivery with an unresolved count or identity. It is not stock. |
| `confirmed` | You checked the item and count and put the units at the location at time `at`. |
| `rejected` | The reported units are not usable. The order still waits for the right ones. |

Only `confirmed` adds to `usable`, and only if `at` follows the last count. An earlier
receipt is already in the count. A later count replaces both. The service refuses a
receipt and a count with the same time as `ambiguous_time`. A receipt needs a count since the
last stock recovery. Count the location first, also if it is empty.

A `reported` source can become `confirmed` or `rejected` once, with the checked quantity.
Every other repeat returns `source_exists` or `order_exists`, also with a new request ID.
A receipt or refund above the pending units returns `exceeds_order`. A different item,
location or unit returns `identity_mismatch`. Report such a delivery and state the
difference in `reason`.

A refund uses `library.stock.cancel` for units that did not arrive. For returned stock,
record a new count. A confirmed receipt does not reserve stock. Use
`library.stock.reserve` to keep it for its job.

After a stock recovery, each older order has `certain: false`. Record the receipts and
refunds that the copy lacks. Then send the same `library.stock.order` fields with a new
request ID to confirm the order. Do this after reconciliation.

## Current bill

Run this owner command with an exact checkpoint and the personal stock store.
It reads both stores under lock. It takes no path from the checkpoint. If the
stock store is busy, retry the command. The Rust entry point is
`project.current_bill(checkpoint, &stock)` with both projects already open.

```sh
etrad open PROJECT bill CHECKPOINT --stock STOCK_STORE
```

The result names the project, checkpoint and manifest. `snapshot` is the
[engineering bill](engineering.md#joint-bill) with the checkpoint's counts and
holds. `current` keeps the same demand and dated offers. It uses only the stock
authority for availability. Neither view changes a record or reserves stock.

Check `current.authority`, `generation` and `as_of` (Unix seconds). For each
relevant lot, `current.lots[lot]` shows the count time `observed_at`, usable
quantity after consumption, commitments, available quantity and this project's
open holds. The count can be older than the calculation. A copied or
unreconciled authority needs [stock recovery](#shared-stock) first.

Use the same item ID, location and unit in both stores. Give each variant and
substitution class its own ID across projects. The authority cannot distinguish
two parts that use the same ID, location and unit.

For the [workshop example](../examples/engineering/workshop/etra.json), use
`stud`, `bin-4` and `each`. The saved plan needs 12 and counts six, so
`snapshot.lines.stud.buy` is eight. With three available and no holds for these
jobs, `current.lines.stud.missing` is nine. Three packs of four give `buy` of
12 and a cost of EUR 4.15. The pad has no price, so the subtotal is partial.

To reserve for a job, set `holder` to the project UUID and `purpose` to
`etra:job:` followed by the exact root occurrence ID. For example, submit
this request to `etrad api STOCK_STORE` only when you intend to reserve.

```json
{
  "op": "library.stock.reserve", "request_id": "jig-1", "reason": "Set aside studs for the jig.",
  "holder": "<project UUID>", "purpose": "etra:job:job-A",
  "lines": [{"lot": "<lot UUID>", "quantity": 3}]
}
```

`free` excludes every open hold. `held_for_jobs` credits only confirmed holds
for matching jobs in this project, up to each job's demand. A saved reservation
or a retained receipt adds no credit. If the stock is unresolved, the line
gives `stock_issue` and omits `missing`, `buy` and the purchase cost. The bill
is incomplete. Check the item, location and unit, record a count or resolve a
shortage. For `unassigned_hold` or `uncertain_hold`, review the lot's
`project_holds` before settling the action.

If this project has [order records](#orders-and-receipts) for an item, its line has these
fields. Without `orders` on a line, its orders are unknown.

| Field | Meaning |
| --- | --- |
| `orders` | Every recorded order of this project for the item, with its deliveries and refunds. |
| `pending` | Units of these orders that are neither confirmed nor cancelled. |
| `covered_by_orders` | Pending units that cover demand of their own job. |

`missing` is still the physical shortage. `uncovered` is the shortage without the covered
units, before rounding to packs. Every line with resolved stock has both fields. `buy` and the cost leave out the covered units.
A surplus covers nothing else. `current.pending_receipts` lists the
items whose receipt you must check. `current.unmatched_orders` lists this project's pending
orders for items that the bill does not need. Look there for a wrong item ID. These states give a `stock_issue` and no `buy`:

- `order_mismatch`: a pending order names another location or unit.
- `order_uncertain`: a pending order predates a stock recovery. This includes an order of
  another project, or of a job outside the bill, for the same item and location. The lot
  shows `order_check_required: true`.
- `order_unmatched`: a pending order names a job that has no fitted demand for the item in
  this checkpoint. If the job is wrong, use `library.stock.correct`. If the order serves
  another plan or a spare, the line stays blocked until the order is received or cancelled.
- `receipt_unresolved`: a count at or after a delivery notice could already contain the
  units. Confirm or reject the delivery.

`planning_only` is true. `orders_checked` stays false, because the service cannot see an
order that nobody recorded. Even a counted zero can coexist with a paid order. Check
orders and receipts before deciding to buy.

## Combined bill

Use one bill to buy for several projects. Separate bills would each count the same free
stock and round to packs on their own. The projects exchange their demand by value.
In this example, `A.checkpoint` and `B.checkpoint` hold the checkpoint IDs.

```sh
for p in A B; do
  jq -n --arg c "$(cat "$p.checkpoint")" '{op:"library.stock.demand", checkpoint:$c}' |
    etrad api "$p" > "$p.json"
done
jq -n --slurpfile a A.json --slurpfile b B.json '{op:"library.stock.bill", plans:[
  {demand:$a[0].demand, jobs:["job-A"]}, {demand:$b[0].demand}]}' | etrad api STOCK_STORE
```

Pass each `demand` unchanged. The stock store cannot verify it against the project.
Omit `jobs` to use every fitted job. A project can appear once, with one checkpoint. An
unknown job, or one with only spares, tools or alternatives, returns `unknown_job`.

The result has the fields of `current` in the [current bill](#current-bill), and `plans` with
the project, checkpoint, manifest and jobs. Each path, hold, order and excluded row names its
project. The service adds the demand first, then credits the free stock once, then rounds to
packs. A hold or an order covers only its own job in its own project. An order for a known job
that you left out is neither credited nor listed. It still withholds the purchase if it needs
a check after a stock recovery. Any other pending order in these projects
follows the rules above.

`conflicts` lists the items that the plans describe differently, with each version.

- If the unit, location, variant or substitution class differs, or a project does not
  define the item, the line has the
  `stock_issue` `item_conflict`. It omits `fitted`, `held_for_jobs` and the quantities to buy,
  because the units have no common total. `paths` keeps the quantity of each project.
- If only the offer differs, `uncovered` stays available and the item is in `unpriced`. An
  offer from one project also serves a project without an offer.

The combined bill changes no record and reserves nothing. Use the saved bill of each project
from the `engineering` operation for comparison.

## Limits

- A combined bill does not show orders or uncertain holds of projects that you left out.
  Their holds still reduce the free stock.
- The digest finds damage. It does not prove who made a package. Anyone with the owner
  channel can issue one.
- Discovery and correction delivery run only when a client calls them for each store.
- Restore detection compares the inode and birth time of the store and its database. A
  restore that writes into the same files is invisible. So is a raw copy from before the
  first library request, and a former writer that continues to run.
- A hold whose receipt no project kept, made after the backup, is lost. Nothing can show it.
- A different `source` text for the same order or parcel looks new. The pending limit is the
  only protection for a parcel.
- If you count delivered units before you report or confirm them, the bill cannot see the
  overlap. Record the delivery first.
- A bill cannot see an order with the wrong project. Read `orders` in `library.stock.status`.
- A correction cannot change the item, location, unit or `ordered`. Cancel the pending units
  with a `source` that says so, and record the line again with a distinct `source`.
- An order made after a backup is absent from the restored store. Nothing can show it.
- An older `etrad` ignores order records and leaves receipts out of the balance.
- Stores from earlier development builds return `unsupported library schema`.
- If a copied source issues rival revisions, status reports `conflict: true`. The
  history keeps both. The last received one is the head.
- The library does not test power loss, very large projects or physical stock.
