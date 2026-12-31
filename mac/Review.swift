import SwiftUI

struct Review: View {
    @Environment(Session.self) private var session
    let context: Context
    let engineering: Bool
    private var status: Status { context.status }

    var body: some View {
        @Bindable var session = session
        if let candidate = status.draft(session.candidate) {
            let previous = status.draft(session.previous)
            Card {
                HStack {
                    Title(engineering ? "Engineering basis" : "Compare saved proposals", "arrow.triangle.branch")
                    Spacer()
                    if candidate.id == status.intent { Label("Current intent", systemImage: "checkmark.circle.fill").foregroundStyle(Color.brand) }
                }
                HStack {
                    VStack(alignment: .leading) {
                        Text("Compare from").font(.callout).foregroundStyle(.secondary)
                        Picker("Compare from", selection: $session.previous) {
                            Text("No comparison").tag(String?.none)
                            ForEach(status.drafts.reversed().filter { $0 != candidate }) { item in
                                Text(item.label).tag(Optional(item.id))
                            }
                        }.labelsHidden()
                    }
                    Button("Swap", systemImage: "arrow.left.arrow.right") {
                        session.candidate = previous?.id
                        session.previous = candidate.id
                    }.labelStyle(.iconOnly).disabled(previous == nil).padding(.top, 17)
                    VStack(alignment: .leading) {
                        Text("Inspect").font(.callout).foregroundStyle(.secondary)
                        Picker("Inspect", selection: $session.candidate) {
                            ForEach(status.drafts.reversed()) { item in
                                Text(item.label).tag(Optional(item.id))
                            }
                        }.labelsHidden().onChange(of: session.candidate) {
                            if session.candidate == session.previous {
                                session.previous = session.baseline(for: status.draft(session.candidate))?.id
                            }
                        }
                    }
                }
                HStack {
                    if let parent = status.draft(candidate.parent) {
                        Button("From Parent") { session.previous = parent.id }.disabled(parent == previous)
                    }
                    if let intent = status.selected, intent != candidate {
                        Button("From Intent") { session.previous = intent.id }.disabled(intent == previous)
                    }
                    Spacer()
                    Button("Restore Files…") { session.panel = .folder(.restore(candidate)) }
                    Button("Start Alternative…") { session.panel = .folder(.fork(candidate)) }
                }
            }
            Inspection(context: context, draft: candidate, previous: previous, engineering: engineering)
                .id("\(candidate.id)/\(previous?.id ?? "")/\(context.updated.timeIntervalSince1970)")
        } else {
            Card {
                Title("No saves yet", "folder")
                Text("Copy files to create the first proposal. Add an etra.json file to the copy to define engineering checks.")
                Button("Copy Existing Files…") { session.chooseSource(new: false) }
            }
        }
    }
}

private struct Inspection: View {
    @Environment(Session.self) private var session
    let context: Context
    let draft: Draft
    let previous: Draft?
    let engineering: Bool
    @State private var changes: [Change] = []
    @State private var entries: [Entry] = []
    @State private var before: Engineering?
    @State private var report: Engineering?
    @State private var engineeringError: String?
    @State private var error: String?
    @State private var loading = true
    @State private var filter = ""

    var body: some View {
        VStack(alignment: .leading, spacing: 16) {
            if loading { ProgressView("Reading saved files…").controlSize(.small) }
            if let error { Notice(error, problem: true) }
            if !loading && error == nil {
                if !engineering { files }
                if let report {
                    Findings(report: report, prior: before)
                }
                if let engineeringError {
                    Notice("Engineering comparison unavailable. \(engineeringError)", problem: true)
                } else if report == nil {
                    Notice("This save has no etra.json. Its files can be compared, but engineering effects are unknown.")
                }
                if engineering { files }
                Card {
                    Title("Owner decision", "scope")
                    ForEach(context.status.concerns.filter { context.status.applies($0, to: draft) }) { item in
                        Notice(item.text, problem: true)
                    }
                    HStack {
                        Button("Report Observation…") { session.panel = .decide(.observe("", draft)) }
                        Spacer()
                        if draft.id == context.status.intent {
                            Label("Selected for further work", systemImage: "checkmark.circle").foregroundStyle(Color.brand)
                        } else {
                            Button("Choose as Intent…") { session.panel = .decide(.select(draft)) }
                                .buttonStyle(.borderedProminent)
                        }
                    }
                }
            }
        }
        .task {
            defer { loading = false }
            do {
                let service = context.project
                entries = try await service.entries(draft)
                if let previous {
                    changes = try await service.compare(previous, draft, on: context.status).changes
                }
                guard entries.contains(where: { $0.path == "etra.json" }), !Task.isCancelled else { return }
                do {
                    if let previous {
                        before = try await service.engineering(previous, previous: nil, on: context.status)
                    }
                    report = try await service.engineering(draft, previous: previous, on: context.status)
                } catch {
                    engineeringError = error.localizedDescription
                    report = try? await service.engineering(draft, previous: nil, on: context.status)
                }
            } catch { self.error = error.localizedDescription }
        }
    }

