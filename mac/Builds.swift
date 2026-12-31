import SwiftUI

struct Builds: View {
    @Environment(Session.self) private var session
    let context: Context
    @State private var batches: [Batch]?
    @State private var selected: String?
    @State private var error: String?
    @State private var reload = 0

    var body: some View {
        VStack(alignment: .leading, spacing: 16) {
            Card {
                HStack {
                    Title("Recorded builds", "wrench.and.screwdriver")
                    Spacer()
                    Button("Reload", systemImage: "arrow.clockwise") { reload += 1 }
                }
                if let error { Notice("Check the project folder and reload. \(error)", problem: true) }
                else if let batches {
                    if batches.isEmpty {
                        Text("No batches recorded. A build needs a saved plan and serial numbers. For imported build records, open Bill and stock.")
                        Button("View Bill and Stock") { session.page = .bill }
                    } else {
                        Picker("Batch", selection: $selected) {
                            ForEach(batches) { batch in
                                Text("\(batch.batch) · \(context.status.label(batch.checkpoint))").tag(Optional(batch.batch))
                            }
                        }
                        Text("Each batch keeps its original plan. Evidence applicability is separate from the test result and grants no physical approval.")
                            .foregroundStyle(.secondary)
                    }
                } else { ProgressView("Looking for batches…").controlSize(.small) }
            }
            if let batch = batches?.first(where: { $0.id == selected }) {
                BatchReview(context: context, batch: batch)
                    .id("\(batch.id)/\(batch.version)/\(reload)/\(context.updated.timeIntervalSince1970)")
            }
        }
        .task(id: "\(reload)/\(context.updated.timeIntervalSince1970)") {
            error = nil
            batches = nil
            do {
                let latest = try await context.project.batches()
                guard !Task.isCancelled else { return }
                if !latest.contains(where: { $0.id == selected }) { selected = latest.last?.id }
                batches = latest
            } catch { if !Task.isCancelled { self.error = error.localizedDescription } }
        }
    }
}

private struct BatchReview: View {
    @Environment(Session.self) private var session
    let context: Context
    let batch: Batch
    @State private var version: Int?
    @State private var build: Build?
    @State private var error: String?
    @State private var filter = ""

    var body: some View {
        Card {
            HStack {
                Picker("Record", selection: $version) {
                    Text("Latest · \(batch.version)").tag(Int?.none)
                    ForEach((0..<batch.version).reversed(), id: \.self) { i in
                        Text(i == 0 ? "Initial plan" : "Version \(i)").tag(Optional(i))
                    }
                }.fixedSize()
                Spacer()
                if let draft = context.status.draft(batch.checkpoint) {
                    Button("Inspect \(draft.label)") { session.inspect(draft, page: .engineering) }
                }
            }
            if let error { Notice("Reload the batch to check its plan and records. \(error)", problem: true) }
            else if let build {
                let serials = build.units.keys.sorted().filter { filter.isEmpty || $0.localizedCaseInsensitiveContains(filter) }
                FilterField(prompt: "Filter by serial number", text: $filter)
                if serials.isEmpty { Text("No matching serial number. Clear the filter or choose another batch.") }
                PagedRows(items: serials) { serial in
                    if let unit = build.units[serial] {
                        UnitReview(serial: serial, unit: unit)
                    }
                }.id("\(build.version)/\(filter)")
            } else { ProgressView("Checking the pinned plan and trial records…").controlSize(.small) }
        }
        .task(id: version) {
            build = nil
            error = nil
            do {
                let value = try await context.project.build(batch.id, version: version ?? batch.version)
                if !Task.isCancelled { build = value }
            } catch { if !Task.isCancelled { self.error = error.localizedDescription } }
        }
    }
}

private struct UnitReview: View {
    let serial: String
    let unit: Build.Unit
    @State private var query = ""

    var body: some View {
        let exceptions = unit.positions.filter { $0.value.state != "matched" }
        DisclosureGroup {
            VStack(alignment: .leading, spacing: 10) {
                if unit.evidence.isEmpty {
                    Text("No linked trial for this unit. Verification remains unresolved.").foregroundStyle(.secondary)
                }
                ForEach(unit.evidence.keys.sorted(), id: \.self) { id in
                    if let trial = unit.evidence[id] {
                        VStack(alignment: .leading, spacing: 3) {
                            Text("\(id) · \(trial.check)").font(.headline)
                            Text("At the checkpoint · \(trial.checkpointApplicability)     For this build · \(trial.applicability)")
                            if let at = trial.capturedAt { Text("Captured \(at)") }
                            details("Positions to review", trial.positions)
                            details("Recorded after the trial", trial.afterTrial)
                            details("Missing subjects", trial.missingSubjects)
                        }
                    }
                }
                ForEach(unit.affectedChecks.keys.sorted(), id: \.self) { check in
                    details("Review \(check)", unit.affectedChecks[check] ?? [])
                }
                FilterField(prompt: "Find a position, item, state or lot", text: $query)
                let keys = unit.positions.keys.sorted().filter { key in
                    guard !query.isEmpty, let row = unit.positions[key] else { return true }
                    return [key, row.planned, row.actual, row.description, row.state, row.lot].contains {
                        $0?.localizedCaseInsensitiveContains(query) == true
                    }
                }
                if keys.isEmpty { Text("No matching positions. Clear the filter to see all positions.") }
                PagedRows(items: keys) { key in
                    if let position = unit.positions[key] {
                        VStack(alignment: .leading, spacing: 4) {
                            Text("\(key) · \(position.state.capitalized)").font(.headline)
                                .foregroundStyle(position.state == "matched" ? Color.primary : .orange)
                            Text("Planned · \(position.planned)")
                            if let part = position.actual ?? position.description {
                                Text("Observed · \(part) · Lot \(position.lot ?? "unknown")")
                            }
                            if let at = position.at, let source = position.source { Text("\(at) · \(source)").foregroundStyle(.secondary) }
                        }.frame(maxWidth: .infinity, alignment: .leading)
                    }
                }.id(query)
            }.textSelection(.enabled).padding(10)
        } label: {
            HStack {
                VStack(alignment: .leading, spacing: 4) {
                    Text("\(serial) · \(unit.root)").font(.headline)
                    Text("\(unit.positions.count) positions · \(exceptions.count) different or unconfirmed").foregroundStyle(.secondary)
                }
                Spacer()
                Text("Evidence · \(unit.applicability)").foregroundStyle(unit.applicability == "unchanged" ? Color.brand : .orange)
            }
        }
    }

    @ViewBuilder private func details(_ title: String, _ values: [String]) -> some View {
        if !values.isEmpty { Text("\(title) · \(values.joined(separator: ", "))") }
    }
}
