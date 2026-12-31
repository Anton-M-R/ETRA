import Foundation

struct OwnerError: LocalizedError {
    let message: String
    init(_ message: String) { self.message = message }
    var errorDescription: String? { message }
}

struct Draft: Decodable, Identifiable, Hashable {
    let checkpoint, proposal, manifest: String
    let seq: Int
    let head: Bool
    let parent: String?
    var id: String { checkpoint }
    var label: String { "\(proposal) · Save \(seq)" }
}

struct Decision: Decodable, Identifiable {
    let id, op, reason: String
    let revision, recordedAt: Int
    let text, checkpoint, purpose, target, observation: String?
    let paused: Bool?
    struct Basis: Decodable {
        let goal, intent: String?
        let paused: Bool?
    }
    let basis: Basis
}

struct Concern: Decodable, Identifiable {
    let id, text, reason: String
    let checkpoint: String?
}

struct Receipt: Decodable, Identifiable {
    let id, checkpoint, purpose, manifest: String
    let verification: String?
    let current: Bool
    let invalidatedBy: [String]
    var label: String { purpose == "source-review" ? "File integrity" : "Test restore" }
}

struct Status: Decodable {
    let project, goal: String
    let revision: Int
    let paused: Bool
    let intent, undoTarget: String?
    let drafts: [Draft]
    let decisions: [Decision]
    let concerns: [Concern]
    let checks, releases: [Receipt]

    func draft(_ id: String?) -> Draft? { drafts.first { $0.id == id } }
    func label(_ id: String?) -> String { draft(id)?.label ?? "None recorded" }
    var selected: Draft? { draft(intent) }
    var heads: [Draft] { drafts.reversed().filter(\.head) }
    var undoable: Decision? { decisions.first { $0.id == undoTarget } }
    func applies(_ concern: Concern, to draft: Draft) -> Bool {
        concern.checkpoint == nil || self.draft(concern.checkpoint)?.manifest == draft.manifest
    }
}

enum Action {
    case goal(String), select(Draft), undo, pause(Bool)
    case observe(String, Draft?), resolve(Concern, String)
    case check(Draft, String), release(Receipt)

    var body: [String: Any] {
        switch self {
        case .goal(let text): return ["op": "goal", "text": text]
        case .select(let draft): return ["op": "select", "checkpoint": draft.id]
        case .undo: return ["op": "undo"]
        case .pause(let paused): return ["op": "pause", "paused": paused]
        case .observe(let text, let draft):
            var request = ["op": "observe", "text": text]
            request["checkpoint"] = draft?.id
            return request
        case .resolve(let report, let text):
            return ["op": "resolve", "observation": report.id, "text": text]
        case .check(let draft, let purpose):
            return ["op": "check", "checkpoint": draft.id, "purpose": purpose]
        case .release(let check):
            return ["op": "release", "checkpoint": check.checkpoint, "purpose": check.purpose, "check": check.id]
        }
    }
}

struct Entry: Decodable, Identifiable {
    let path, kind: String
    let size, execute: Int?
    let sha256: String?
    var id: String { path }
}

struct Change: Decodable, Identifiable {
    let path, kind: String
    let before, after: Entry?
    var id: String { path }
}

struct Comparison: Decodable {
    let revision: Int
    let changes: [Change]
}

struct Engineering: Decodable {
    struct Finding: Decodable {
        let title, severity: String
        let subject, reason: String?
    }
    struct Mode: Decodable {
        let criterion, support: String
        let min, max: String?
        let members: [String]?
    }
    struct Check: Decodable {
        let criterion, support: String
        let basis, unit: String?
        let modes: [String: Mode]
    }
    struct Impact: Decodable {
        let change: String
        let path: [String]
    }
    let findings: [Finding]
    let impact: [Impact]
    let checks: [String: Check]
    let investigation: String?
    let revision: Int
    let bill: Bill?
}