    private var files: some View {
        Card {
            if previous != nil {
                Title("File changes (\(changes.count))", "doc.on.doc")
                if changes.isEmpty { Text("Both saves contain the same files.").foregroundStyle(.secondary) }
                ForEach(["added", "modified", "removed"], id: \.self) { kind in
                    let matches = changes.filter { $0.kind == kind }
                    if !matches.isEmpty {
                        DisclosureGroup("\(kind.capitalized) (\(matches.count))") {
                            LazyVStack(alignment: .leading) {
                                ForEach(matches) { change in
                                    DisclosureGroup(change.path) {
                                        if let entry = change.before { details("Before", entry) }
                                        if let entry = change.after { details("After", entry) }
                                    }
                                }
                            }.padding(.leading)
                        }
                    }
                }
            }
            DisclosureGroup("All files and folders in \(draft.label) (\(entries.count))") {
                TextField("Filter paths", text: $filter).textFieldStyle(.roundedBorder)
                LazyVStack(alignment: .leading) {
                    ForEach(entries.filter { filter.isEmpty || $0.path.localizedCaseInsensitiveContains(filter) }) { entry in
                        DisclosureGroup(entry.path) { details(entry.kind.capitalized, entry) }
                    }
                }
                Text("Manifest SHA-256 · \(draft.manifest)").font(.caption.monospaced()).textSelection(.enabled)
            }
            NativeDetails(project: context.project, draft: draft, previous: previous)
        }
    }

    private func details(_ title: String, _ entry: Entry) -> some View {
        VStack(alignment: .leading, spacing: 4) {
            Text(title).font(.headline)
            if let hash = entry.sha256 {
                Text("\(entry.size ?? 0) bytes · Execute mask \(String(entry.execute ?? 0, radix: 8))")
                Text("SHA-256 · \(hash)").font(.caption.monospaced()).textSelection(.enabled)
            } else { Text("Directory") }
        }.frame(maxWidth: .infinity, alignment: .leading).padding(8)
    }
}

private struct Findings: View {
    let report: Engineering
    let prior: Engineering?

