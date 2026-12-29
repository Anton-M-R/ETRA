"""Review changes, selected work and evidence without running project code."""

from graphlib import TopologicalSorter

from .bom import check_material
from .common import digest, fingerprint, require, source_path
from .electronics import check_circuits
from .graph import Graph, walk
from .model import DESIGNS, OBLIGATIONS, QUESTIONS
from .sources import selection
from .store import controlled


def verification_matrix(graph, design, evidence, invalid):
    """Match exact obligations, methods and test subjects, never a title or a bare ID."""
    specs = graph.specs
    subjects = {s for e in evidence for s in specs[e]["subjects"] if s in design}
    ancestry = {s: walk(graph.inputs, [s]) for s in subjects}
    rows, covered = [], set()
    for pin in sorted(design):
        spec = specs[pin]
        fit = set()
        if spec["kind"] == "interface":
            fit = {
                p
                for p in graph.consumers[pin] & design
                if specs[p]["kind"] in {"mechanical", "pcb"}
            }
            if len(fit) < 2:
                fit.clear()
        if spec["kind"] not in OBLIGATIONS and "verification" not in spec and not fit:
            continue
        passes = []
        for result in evidence:
            claim = specs[result]
            test = specs[claim["test"]]
            if result in invalid or claim["outcome"] != "pass" or graph.latest(result) != result:
                continue
            if pin not in test["uses"] or spec.get("verification", test["mode"]) != test["mode"]:
                continue
            if not fit <= set(claim["subjects"]) <= design:
                continue
            tested = [s for s in claim["subjects"] if pin in ancestry[s]]
            if tested:
                passes.append(result)
                for subject in tested:
                    covered.update(ancestry[subject])
        rows.append(
            {
                "requirement": pin,
                "title": spec["title"],
                "criterion": spec.get("criterion"),
                "verification": spec.get("verification"),
                "passes": sorted(passes),
                "fit_subjects": sorted(fit),
            }
        )
    return rows, covered


def scope_findings(graph, design, review, issue):
    """A selection cannot silently drop a related obligation or a contradicting test."""
    specs = graph.specs
    selected = specs[graph.config]
    excluded = selected.get("exclude", {})
    reviewed = {f"{k}@{r}" for k, r in graph.reviewed.items()}
    for pin in sorted(reviewed - design):
        if specs[pin]["kind"] in OBLIGATIONS and graph.inputs[pin] & design and pin not in excluded:
            issue("unallocated", pin, "Allocate this derived requirement or explain its exclusion")
    for pin in sorted(excluded):
        if pin not in reviewed or pin in design or not graph.inputs[pin] & design:
            issue("exclusion", pin, "Review this obsolete or inapplicable exclusion")
    for pin in selected.get("decisions", []):
        decision = specs[pin]
        missing = QUESTIONS.keys() - decision.get("assessment", {}).keys()
        if missing:
            issue(
                "judgment",
                pin,
                "Record the engineering judgment behind the choice",
                questions={k: QUESTIONS[k] for k in sorted(missing)},
            )
        if (set(decision["options"]) - {decision["choice"]}) & design:
            issue("conflicting-choice", pin, "The design also depends on a rejected option")
    evidence = selected.get("evidence", [])
    tests = {specs[e]["test"] for e in evidence}
    for other in sorted((set(graph.store.head_pins()) | reviewed) - set(evidence)):
        result = specs[other]
        if (
            result["kind"] == "evidence"
            and result["outcome"] != "pass"
            and result["test"] in tests
            and set(result["subjects"]) <= design
        ):
            issue("conflicting-evidence", other, "Resolve the non-passing result for this test")
            review.update(e for e in evidence if specs[e]["test"] == result["test"])


