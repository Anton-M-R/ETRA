import Foundation

@main
struct OwnerFlow {
    static func checkBudget() {
        var estimate = Budget(currency: "EUR", tax: "included", limit: "100", paid: "20.10", committed: "30",
                              costs: [.init(name: "Shipping", amount: "4,90"), .init(name: "Tools", amount: "5")])
        precondition(estimate.forecast(bill: nil, checked: false) == nil)
        let manual = estimate.forecast(bill: nil, checked: true)
        precondition(manual?.known == 60 && manual?.remaining == 40)
        let offer = Bill.Subtotal(currency: "EUR", tax: "included", amount: "45.25", partial: false)
        precondition(estimate.forecast(bill: offer, checked: true)?.remaining == Decimal(string: "-5.25"))
        estimate.committed = ""
        let incomplete = estimate.forecast(bill: offer, checked: true)
        precondition(incomplete?.known == Decimal(string: "75.25") && incomplete?.remaining == nil)
        estimate.committed = "0"
        estimate.tax = "excluded"
        precondition(estimate.forecast(bill: offer, checked: true) == nil)
        estimate.tax = "included"
        estimate.currency = "USD"
        precondition(estimate.forecast(bill: offer, checked: true) == nil)
    }

    static func checkReview(root: URL, executable: URL) async throws {
        let unverified = #"{"path":"need.json","pin":"need@1","state":"draft"}"#
        let unknown = try JSONDecoder().decode(TraceRecord.self, from: Data(unverified.utf8))
        precondition(unknown.state == "unknown")
        let project = Project(store: root.appending(path: "Design"), executable: executable)
        let source = root.appending(path: "Inputs")
        let work = root.appending(path: "Managed")
        let records = "controller/.engtrace/records"
        try FileManager.default.createDirectory(at: source.appending(path: records), withIntermediateDirectories: true)
        let requirement = """
        {"pin":"fit@1","digest":"v1","state":"draft","spec":{"id":"fit","kind":"constraint","title":"Cable clearance",
         "criterion":"Keep 12 mm free","open":["Check bend radius"]}}
        """
        let assembly = """
        {"pin":"deck@1","digest":"v2","state":"draft","inputs":{"fit@1":"v1"},
         "spec":{"id":"deck","kind":"assembly","title":"Instrument deck"}}
        """
        let choice = """
        {"pin":"route@1","digest":"v3","spec":{"id":"route","kind":"decision","title":"Use the rear exit",
         "choice":"deck@1","reason":"Avoid the motor"}}
        """
        let part = """
        {"pin":"plug@2","digest":"v4","state":"draft","spec":{"kind":"part","id":"plug","title":"Cable plug",
         "unit_cost":"1.30","currency":"EUR","pack":4}}
        """
        for (name, body) in [("fit", requirement), ("deck", assembly), ("route", choice), ("plug", part)] {
            try Data(body.utf8).write(to: source.appending(path: "\(records)/\(name).json"))
        }
        let reviews = source.appending(path: "controller/.engtrace/reviews")
        try FileManager.default.createDirectory(at: reviews, withIntermediateDirectories: false)
        let approval = #"{"digest":"approval","reviewer":"Owner","records":{"fit@1":"v1","plug@2":"v4"}}"#
        let retirement = #"{"digest":"retirement","retire":"Discontinued","records":{"plug@2":"v4"}}"#
        let stale = #"{"digest":"stale","reviewer":"Owner","records":{"deck@1":"other"}}"#
        try Data(approval.utf8).write(to: reviews.appending(path: "approval.json"))
        try Data(retirement.utf8).write(to: reviews.appending(path: "retirement.json"))
        try Data(stale.utf8).write(to: reviews.appending(path: "stale.json"))
        try await project.create()
        let inventory = try await project.inventory(source)
        try await project.adopt(source, inventory: inventory.inventory, include: inventory.files.map(\.path),
                                proposal: "Layout", to: work)
        let original = try await project.overview().drafts.first.unwrap()
        let revised = requirement.replacingOccurrences(of: "12 mm", with: "16 mm")
        try Data(revised.utf8).write(to: work.appending(path: "\(records)/fit.json"))
        _ = try await project.workspaces(save: true)
        let status = try await project.overview()
        let save = try status.drafts.last.unwrap()
        let report = try await project.inspect(save, previous: original)
        precondition(report.records(matching: "16 MM", in: .requirements).map(\.pin) == ["fit@1"])
        precondition(report.records(matching: "12 mm", in: .all).isEmpty)
        precondition(report.records(matching: "bend radius", in: .issues).count == 1)
        precondition(report.records(matching: "motor", in: .decisions).map(\.pin) == ["route@1"])
        precondition(report.records(matching: "eur 1.30", in: .workshop).first?.fields["unit_cost"] == "1.30")
        let deck = try report.records(matching: "deck", in: .architecture).first.unwrap()
        precondition(report.dependencies.contains { $0.from.hasSuffix("fit.json") && $0.to == deck.path })
        precondition(report.impact.contains { $0.from == deck.path && $0.path.hasSuffix("route.json") })
        let summary = try await project.brief(save, previous: original, query: "clearance")
        precondition(summary.checkpoint == save.id && summary.brief.contains("fit@1") && !summary.interrupted)
        precondition(summary.issues.contains { $0.text == "Check bend radius" })
        precondition(summary.decisions.first?.choice == "deck@1")
        precondition(summary.constraints.contains { $0.pin == "fit@1" && $0.state == "reviewed" })
        precondition(report.records(matching: "reviewed", in: .requirements).map(\.pin) == ["fit@1"])
        precondition(deck.state == "draft")
        precondition(report.records(matching: "retired", in: .workshop).map(\.pin) == ["plug@2"])
        precondition(summary.changes?.affected.contains { $0.pin == "route@1" } == true)
        let unchanged = try await project.overview()
        precondition(unchanged.intent == nil && unchanged.revision == status.revision)
        // A new revision leaves the earlier file and all its consumers untouched.
        let next = revised.replacingOccurrences(of: "fit@1", with: "fit@2")
        try Data(next.utf8).write(to: work.appending(path: "\(records)/next.json"))
        _ = try await project.workspaces(save: true)
        let latest = try await project.overview().drafts.last.unwrap()
        let change = try await project.brief(latest, previous: save)
        let details = try await project.inspect(latest, previous: save)
        let paths = details.combinedImpact(change).map(\.path)
        precondition(paths.count == 3 && paths.contains(deck.path) && paths.contains("\(records)/route.json"))
    }