    var body: some View {
        Card {
            Title("Engineering results", "function")
            Text("Calculation uses the limits in etra.json. Support also depends on required checks and observations. Neither grants physical approval.")
                .foregroundStyle(.secondary)
            let checks = Set(report.checks.keys).union(prior?.checks.keys.map { $0 } ?? []).sorted()
            if !checks.isEmpty {
                Grid(alignment: .leading, horizontalSpacing: 18, verticalSpacing: 9) {
                    GridRow {
                        Text("Check and mode")
                        Text("Basis or range")
                        Text("Calculation")
                        Text("Support")
                    }.font(.callout.weight(.medium)).foregroundStyle(.secondary)
                    ForEach(checks, id: \.self) { name in
                        let check = report.checks[name]
                        let old = prior?.checks[name]
                        Divider()
                        GridRow {
                            Text(name).font(.headline)
                            change(old?.basis, check?.basis).foregroundStyle(.secondary)
                            verdict(old?.criterion, check?.criterion)
                            verdict(old?.support, check?.support, support: true)
                        }
                        let modes = Set(check?.modes.keys.map { $0 } ?? []).union(old?.modes.keys.map { $0 } ?? [])
                        ForEach(modes.sorted(), id: \.self) { mode in
                            let value = check?.modes[mode]
                            let previous = old?.modes[mode]
                            GridRow {
                                VStack(alignment: .leading) {
                                    Text(mode)
                                    if let members = value?.members ?? previous?.members, !members.isEmpty {
                                        Text(members.joined(separator: ", ")).foregroundStyle(.secondary)
                                    }
                                }.padding(.leading, 10)
                                change(previous.map { bounds($0, old?.unit) }, value.map { bounds($0, check?.unit) })
                                    .monospacedDigit()
                                verdict(previous?.criterion, value?.criterion)
                                verdict(previous?.support, value?.support, support: true)
                            }
                        }
                    }
                }.frame(maxWidth: .infinity, alignment: .leading)
            }
            if !report.impact.isEmpty {
                Divider()
                Text("Affected results").font(.headline)
                let groups = Dictionary(grouping: report.impact, by: { $0.path.first ?? "Input" })
                ForEach(groups.keys.sorted(), id: \.self) { input in
                    if let effects = groups[input] {
                        DisclosureGroup("\(input) · \(effects.first?.change ?? "") (\(effects.count))") {
                            ForEach(effects.indices, id: \.self) { i in
                                Text(effects[i].path.joined(separator: " → ")).frame(maxWidth: .infinity, alignment: .leading)
                            }
                        }
                    }
                }
            }
            if !report.findings.isEmpty {
                Divider()
                Title("Findings (\(report.findings.count))", "exclamationmark.triangle")
                ForEach(report.findings.indices, id: \.self) { i in
                    let finding = report.findings[i]
                    VStack(alignment: .leading, spacing: 4) {
                        Text("\(finding.severity.capitalized) · \(finding.title)").font(.headline)
                        if let reason = finding.reason { Text(reason).foregroundStyle(.secondary) }
                    }
                }
            }
            if let next = report.investigation { Notice(next) }
        }
    }

    private func change(_ old: String?, _ new: String?, color: Color = .primary) -> some View {
        HStack(spacing: 5) {
            if let old, old != new {
                Text(old).foregroundStyle(.secondary)
                Image(systemName: "arrow.right").font(.caption).foregroundStyle(.secondary)
            }
            Text(new ?? (old == nil ? "Unknown" : "Removed")).foregroundStyle(color)
        }
    }

    private func verdict(_ old: String?, _ new: String?, support: Bool = false) -> some View {
        let color: Color = new == "met" ? (support ? .brand : .primary) : .orange
        return change(old?.capitalized, new?.capitalized, color: color).fontWeight(support ? .semibold : .regular)
    }

    private func bounds(_ value: Engineering.Mode, _ unit: String?) -> String {
        let span = value.min == value.max ? value.min ?? "Unknown" : "\(value.min ?? "?") to \(value.max ?? "?")"
        return "\(span) \(unit ?? "")"
    }
}

private struct NativeDetails: View {
    let project: Project
    let draft: Draft
    let previous: Draft?
    @State private var expanded = false
    @State private var result: InspectionReport?
    @State private var error: String?

    var body: some View {
        DisclosureGroup("Inspect dependencies, interfaces and omissions", isExpanded: $expanded) {
            if let error { Notice(error, problem: true) }
            else if let result {
                VStack(alignment: .leading, spacing: 10) {
                    Text("Partial inspection of retained files. A missing link can hide other affected results.")
                        .foregroundStyle(.secondary)
                    if result.interrupted { Notice("Capture was interrupted.", problem: true) }
                    FileNotices(gaps: result.gaps, excluded: result.provenance?.excluded ?? [],
                                missing: result.missing, unknown: result.unknown)
                    if let omitted = result.provenance?.omitted, !omitted.isEmpty {
                        DisclosureGroup("Omitted on import (\(omitted.count))") {
                            ForEach(omitted, id: \.self) { Text($0) }
                        }
                    }
                    ForEach(result.interfaceChanges.indices, id: \.self) { i in
                        let item = result.interfaceChanges[i]
                        Text("Interface · \(item.kind) · \(item.path)")
                    }
                    ForEach(result.impact.indices, id: \.self) { i in
                        let change = result.impact[i]
                        Text("\(change.from.map { $0 + " → " } ?? "")\(change.path) · \(change.reason)")
                    }
                }.frame(maxWidth: .infinity, alignment: .leading).padding(10)
            } else { ProgressView("Inspecting saved inputs…") }
        }
        .task(id: expanded) {
            guard expanded && result == nil else { return }
            error = nil
            do { result = try await project.inspect(draft, previous: previous) }
            catch { self.error = error.localizedDescription }
        }
    }
}