struct Brief: Decodable {
    struct Counts: Decodable {
        let files, pins, current, inputReferences, missing, conflicts: Int
    }
    struct Item: Decodable {
        let pin, path, title, kind, state, reason, criterion, excerpt, from: String?
        let text, choice, target, basis, revises: String?
        let inputs, consumers: [String]?
        let current, present: Bool?
        let line: Int?
    }
    struct Changes: Decodable {
        let files, affected, unaffectedConfigurations: [Item]
    }
    let checkpoint, brief: String
    let interrupted: Bool
    let counts: Counts
    let matches, configurations, constraints, assumptions, issues, standalone, decisions, conflicts: [Item]
    let omitted: [String: Int]
    let changes: Changes?
}

// An imported specification is project data. Keep unusual fields searchable
// without requiring every revision to conform to a current record schema.
struct TraceRecord: Decodable, Identifiable {
    let path, pin, state, kind, title: String
    let fields: [String: String]
    let searchText: String
    var id: String { path }

    private struct Field: Decodable {
        let text: String
        init(from decoder: Decoder) throws {
            let value = try decoder.singleValueContainer()
            if let string = try? value.decode(String.self) { text = string }
            else if let list = try? value.decode([Field].self) { text = list.map(\.text).joined(separator: "\n") }
            else if let table = try? value.decode([String: Field].self) {
                text = table.keys.sorted().map { "\($0) = \(table[$0]!.text)" }.joined(separator: "\n")
            } else if let number = try? value.decode(Decimal.self) { text = String(describing: number) }
            else if let flag = try? value.decode(Bool.self) { text = String(flag) }
            else { text = "Unknown" }
        }
    }

    enum CodingKeys: String, CodingKey { case path, pin, effectiveState, spec }
    init(from decoder: Decoder) throws {
        let row = try decoder.container(keyedBy: CodingKeys.self)
        path = try row.decode(String.self, forKey: .path)
        pin = (try? row.decode(String.self, forKey: .pin)) ?? ""
        // A later review can change the state without changing the original file.
        state = (try? row.decode(String.self, forKey: .effectiveState)) ?? (pin.isEmpty ? "" : "unknown")
        fields = (try? row.decode([String: Field].self, forKey: .spec))?.mapValues(\.text) ?? [:]
        kind = fields["kind"] ?? "record"
        title = fields["title"] ?? (pin.isEmpty ? path : pin)
        searchText = ([path, pin, state] + fields.values).joined(separator: "\n").lowercased()
    }

    enum Group: String, CaseIterable {
        case all = "All records", requirements = "Requirements", architecture = "Architecture"
        case decisions = "Decisions", issues = "Questions", workshop = "Workshop"
    }

    func belongs(to group: Group) -> Bool {
        switch group {
        case .all: true
        case .requirements: ["need", "function", "constraint", "quality", "requirement"].contains(kind)
        case .architecture: ["configuration", "assembly", "interface", "mechanical", "schematic", "pcb", "software"].contains(kind)
        case .decisions: ["decision", "proposal"].contains(kind)
        case .issues: fields["open"]?.isEmpty == false || (kind == "challenge" && fields["answer"] == nil)
        case .workshop: ["bom", "part", "stock", "build"].contains(kind)
        }
    }
}

struct Exclusion: Decodable {
    let path, reason: String
}

struct Missing: Decodable {
    let path, target: String
}

struct MissingReferences {
    private(set) var inputs: [String: [String]] = [:]
    private(set) var history: [String: [String]] = [:]
    let gaps: [String]

    init(_ missing: [Missing], gaps: [String]) {
        for item in missing {
            if item.path.split(separator: "/").contains(".engtrace") {
                history[item.target, default: []].append(item.path)
            } else {
                inputs[item.target, default: []].append(item.path)
            }
        }
        let historicalOnly = inputs.isEmpty && !history.isEmpty
        self.gaps = gaps.map {
            historicalOnly && $0 == "Missing inputs" ? "Missing references in .engtrace history" : $0
        }
    }
}

struct Workspace: Decodable, Identifiable {
    let proposal, destination, state, checkpoint, requestId: String
    let saved, published: Bool
    let unsettled: Int?
    let changes: [Change]
    let gaps: [String]
    let excluded: [Exclusion]?
    let missing: [Missing]?
    var id: String { proposal }
}

struct Inventory: Decodable {
    let inventory: String
    let files: [Entry]
    let bytes: Int
    let excluded: [Exclusion]
    let gaps, unknown: [String]
    let missing: [Missing]
}