def check(store, config=None):
    graph = Graph(store, config)
    specs = graph.specs
    heads = store.head_pins()
    selected = None
    if config is not None:
        config = store.resolve(config)
        selected = specs[config]
        require(selected["kind"] == "configuration", f"Not a configuration: {config}")
    active = walk(graph.inputs, [config] if selected else heads)
    declared = {name for pin in set(heads) | active for name in store.records[pin]["hashes"]}
    gaps = sorted(set(controlled(store.root, store.policy["control"])) - declared)
    diagnostics = [{"code": "uncovered", "path": name, "message": "No owner"} for name in gaps]
    if not store.heads:
        diagnostics.append({"code": "empty", "message": "No records"})

    def issue(code, pin, message, **context):
        diagnostics.append({"code": code, "pin": pin, "message": message, **context})

    check_circuits(graph, active, selected, issue)
    justified = set()
    for pin in TopologicalSorter(graph.inputs).static_order():
        kind = specs[pin]["kind"]
        if kind == "need" or (
            kind not in {"preference", "assumption"} and graph.inputs[pin] & justified
        ):
            justified.add(pin)
        elif pin in active and kind in DESIGNS | {
            "proposal",
            "position",
            "calculation",
            "interface",
            "function",
            "quality",
            "constraint",
        }:
            issue(
                "no-purpose",
                pin,
                "No requirement path to a need without relying on a preference or assumption",
            )
    drafts = []
    actual = {}
    other_edits = []
    for pin in sorted(active):
        spec = specs[pin]
        kind = spec["kind"]
        record = store.records[pin]
        if kind not in {"need", "part"} and not graph.up[pin]:
            issue("orphan", pin, "No path to a need")
        if record["state"] == "draft":
            drafts.append(pin)
            if selected:
                issue("draft", pin, "A reviewed revision is required")
        if selected:
            if spec.get("open"):
                issue("open", pin, "Resolve open limits before release", limits=spec["open"])
            if kind in OBLIGATIONS:
                for field in ("criterion", "conditions", "origin", "verification"):
                    if field not in spec:
                        issue("incomplete", pin, f"Missing {field}", field=field)
            if (
                kind in {"software", "mechanical", "schematic", "pcb", "calculation", "evidence"}
                and not record["hashes"]
                and not record.get("execution")
            ):
                issue("no-source", pin, "Link the native source or report")
        if kind == "evidence" and spec["outcome"] != "pass":
            issue("failed", pin, "Evidence does not report a pass")
        for target in sorted(graph.inputs[pin]):
            latest = graph.latest(target)
            if target != latest:
                issue(
                    "outdated",
                    pin,
                    f"Review {target} against {latest}",
                    input=target,
                    current=latest,
                )
        for name, saved in record["hashes"].items():
            if name not in actual:
                path = source_path(store.root, name)
                actual[name] = fingerprint(path) if path.is_file() else None
            if selected and actual[name] == digest(b""):
                issue("empty-source", pin, "The linked file is empty", path=name)
            if actual[name] and name == spec.get("read", {}).get("path"):
                try:
                    current = selection((store.root / name).read_bytes(), spec["read"])
                except ValueError:
                    current = None
                if current == record["snapshot"]:
                    if actual[name] != saved:
                        other_edits.append({"pin": pin, "path": name})
                    continue
                issue("changed", pin, "Imported fields changed or cannot be read", path=name)
            elif actual[name] != saved:
                issue(
                    "changed" if actual[name] else "missing",
                    pin,
                    "Source no longer matches this revision",
                    path=name,
                )
    dirty = {d["pin"] for d in diagnostics if "pin" in d}
    review = walk(graph.consumers, dirty) & active
    for pin in sorted(review):
        if specs[pin]["kind"] == "evidence":
            issue("stale", pin, "Review this result and its exact inputs")
    matrix = []
    if selected:
        design = walk(graph.inputs, selected["roots"])
        check_material(graph, design, issue)
        scope_findings(graph, design, review, issue)
        chosen = {specs[d]["choice"] for d in selected.get("decisions", [])}
        for pin in sorted(design):
            if specs[pin]["kind"] == "proposal" and pin not in chosen:
                issue("unselected", pin, "No decision selects this proposal")
        for pin in sorted(chosen - design):
            issue("unused", pin, "Chosen proposal is absent from the design")
        evidence = selected.get("evidence", [])
        for decision in selected.get("compatibility", []):
            claim = specs[decision]
            pair = {claim["board"], claim["replacement"]}
            if not pair <= design:
                issue("unused", decision, "The board and replacement must belong to the design")
            if not any(pair <= set(specs[e]["subjects"]) and e not in review for e in evidence):
                issue(
                    "compatibility-evidence",
                    decision,
                    "Check the board with the replacement schematic",
                )
        for pin in evidence:
            if not set(specs[pin]["subjects"]) <= design:
                issue("wrong-subject", pin, "Evidence names work outside the design")
        if not any(specs[p]["kind"] == "need" for p in design) or not any(
            specs[p]["kind"] in DESIGNS and store.records[p]["hashes"] for p in design
        ):
            issue("empty-design", config, "Select a design with native sources and a need")
        matrix, covered = verification_matrix(graph, design, evidence, review)
        for pin in sorted(design - covered):
            if specs[pin]["kind"] in DESIGNS - {"assembly"}:
                issue("untested-design", pin, "No applicable test covers this implementation")
        for row in matrix:
            if not row["passes"]:
                if row["fit_subjects"]:
                    issue(
                        "fit",
                        row["requirement"],
                        "Check all sides of the interface together",
                        subjects=row["fit_subjects"],
                    )
                else:
                    issue("unverified", row["requirement"], "No applicable passing evidence")
        review.update(d["pin"] for d in diagnostics if "pin" in d)
    return {
        "needs_review": sorted(review if selected else review & set(heads)),
        "other_edits": other_edits,
        "uncovered": gaps,
        "drafts": drafts,
        "pins": sorted(active),
        "mode": "configuration" if selected else "working",
        "matrix": matrix,
    }, diagnostics