    static func checkWorkshop(root: URL, executable: URL) async throws {
        let design = Project(store: root.appending(path: "Build plan"), executable: executable)
        let stock = Project(store: root.appending(path: "Stock"), executable: executable)
        let source = root.appending(path: "Board")
        try FileManager.default.createDirectory(at: source, withIntermediateDirectories: false)
        let model = """
        {"schema":"etra.engineering/1","definitions":{"board":{},"heater":{"parts":{"element":1}},
          "mount":{"parts":{"clip":1}}},"occurrences":{"card":{"definition":"board"},
          "H1":{"definition":"heater","parent":"card"},"P1":{"definition":"mount","parent":"card"}},
          "items":{"element":{"unit":"each","location":"lab","offer":{"date":"2026-12-01",
          "pack":4,"price":"1.25","fee":"0.40","currency":"EUR","tax":"included"}},
          "other":{"unit":"each","location":"lab"},"clip":{"unit":"each","location":"lab"}}}
        """
        try Data(model.utf8).write(to: source.appending(path: "etra.json"))
        try await design.create()
        try await stock.create()
        let inventory = try await design.inventory(source)
        try await design.adopt(source, inventory: inventory.inventory, include: ["etra.json"],
                               proposal: "Pilot", to: root.appending(path: "Plan copy"))
        let status = try await design.overview()
        let plan = try status.drafts.first.unwrap()

        // The app only reads workshop data. Seed records through the same bundled owner API.
        func record(_ store: Project, _ op: String, _ fields: [String: Any] = [:]) throws {
            let process = Process()
            let input = Pipe()
            process.executableURL = executable
            process.arguments = ["api", store.store.path]
            process.standardInput = input
            process.standardOutput = FileHandle.nullDevice
            var body = fields
            body["op"] = op
            body["request_id"] = UUID().uuidString
            if op.hasPrefix("library.") { body["reason"] = "Workshop test" }
            try process.run()
            try input.fileHandleForWriting.write(contentsOf: JSONSerialization.data(withJSONObject: body))
            try input.fileHandleForWriting.close()
            process.waitUntilExit()
            precondition(process.terminationStatus == 0)
        }
        try record(stock, "library.stock.open")
        try record(stock, "library.stock.observe", ["item": "element", "unit": "each", "location": "lab",
                   "usable": 0, "observed_at": Int(Date().timeIntervalSince1970) - 60])
        let purchase: [String: Any] = ["source": "PO 7", "holder": status.project, "job": "card",
                                      "item": "element", "unit": "each", "location": "lab", "quantity": 1]
        try record(stock, "library.stock.order", purchase)
        let ledger = try await stock.stock()
        precondition(ledger.authority && ledger.orders.first?.pending == 1 && ledger.lots.first?.available == 0)
        let order = try ledger.orders.first.unwrap()
        try record(stock, "library.stock.receive", ["order": order.id, "source": "Parcel", "state": "reported",
                   "quantity": 1, "at": Int(Date().timeIntervalSince1970) - 5])
        let delivery = try await stock.stock()
        precondition(delivery.orders.first?.reported == 1 && delivery.orders.first?.received == 0)
        let bill = try await design.bill(plan, stock: stock.store)
        let current = try bill.current.lines["element"].unwrap()
        precondition(bill.snapshot.subtotalByTax["EUR"]?["included"] == "1.65" && bill.snapshot.incomplete)
        let estimate = Budget(currency: "EUR", tax: "included", limit: "100", paid: "0", committed: "0",
                              costs: [.init(name: "Freight", amount: "2.50")])
        let partial = estimate.forecast(bill: try bill.snapshot.subtotals.first.unwrap(), checked: true)
        precondition(partial?.known == Decimal(string: "4.15") && partial?.remaining == nil)
        precondition(current.free == 0 && current.missing == 1 && current.coveredByOrders == 1 && current.buy == 0)
        precondition(bill.current.lines["clip"]?.stockIssue == "no_matching_lot" && bill.current.lines["clip"]?.buy == nil)
        let other = Project(store: root.appending(path: "Second project"), executable: executable)
        try await other.create()
        let changedUnit = model.replacingOccurrences(of: #""clip":{"unit":"each""#, with: #""clip":{"unit":"pair""#)
        try Data(changedUnit.utf8).write(to: source.appending(path: "etra.json"))
        let revision = try await other.inventory(source)
        try await other.adopt(source, inventory: revision.inventory, include: ["etra.json"],
                              proposal: "Second plan", to: root.appending(path: "Second copy"))
        let second = try await other.overview().drafts.first.unwrap()
        let combined = try await stock.combinedBill([(design, plan), (other, second)])
        precondition(combined.lines["element"]?.fitted == 2 && combined.lines["element"]?.buy == 4)
        let conflict = try combined.lines["clip"].unwrap()
        precondition(conflict.stockIssue == "item_conflict" && conflict.fitted == nil && conflict.heldForJobs == nil)
        precondition(conflict.buy == nil && combined.conflicts?["clip"]?.count == 2)

        // A recovered order blocks the lot even for a project that cannot use the order.
        let backup = root.appending(path: "Stock backup")
        let recovered = Project(store: root.appending(path: "Recovered stock"), executable: executable)
        try await stock.backup(to: backup)
        try await recovered.recover(from: backup)
        try record(recovered, "library.stock.recover", ["former_writer_retired": true])
        try record(recovered, "library.stock.reconcile", ["all_receipts_supplied": true, "holders": [:]])
        try record(recovered, "library.stock.observe", ["lot": try ledger.lots.first.unwrap().lot,
                   "usable": 2, "observed_at": Int(Date().timeIntervalSince1970)])
        let recounted = try await recovered.stock()
        let blocked = try await other.bill(second, stock: recovered.store).current.lines["element"].unwrap()
        precondition(blocked.stockIssue == "order_uncertain" && blocked.buy == nil)
        precondition(recounted.certain && recounted.reconciled && recounted.lots.first?.usable == 2)
        precondition(recounted.lots.first?.available == nil)
        try record(recovered, "library.stock.order", purchase)
        let confirmed = try await recovered.stock()
        precondition(confirmed.lots.first?.available == 2)

        try record(design, "manufacturing.create", ["batch": "Cards", "checkpoint": plan.id, "units": ["SN_1": "card"]])
        try record(design, "manufacturing.record", ["batch": "Cards", "expected_version": 0, "source": "Log 4",
                   "at": "2026-12-01T10:15Z", "observations": ["SN_1": ["H1": ["state": "installed", "item": "other", "lot": "B"]]]])
        let batches = try await design.batches()
        precondition(batches.map(\.batch) == ["Cards"] && batches.first?.version == 1)
        let batch = try await design.build("Cards")
        let unit = try batch.units["SN_1"].unwrap()
        precondition(batch.checkpoint == plan.id && batch.version == 1 && unit.applicability == "unresolved")
        precondition(unit.positions["H1"]?.state == "substituted" && unit.positions["H1"]?.lot == "B")
        precondition(unit.positions["P1"]?.state == "unobserved" && unit.evidence.isEmpty)
        let first = try await design.build("Cards", version: 0)
        precondition(first.units["SN_1"]?.positions["H1"]?.state == "unobserved")
    }

    static func checkMissingReferences() {
        let historical = [
            Missing(path: ".engtrace/previous.json", target: "housing.step"),
            Missing(path: "controller/.engtrace/records/unit.json", target: "housing.step"),
            Missing(path: "controller/.engtrace/records/unit.json", target: "pin@2")
        ]
        let ordinary = [
            Missing(path: "board.kicad_pcb", target: "housing.step"),
            Missing(path: "old.engtrace/part.json", target: "housing.step"),
            Missing(path: ".engtrace-backup/config.json", target: ".engtrace/index.json")
        ]
        let mixed = MissingReferences(historical + ordinary, gaps: ["Missing inputs", "Other warning"])
        precondition(mixed.inputs == ["housing.step": ["board.kicad_pcb", "old.engtrace/part.json"],
                                     ".engtrace/index.json": [".engtrace-backup/config.json"]])
        precondition(mixed.history == ["housing.step": [historical[0].path, historical[1].path],
                                      "pin@2": [historical[2].path]])
        precondition(mixed.gaps == ["Missing inputs", "Other warning"])
        let historyOnly = MissingReferences(historical, gaps: mixed.gaps)
        precondition(historyOnly.inputs.isEmpty && historyOnly.history == mixed.history)
        precondition(historyOnly.gaps == ["Missing references in .engtrace history", "Other warning"])
    }

    @MainActor
    static func main() async throws {
        checkMissingReferences()
        checkBudget()
        let root = URL(fileURLWithPath: FileManager.default.currentDirectoryPath)
        let executable = root.appending(path: "ETRA.app/Contents/MacOS/etrad")
        try await checkWorkshop(root: root, executable: executable)
        try await checkReview(root: root, executable: executable)
        func project(_ name: String) -> Project {
            Project(store: root.appending(path: name), executable: executable)
        }

        let source = root.appending(path: "My copy")
        try FileManager.default.createDirectory(at: source, withIntermediateDirectories: false)
        let bytes = Data([0, 3, 255])
        try bytes.write(to: source.appending(path: "board"))
        do {
            try await project("My copy/Nested").create(avoiding: source)
            fatalError("Creation inside the source must fail before any write.")
        } catch {
            precondition(!FileManager.default.fileExists(atPath: source.appending(path: "Nested").path))
        }
        let imported = project("My project")
        try Data([2]).write(to: source.appending(path: "skip.txt"))
        try Data([3]).write(to: source.appending(path: ".env"))
        try await imported.create(avoiding: source)
        let inventory = try await imported.inventory(source)
        precondition(inventory.excluded.map(\.path) == [".env"])
        let workspace = root.appending(path: "Work")
        try await imported.adopt(source, inventory: inventory.inventory, include: ["board"],
                                 proposal: "Original", to: workspace)
        precondition(!FileManager.default.fileExists(atPath: workspace.appending(path: "skip.txt").path))
        let original = try await imported.status()
        let input = try original.drafts.first.unwrap()
        try Data([4]).write(to: workspace.appending(path: "board"))
        let claim = workspace.appending(path: "evidence/timing")
        try FileManager.default.createDirectory(at: claim, withIntermediateDirectories: true)
        try Data("Measure at the input.".utf8).write(to: claim.appending(path: "source.txt"))
        try Data("[]".utf8).write(to: claim.appending(path: "observations.json"))
        let method = """
        {"schema":"etra.method/1","scope":"delay","subject":"board","specimen":"unit A",
         "inputs":[],"modes":["start"],"repeats":1,"conditions":"20 C","tool":"timer",
         "environment":"bench","settings":"1 ms",
         "controls":[{"signal":"trigger","point":"input","unit":"count","lower":1}],
         "criteria":[{"signal":"time","point":"input","unit":"ms","upper":120}]}
        """
        try Data(method.utf8).write(to: claim.appending(path: "method.json"))
        let reopened = project("My project")
        let session = Session(rememberRecents: false)
        session.context = Context(project: reopened, status: original, workspaces: [], syncError: nil)
        session.panel = .decide(.goal("Unsaved text"))
        await session.reconcileAfterEditing()
        let pending = try await reopened.overview()
        precondition(pending.drafts.count == 1 && session.panel != nil)
        session.panel = nil
        try await reopened.decide(.pause(true), reason: "Wait for the save.", on: original)
        await session.reconcileAfterEditing()
        let paused = try await reopened.overview()
        precondition(paused.drafts.count == 1 && session.context?.status.paused == true)
        let pausedWindow = Session(rememberRecents: false)
        try await pausedWindow.load(project("My project"))
        precondition(pausedWindow.recent.isEmpty)
        precondition(pausedWindow.context?.workspaces.first?.state == "editing")
        let saved = try pausedWindow.context.unwrap().workspaces.first.unwrap()
        precondition(saved.checkpoint == input.id && saved.published)
        try await reopened.retryCopy(saved, on: paused, source: source)
        let edited = try Data(contentsOf: workspace.appending(path: "board"))
        precondition(edited == Data([4]))
        try await pausedWindow.prepareCheck()
        precondition(pausedWindow.context?.status.drafts.count == 1)
        precondition(pausedWindow.context?.workspaces.first?.unsettled != 0)
        try await reopened.decide(.pause(false), reason: "Resume.", on: paused)
        await session.reconcileAfterEditing()
        precondition(session.context?.workspaces.first?.saved == true)
        let updated = try await reopened.status()
        precondition(updated.drafts.count == 2)
        let tested = try updated.drafts.last.unwrap()
        let inspection = try await reopened.inspect(tested, previous: input)
        precondition(inspection.impact.contains { $0.path == "board" })
        precondition(inspection.provenance?.omitted == ["skip.txt"])
        let claims = try await reopened.claims(tested)
        precondition(claims == ["timing"])
        let assessment = try await reopened.assess(tested, claim: claims[0])
        precondition(assessment.baseline.observations.criterion == "unchecked")
        try await reopened.fork(input, proposal: "New option", to: root.appending(path: "Option"))
        let forked = try Data(contentsOf: root.appending(path: "Option/board"))
        precondition(forked == bytes)
        let output = root.appending(path: "Recovered")
        try await imported.restore(input, to: output)
        let copy = try Data(contentsOf: output.appending(path: "board"))
        precondition(copy == bytes)
        try Data([1]).write(to: output.appending(path: "board"))
        do {
            try await imported.restore(input, to: output)
            fatalError("Restore replaced an existing directory.")
        } catch {
            let unchanged = try Data(contentsOf: output.appending(path: "board"))
            precondition(unchanged == Data([1]))
        }
        let unchanged = try Data(contentsOf: source.appending(path: "board"))
        precondition(unchanged == bytes)
        let backup = root.appending(path: "Backup")
        try await imported.backup(to: backup)
        let recovered = project("Restored")
        try await recovered.recover(from: backup)
        let detached = try await recovered.workspaces()
        let restored = try await recovered.status()
        precondition(detached.isEmpty && restored.drafts.count == 3)

        let model = root.appending(path: "ETRA.app/Contents/Resources/etra.json")
        let data = try Data(contentsOf: model)
        let document = try JSONSerialization.jsonObject(with: data, options: .mutableContainers) as! NSMutableDictionary
        let checks = document["checks"] as! NSMutableDictionary
        let budget = checks["budget"] as! NSMutableDictionary
        budget["requires"] = ["plan"]
        func editModel() throws {
            try JSONSerialization.data(withJSONObject: document).write(to: workspace.appending(path: "etra.json"))
        }
        try editModel()
        try await session.prepareCheck()
        guard case .decide(.check(let latest, _)) = session.panel, let fresh = session.context?.status else {
            fatalError("Run Check did not select the newly saved proposal.")
        }
        precondition(latest.seq == 4 && latest == fresh.heads.first)
        let first = try await reopened.engineering(latest, previous: nil, on: fresh).checks["budget"].unwrap()
        precondition(first.criterion == "met" && first.support == "violated")
        precondition(first.modes["normal"]?.support == "violated")
        session.panel = nil
        checks.removeObject(forKey: "plan")
        try editModel()
        try await session.load(reopened, scan: .inspect)
        precondition(session.context?.status.drafts.count == 4)
        await session.reconcileAfterEditing()
        let second = try await reopened.overview()
        let follow = try await reopened.engineering(second.drafts.last.unwrap(), previous: latest, on: second)
        precondition(follow.checks["budget"]?.support == "unresolved")
        precondition(follow.checks["budget"]?.modes["normal"]?.support == "unresolved")
        let option = try await reopened.workspaces().first { $0.proposal == "New option" }.unwrap()
        try await imported.retryCopy(option, on: second, source: nil)
        precondition(second.draft(saved.checkpoint)?.seq == 1)
        precondition(second.heads.first(where: { $0.proposal == saved.proposal })?.seq == 5)
        try FileManager.default.moveItem(at: workspace, to: root.appending(path: "Moved"))
        try await session.prepareCheck()
        precondition(session.panel == nil && session.context?.workspaces.contains { $0.unsettled == nil } == true)
        let missing = try session.context.unwrap().workspaces.first { $0.proposal == "Original" }.unwrap()
        do {
            try await reopened.detach(saved)
            fatalError("A stale checkpoint detached the working copy.")
        } catch { }
        try await reopened.detach(missing)
        let remaining = try await reopened.workspaces()
        precondition(remaining.count == 1 && remaining.first?.proposal == option.proposal)
        let preserved = try Data(contentsOf: root.appending(path: "Moved/board"))
        precondition(preserved == Data([4]))
        let freshFolder = root.appending(path: "Clean copy")
        try await reopened.fork(input, proposal: "Clean copy", to: freshFolder)
        let clean = try await reopened.workspaces().first { $0.proposal == "Clean copy" }.unwrap()
        try await reopened.detach(clean)
        let cleanBytes = try Data(contentsOf: freshFolder.appending(path: "board"))
        let retained = try await reopened.overview()
        precondition(cleanBytes == bytes && retained.draft(clean.checkpoint) != nil)

        let sample = project("Sensor hub")
        try await sample.createSample()
        let quick = try await sample.overview()
        precondition(quick.checks.first?.verification == "pending" && quick.checks.first?.current == false)
        let start = try await sample.status()
        let agents = try await sample.agents()
        precondition(agents.protection == "advisory" && agents.delegations.isEmpty)
        let baseline = try start.selected.unwrap()
        let candidate = try start.drafts.last.unwrap()
        precondition(baseline != candidate && !start.concerns.isEmpty && !start.checks.isEmpty)
        let diff = try await sample.compare(baseline, candidate, on: start)
        precondition(diff.changes.map(\.path).contains("etra.json"))
        let report = try await sample.engineering(candidate, previous: baseline, on: start)
        precondition(report.checks["budget"]?.modes["normal"]?.max == "5.14")
        precondition(report.impact.contains { $0.path == ["load", "budget"] })
        try await sample.decide(.select(candidate), reason: "Explore this option.", on: start)
        do {
            try await sample.decide(.pause(true), reason: "Out of date.", on: start)
            fatalError("A stale view changed the project.")
        } catch {
            precondition(error.localizedDescription.contains("refresh_required"))
        }
        var state = try await sample.status()
        precondition(state.selected == candidate && !state.concerns.isEmpty && state.releases.isEmpty)
        try await sample.decide(.undo, reason: "Keep the first option.", on: state)
        state = try await sample.status()
        precondition(state.selected == baseline)
        for action in [Action.pause(true), .goal("  Revised goal.\n"), .goal(""), .undo,
                       .observe("A second measurement.", baseline)] {
            try await sample.decide(action, reason: "Owner review.", on: state)
            state = try await sample.status()
        }
        precondition(state.goal == "  Revised goal.\n" && state.paused)
        precondition(state.concerns.count == start.concerns.count + 1)
        for concern in state.concerns {
            try await sample.decide(.resolve(concern, "Fixture changed."), reason: "Repeat.", on: state)
            state = try await sample.status()
        }
        try await sample.decide(.check(baseline, "restore"), reason: "Verify the files.", on: state)
        state = try await sample.status()
        precondition(state.concerns.isEmpty && state.checks.last?.current == true)
    }
}

extension Optional {
    func unwrap() throws -> Wrapped {
        guard let value = self else { throw CocoaError(.fileReadCorruptFile) }
        return value
    }
}