struct InspectionReport: Decodable {
    struct Origin: Decodable {
        let inventory: String
        let include, omitted: [String]
        let excluded: [Exclusion]
    }
    struct Impact: Decodable {
        let path, reason: String
        let from: String?
    }
    struct Interface: Decodable { let path, kind: String }
    struct Dependency: Decodable {
        let from, to, basis: String
        let confidence: String?
    }
    let dependencies: [Dependency]
    let records: [TraceRecord]
    let provenance: Origin?
    let impact: [Impact]
    let interfaceChanges: [Interface]
    let gaps, unknown: [String]
    let missing: [Missing]
    let interrupted: Bool

    func records(matching query: String, in group: TraceRecord.Group) -> [TraceRecord] {
        let terms = query.lowercased().split(whereSeparator: \.isWhitespace)
        return records.filter { record in
            record.belongs(to: group) && terms.allSatisfy { record.searchText.contains($0) }
        }
    }

    // File inspection follows changed bytes. The brief also traces a new pin
    // back to consumers of the earlier revision that it supersedes.
    func combinedImpact(_ brief: Brief) -> [Impact] {
        let paths = Set(impact.map(\.path))
        let additional = brief.changes?.affected.compactMap { item -> Impact? in
            guard let path = item.path, !paths.contains(path) else { return nil }
            return Impact(path: path, reason: "Review dependent work · \(item.basis ?? "linked revision")", from: item.from)
        }
        return impact + (additional ?? [])
    }
}

struct Order: Decodable, Identifiable {
    struct Event: Decodable {
        let source, state, reason: String
        let quantity, at: Int
    }
    let order, source, job, item, location, unit: String
    let holder: String?
    let quantity, ordered, received, reported, pending, cancelled: Int
    let certain: Bool
    let events: [Event]
    var id: String { order }
}

struct Stock: Decodable {
    struct Lot: Decodable, Identifiable {
        let lot, item, location, unit: String
        let usable, observedAt: Int?
        let committed, shortage: Int
        let countRequired, orderCheckRequired: Bool
        private let balance: Int
        var id: String { lot }

        // The balance can be positive while a recovered order blocks reservations.
        var available: Int? { countRequired || orderCheckRequired ? nil : balance }

        private enum CodingKeys: String, CodingKey {
            case lot, item, location, unit, usable, observedAt, committed, shortage, countRequired, orderCheckRequired
            case balance = "available"
        }
    }
    let project: String
    let authority, certain, reconciled: Bool
    let generation: Int
    let lots: [Lot]
    let orders: [Order]
}

struct Bill: Decodable {
    struct Subtotal: Hashable {
        let currency, tax, amount: String
        let partial: Bool
    }

    var subtotals: [Subtotal] {
        let partial = incomplete || subtotalByTax.count > 1
        return subtotalByTax.keys.sorted().flatMap { currency in
            let amounts = subtotalByTax[currency] ?? [:]
            return amounts.sorted { $0.key < $1.key }.map {
                Subtotal(currency: currency, tax: $0.key, amount: $0.value, partial: partial || amounts.count > 1)
            }
        }
    }

    struct Offer: Decodable {
        let date, price, currency, tax: String
        let fee: String?
        let pack: UInt64
    }
    struct Item: Decodable {
        let unit, location: String
        let variant, substitutionClass: String?
        let offer: Offer?
    }
    struct Demand: Decodable {
        let path: [String]
        let quantity: UInt64
        let project: String?
    }
    struct Conflict: Decodable {
        let project: String
        let item: Item?
    }
    struct Line: Decodable {
        let item: Item?
        let paths: [Demand]
        let fitted, heldForJobs, uncovered: UInt64?
        let free, missing, buy, packs, pending, coveredByOrders: UInt64?
        let stockIssue, cost, installedValue: String?
        let orders: [Order]?
    }
    let lines: [String: Line]
    let incomplete: Bool
    let subtotalByTax: [String: [String: String]]
    let asOf, generation: Int?
    let authority: String?
    let unmatchedOrders: [Order]?
    let conflicts: [String: [Conflict]]?
}

struct BillComparison: Decodable {
    let checkpoint, manifest: String
    let snapshot, current: Bill
}

