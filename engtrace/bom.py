"""Explode a selected design and keep every installed path before grouping for purchase."""

from collections import defaultdict
from decimal import Decimal

from .common import require
from .electronics import position
from .graph import Graph, walk
from .materials import included, interval


def compact(pair):
    return pair[0] if pair[0] == pair[1] else pair


def money(costs):
    return {currency: compact([format(x, "f") for x in pair]) for currency, pair in costs.items()}


def flatten(graph, root, variant):
    specs = graph.specs
    pending = [(root, "", [1, 1])]
    lines, omissions = [], []
    while pending:
        source, prefix, multiple = pending.pop()
        spec = specs[source]
        if spec.get("variants"):
            require(
                variant in spec["variants"], f"Choose a variant for {source}: {spec['variants']}"
            )
        for omission in spec.get("omit", []):
            omissions.append({**omission, "source": source, "path": prefix})
        for row in spec["lines"]:
            if not included(row, variant):
                continue
            path = prefix + row["slot"]
            qty = [x * y for x, y in zip(multiple, interval(row.get("qty", 1)))]
            item = row["item"]
            part = specs[item]
            if part["kind"] == "bom":
                pending.append((item, path + "/", qty))
                continue
            line = {
                "path": path,
                "source": source,
                "item": item,
                "sku": part["sku"],
                "quantity": compact(qty),
                "alternatives": row.get("alternatives", []),
                "role": row.get("role"),
                "origin": part.get("origin"),
            }
            if "position" in row:
                role = position(graph, row["position"])
                line.update(position=row["position"], role=role["title"], details=role)
            lines.append(line)
    require(lines, "No material lines apply to this variant", "empty-bom")
    return sorted(lines, key=lambda x: x["path"]), omissions


def rollup(specs, lines, stock):
    on_hand = defaultdict(int)
    if stock:
        for entry in stock["items"]:
            on_hand[entry["item"]] += entry["qty"]
    amounts = defaultdict(lambda: [0, 0])
    for line in lines:
        for i, qty in enumerate(interval(line["quantity"])):
            amounts[line["item"]][i] += qty
    costs = defaultdict(lambda: [Decimal(0), Decimal(0)])
    buying = defaultdict(lambda: [Decimal(0), Decimal(0)])
    totals, unpriced = [], []
    estimated = False
    for item, amount in sorted(amounts.items()):
        part = specs[item]
        pack = part.get("pack", 1)
        stock_qty = on_hand[item]
        order = [((max(qty - stock_qty, 0) + pack - 1) // pack) * pack for qty in amount]
        total = {
            "item": item,
            "sku": part["sku"],
            "installed": compact(amount),
            "on_hand": stock_qty if stock else None,
            "to_buy": compact(order),
            "pack": pack,
        }
        if "unit_cost" in part:
            prices = interval(part["unit_cost"], cost=True)
            currency = part["currency"]
            for i, price in enumerate(prices):
                costs[currency][i] += amount[i] * price
                buying[currency][i] += order[i] * price
            total.update(unit_cost=part["unit_cost"], currency=currency, origin=part["origin"])
            estimated |= prices[0] != prices[1]
        else:
            unpriced.append(item)
        estimated |= amount[0] != amount[1]
        totals.append(total)
    return {
        "totals": totals,
        "installed_cost": money(costs),
        "purchase_cost": money(buying),
        "unpriced": unpriced,
        "estimated": estimated or bool(unpriced),
    }


def bill(store, key, *, variant=None, stock=None, built=None):
    pin = store.resolve(key)
    kind = store.records[pin]["spec"]["kind"]
    require(kind in {"bom", "configuration"}, "Choose a BOM or configuration")
    graph = Graph(store, pin if kind == "configuration" else None)
    specs = graph.specs
    root = pin
    if graph.config:
        require(variant is None, "The configuration selects the variant")
        variant = specs[pin]["variant"]
        choices = [p for p in specs[pin]["roots"] if specs[p]["kind"] == "bom"]
        require(len(choices) == 1, "Select one root BOM in the configuration")
        root = choices[0]
    lines, omissions = flatten(graph, root, variant)
    if stock is not None:
        stock = store.resolve(stock)
        require(specs[stock]["kind"] == "stock", "Expected a stock observation")
    result = {
        "bom": root,
        "configuration": graph.config,
        "variant": variant,
        "stock": stock,
        "lines": lines,
        "omissions": omissions,
        **rollup(specs, lines, specs.get(stock)),
    }
    if built is not None:
        observed = store.resolve(built)
        build = specs[observed]
        require(
            build["kind"] == "build" and build["configuration"] == graph.config,
            "The build must refer to this configuration revision",
        )
        paths = {line["path"] for line in lines}
        recorded = {row["path"] for row in build["items"]}
        result["built"] = {
            "pin": observed,
            "serial": build["serial"],
            "items": build["items"],
            "unrecorded": sorted(paths - recorded),
            "extra": sorted(recorded - paths),
        }
    return result


def check_material(graph, design, issue):
    """Account for each fitted reference at its owning BOM, before multiplying a subassembly."""
    specs = graph.specs
    config = specs[graph.config]
    variant = config["variant"]
    roots = [p for p in config["roots"] if specs[p]["kind"] == "bom"]
    schematics = {p for p in design if specs[p]["kind"] == "schematic"}
    if len(roots) > 1 or (not roots and schematics):
        issue("bom-root", graph.config, "Select a single root BOM for the configured hardware")
    accounted = set()
    for pin in sorted(design):
        spec = specs[pin]
        if spec["kind"] != "bom":
            continue
        if spec.get("variants") and variant not in spec["variants"]:
            issue("variant", pin, f"Unknown variant {variant}")
        owned = walk(graph.inputs, spec["uses"]) & schematics
        rows = [r for r in spec["lines"] if included(r, variant)]
        if not rows:
            issue("empty-bom", pin, "No lines for this variant")
        for row in rows:
            if isinstance(row.get("qty"), list):
                issue("estimate", pin, "Resolve the installed quantity", slot=row["slot"])
            if (
                "position" not in row
                and specs[row["item"]]["kind"] == "part"
                and not row.get("role")
            ):
                issue("no-role", pin, "Give the line a role or bind a position", slot=row["slot"])
        seen = set()
        for row in rows + spec.get("omit", []):
            if "position" not in row:
                continue
            key = row["position"]
            schematic, _, ref = key.partition(":")
            if key in seen:
                issue("duplicate-position", pin, f"Count {key} only once")
            seen.add(key)
            native = specs[schematic].get("components", {}).get(ref)
            if schematic not in owned or native is None:
                issue("unknown-position", pin, f"{key} is not in this BOM's design")
            elif native.get("dnp") and "item" in row:
                issue("dnp", pin, f"Do not install {key}")
            accounted.add(key)
    for pin in sorted(schematics):
        for ref, comp in specs[pin].get("components", {}).items():
            if not comp.get("dnp") and f"{pin}:{ref}" not in accounted:
                issue("missing-line", pin, f"Install or explicitly exclude {ref}", ref=ref)