// A what-if calculation for one currency and tax treatment. Never write these
// amounts back as purchases, counts, offers or owner decisions.
struct Budget: Equatable {
    struct Cost: Identifiable, Equatable {
        let id = UUID()
        var name = "", amount = ""
    }
    struct Forecast {
        let known, remaining: Decimal?
        let gaps: [String]
    }
    var currency = "", tax = "", limit = "", paid = "", committed = ""
    var costs = [Cost()]

    func forecast(bill: Bill.Subtotal?, checked: Bool) -> Forecast? {
        guard checked, currency.wholeMatch(of: /[A-Z]{3}/) != nil,
              !tax.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty else { return nil }
        var gaps: [String] = []
        func amount(_ text: String, _ label: String) -> Decimal? {
            let value = text.trimmingCharacters(in: .whitespacesAndNewlines)
            guard value.wholeMatch(of: /[0-9]{1,24}([.,][0-9]{1,9})?/) != nil else {
                gaps.append(label)
                return nil
            }
            return Decimal(string: value.replacingOccurrences(of: ",", with: "."), locale: Locale(identifier: "en_US_POSIX"))
        }
        let budget = amount(limit, "Budget")
        var amounts = [amount(paid, "Paid"), amount(committed, "Unpaid commitments")]
        if let bill {
            guard currency == bill.currency && tax == bill.tax else { return nil }
            amounts.append(amount(bill.amount, "Bill subtotal"))
            if bill.partial { gaps.append("Other prices or unresolved bill lines") }
        }
        for cost in costs {
            let name = cost.name.trimmingCharacters(in: .whitespacesAndNewlines)
            let value = amount(cost.amount, name.isEmpty ? "Additional cost" : name)
            if name.isEmpty && value != 0 { gaps.append("Cost name") }
            amounts.append(value)
        }
        let entered = amounts.compactMap { $0 }
        let total = entered.reduce(Decimal.zero, +)
        return Forecast(known: entered.isEmpty ? nil : total, remaining: gaps.isEmpty ? budget.map { $0 - total } : nil, gaps: gaps)
    }
}

struct Batch: Decodable, Identifiable {
    let batch, checkpoint: String
    let version: Int
    var id: String { batch }
}

struct Build: Decodable {
    struct Position: Decodable {
        let planned, state: String
        let actual, description, lot, source, at: String?
    }
    struct Trial: Decodable {
        let check, checkpointApplicability, applicability: String
        let capturedAt: String?
        let positions, missingSubjects, afterTrial: [String]
    }
    struct Unit: Decodable {
        let root, applicability: String
        let positions: [String: Position]
        let affectedChecks: [String: [String]]
        let evidence: [String: Trial]
    }
    let batch, checkpoint: String
    let version: Int
    let units: [String: Unit]
}

struct Agents: Decodable {
    struct Terms: Decodable {
        let purpose, mode, deliverable, stopRule, question, approach, nextCheck: String?
    }
    struct Item: Decodable, Identifiable {
        let id, state: String
        let body: Terms?
        let reason, process, provider, requestedModel, reportedModel, modelStatus: String?
    }
    struct Effect: Decodable {
        let destination, operation, state: String
        let maximum, held: Int
        let actual: Int?
    }
    struct Result: Decodable {
        let question, summary, outcome, standing: String
        let nextCheck: String?
        let files: [String]
    }
    let protection: String
    let delegations, assignments, attempts: [Item]
    let effects: [Effect]
    let results: [Result]
}

struct Assessment: Decodable {
    struct Reading: Decodable {
        let signal, point, unit: String
        let bounds: [Int]
    }
    struct Sample: Decodable {
        let trial, specimen, at, conditions: String
        let readings: [Reading]
    }
    struct Run: Decodable {
        let trial, mode, applicability, agreement, criterion: String
        let gaps: [String]
    }
    struct Summary: Decodable {
        let criterion: String
        let conflict: Bool
        let runs: [Run]
    }
    struct Basis: Decodable { let observations: Summary }
    struct Raw: Decodable { let observations: [Sample] }
    struct Qualification: Decodable { let reasons: [String] }
    let revision: Int
    let reliance, source: String
    let baseline: Basis
    let raw: Raw
    let qualification: Qualification
}

private struct Envelope: Decodable {
    enum CodingKeys: String, CodingKey { case version = "protocol", project }
    let version: Int
    let project: String
}

actor Project {
    let store: URL
    private let executable: URL
    private var identity: String?

    init(store: URL, executable: URL = Bundle.main.bundleURL.appending(path: "Contents/MacOS/etrad")) {
        self.store = store
        self.executable = executable
    }

    // One operation per process. Drain output before waiting, even for large manifests.
    private func response(_ args: [String], input: Data?) throws -> Data {
        let task = Process()
        let pipe = Pipe()
        let stdin = Pipe()
        task.executableURL = executable
        task.arguments = args
        task.standardOutput = pipe
        task.standardError = pipe
        task.standardInput = stdin
        try task.run()
        if let input { try stdin.fileHandleForWriting.write(contentsOf: input) }
        try stdin.fileHandleForWriting.close()
        let data = pipe.fileHandleForReading.readDataToEndOfFile()
        task.waitUntilExit()
        guard task.terminationStatus == 0 else {
            let detail = String(decoding: data, as: UTF8.self).trimmingCharacters(in: .whitespacesAndNewlines)
            throw OwnerError(detail.isEmpty ? "No receipt arrived. Refresh before trying again." : detail)
        }
        let envelope = try JSONDecoder().decode(Envelope.self, from: data)
        guard envelope.version == 1, identity == nil || identity == envelope.project else {
            throw OwnerError("The service or project changed. Close the project and open it again.")
        }
        identity = envelope.project
        return data
    }

    private func run<T: Decodable>(_ args: [String], input: Data? = nil, as: T.Type) throws -> T {
        let data = try response(args, input: input)
        let decoder = JSONDecoder()
        decoder.keyDecodingStrategy = .convertFromSnakeCase
        do {
            return try decoder.decode(T.self, from: data)
        } catch {
            throw OwnerError("Could not read the service reply. \(String(describing: error))")
        }
    }

    private func requestData(_ body: [String: Any]) throws -> Data {
        var request = body
        request["protocol"] = 1
        request["project"] = identity
        return try JSONSerialization.data(withJSONObject: request)
    }

    private func api<T: Decodable>(_ body: [String: Any], as: T.Type) throws -> T {
        try run(["api", store.path], input: requestData(body), as: T.self)
    }

    func status() throws -> Status {
        try api(["op": "status"], as: Status.self)
    }

    func overview() throws -> Status {
        try api(["op": "overview"], as: Status.self)
    }

    func decide(_ action: Action, reason: String, on status: Status) throws {
        var request = action.body
        request["request_id"] = UUID().uuidString
        request["expected_revision"] = status.revision
        request["reason"] = reason
        if case .undo = action { request["target"] = status.undoable?.id }
        _ = try api(request, as: Envelope.self)
    }

    func compare(_ left: Draft, _ right: Draft, on status: Status) throws -> Comparison {
        let result = try api(["op": "compare", "left": left.id, "right": right.id], as: Comparison.self)
        guard result.revision == status.revision else { throw OwnerError("refresh_required") }
        return result
    }

    func engineering(_ draft: Draft, previous: Draft?, on status: Status) throws -> Engineering {
        var request = ["op": "engineering", "checkpoint": draft.id]
        request["previous"] = previous?.id
        let report = try api(request, as: Engineering.self)
        guard report.revision == status.revision else { throw OwnerError("refresh_required") }
        return report
    }

    func inspect(_ draft: Draft, previous: Draft?) throws -> InspectionReport {
        try Task.checkCancellation()
        var request = ["op": "native.inspect", "checkpoint": draft.id]
        request["previous"] = previous?.id
        return try api(request, as: InspectionReport.self)
    }

    func brief(_ draft: Draft, previous: Draft?, query: String = "") throws -> Brief {
        try Task.checkCancellation()
        var request = ["op": "native.brief", "checkpoint": draft.id]
        request["previous"] = previous?.id
        if !query.isEmpty { request["query"] = query }
        return try api(request, as: Brief.self)
    }

    func stock() throws -> Stock {
        try api(["op": "library.stock.status"], as: Stock.self)
    }

    func bill(_ draft: Draft, stock: URL) throws -> BillComparison {
        let result = try run(["open", store.path, "bill", draft.id, "--stock", stock.path], as: BillComparison.self)
        guard result.checkpoint == draft.id && result.manifest == draft.manifest else {
            throw OwnerError("The plan changed. Refresh and check the save before you continue.")
        }
        return result
    }

    // Keep service demand fields and item IDs intact across the two stores.
    private func demand(_ draft: Draft) throws -> Data {
        let request = try requestData(["op": "library.stock.demand", "checkpoint": draft.id])
        return try response(["api", store.path], input: request)
    }

    func combinedBill(_ selections: [(Project, Draft)]) async throws -> Bill {
        var plans: [[String: Any]] = []
        for (project, draft) in selections {
            try Task.checkCancellation()
            let data = try await project.demand(draft)
            guard let reply = try JSONSerialization.jsonObject(with: data) as? [String: Any],
                  let demand = reply["demand"] as? [String: Any],
                  demand["checkpoint"] as? String == draft.id, demand["manifest"] as? String == draft.manifest,
                  demand["project"] as? String == reply["project"] as? String else {
                throw OwnerError("The plan changed. Reload the selected projects.")
            }
            plans.append(["demand": demand])
        }
        return try api(["op": "library.stock.bill", "plans": plans], as: Bill.self)
    }

    func batches() throws -> [Batch] {
        struct Listing: Decodable { let batches: [Batch] }
        return try api(["op": "manufacturing.list"], as: Listing.self).batches
    }

    func build(_ batch: String, version: Int? = nil) throws -> Build {
        var request: [String: Any] = ["op": "manufacturing.inspect", "batch": batch]
        request["version"] = version
        return try api(request, as: Build.self)
    }

    func entries(_ draft: Draft) throws -> [Entry] {
        struct Manifest: Decodable { let entries: [Entry] }
        return try run(["open", store.path, "show", draft.id], as: Manifest.self).entries
    }

    func claims(_ draft: Draft) throws -> [String] {
        try entries(draft).compactMap { entry in
            let parts = entry.path.split(separator: "/")
            guard entry.kind == "file", parts.count == 3, parts[0] == "evidence",
                  parts[2] == "method.json" else { return nil }
            return String(parts[1])
        }
    }

    func assess(_ draft: Draft, claim: String) throws -> Assessment {
        try api(["op": "evidence.assess", "checkpoint": draft.id, "claim": claim], as: Assessment.self)
    }

    func restore(_ draft: Draft, to folder: URL) throws {
        _ = try run(["open", store.path, "restore", draft.id, folder.path], as: Envelope.self)
    }

    func create(avoiding source: URL? = nil) throws {
        if let source { try requireSeparate(store, from: source) }
        _ = try run(["create", store.path], as: Envelope.self)
    }

    func inventory(_ source: URL) throws -> Inventory {
        try api(["op": "native.inventory", "source": source.path], as: Inventory.self)
    }

    func adopt(_ source: URL, inventory: String, include: [String], proposal: String,
               to folder: URL, requestID: String = UUID().uuidString) throws {
        try requireSeparate(folder, from: source)
        _ = try api(["op": "native.adopt", "source": source.path, "inventory": inventory,
                     "include": include, "proposal": proposal, "destination": folder.path,
                     "request_id": requestID], as: Envelope.self)
    }

    func fork(_ draft: Draft, proposal: String, to folder: URL, requestID: String = UUID().uuidString) throws {
        _ = try api(["op": "native.fork", "checkpoint": draft.id, "proposal": proposal,
                     "destination": folder.path, "request_id": requestID], as: Envelope.self)
    }

    // The creation receipt survives a crash after the service commits the save.
    func retryCopy(_ copy: Workspace, on status: Status, source: URL?) throws {
        guard let draft = status.draft(copy.checkpoint) else { throw OwnerError("refresh_required") }
        let folder = URL(fileURLWithPath: copy.destination, isDirectory: true)
        if let parent = status.draft(draft.parent) {
            try fork(parent, proposal: copy.proposal, to: folder, requestID: copy.requestId)
        } else if let source, let origin = try inspect(draft, previous: nil).provenance {
            try adopt(source, inventory: origin.inventory, include: origin.include, proposal: copy.proposal,
                      to: folder, requestID: copy.requestId)
        } else {
            throw OwnerError("The original file selection is unavailable. Inspect the retained save.")
        }
    }

    func detach(_ copy: Workspace) throws {
        _ = try api(["op": "native.detach", "proposal": copy.proposal, "expected": copy.checkpoint,
                     "request_id": UUID().uuidString], as: Envelope.self)
    }

    func workspaces(save: Bool = false) throws -> [Workspace] {
        struct Sync: Decodable { let workspaces: [Workspace] }
        return try api(["op": save ? "native.sync" : "native.list"], as: Sync.self).workspaces
    }

    func agents() throws -> Agents {
        try api(["op": "agent.status"], as: Agents.self)
    }

    func backup(to folder: URL) throws {
        _ = try api(["op": "recovery.backup", "destination": folder.path], as: Envelope.self)
    }

    // A backup may be all that remains. Use an empty service host outside the backup.
    func recover(from backup: URL) async throws {
        try requireSeparate(store, from: backup)
        let scratch = try localDirectory(FileManager.default.temporaryDirectory)
            .appending(path: UUID().uuidString)
        let host = Project(store: scratch, executable: executable)
        try await host.create()
        defer { try? FileManager.default.removeItem(at: scratch) }
        try await host.restoreBackup(backup, to: store)
    }

    private func restoreBackup(_ backup: URL, to folder: URL) throws {
        _ = try api(["op": "recovery.restore", "backup": backup.path, "destination": folder.path], as: Envelope.self)
    }

    func createSample() throws {
        let resource = executable.deletingLastPathComponent().deletingLastPathComponent()
            .appending(path: "Resources/etra.json")
        let data = try Data(contentsOf: resource)
        let scratch = try localDirectory(FileManager.default.temporaryDirectory)
            .appending(path: UUID().uuidString)
        try FileManager.default.createDirectory(at: scratch, withIntermediateDirectories: false)
        defer { try? FileManager.default.removeItem(at: scratch) }
        let file = scratch.appending(path: "etra.json")
        try data.write(to: file)
        try create()
        struct Saved: Decodable { let checkpoint: String }
        func save(_ arguments: [String]) throws -> String {
            try run(["open", store.path] + arguments + ["--request-id", UUID().uuidString], as: Saved.self).checkpoint
        }
        let first = try save(["capture", "Standard sensor", scratch.path])
        let name = "Higher draw"
        let branch = try save(["branch", name, first])
        let document = try JSONSerialization.jsonObject(with: data, options: .mutableContainers)
        guard let load = ((document as? NSDictionary)?["quantities"] as? NSDictionary)?["load"] as? NSMutableDictionary else {
            throw OwnerError("The bundled sample is incomplete.")
        }
        load["value"] = "1700"
        try JSONSerialization.data(withJSONObject: document, options: [.prettyPrinted, .sortedKeys]).write(to: file)
        _ = try save(["capture", name, scratch.path, "--expected", branch])
        let drafts = try status().drafts
        guard let baseline = drafts.first, let candidate = drafts.last else {
            throw OwnerError("The sample could not be saved.")
        }
        let actions: [Action] = [
            .goal("Can three sensors share a 5 W supply?"),
            .select(baseline), .check(baseline, "source-review"),
            .observe("The alternative draws an estimated 1,700 mW per sensor. Include controller losses in the budget.", candidate)
        ]
        for action in actions {
            try decide(action, reason: "Sample project. These inputs are fictional.", on: status())
        }
    }
}

// Foundation maps /private/var back to /var. The service refuses symlink prefixes.
func localDirectory(_ url: URL) throws -> URL {
    guard let path = realpath(url.path, nil) else { throw POSIXError(.ENOENT) }
    defer { free(path) }
    return URL(fileURLWithPath: String(cString: path), isDirectory: true)
}

// A store or managed copy must never be created inside its input, even before adoption.
func requireSeparate(_ destination: URL, from source: URL) throws {
    var relationship: FileManager.URLRelationship = .other
    try FileManager.default.getRelationship(&relationship, ofDirectoryAt: source.resolvingSymlinksInPath(),
                                            toItemAt: destination.deletingLastPathComponent().resolvingSymlinksInPath())
    guard relationship == .other else {
        throw OwnerError("Choose a location outside the source folder.")
    }
}
