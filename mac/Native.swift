import SwiftUI

struct NativeReview: View {
    let project: Project
    let draft: Draft
    let previous: Draft?

    private enum Section: String, CaseIterable {
        case summary = "Summary", records = "Records", links = "Dependencies", impact = "Impact", gaps = "Gaps"
    }
    @State private var section = Section.summary
    @State private var summary: Brief?
    @State private var report: InspectionReport?
    @State private var error: String?
    @State private var query = ""
    @State private var submitted = ""
    @State private var retry = 0
    @State private var initialRecord: String?

    var body: some View {
        Card {
            HStack {
                Title("Saved engineering work", "point.3.connected.trianglepath.dotted")
                Spacer()
                Text("Partial inspection").font(.callout).foregroundStyle(.secondary)
            }
            Picker("View", selection: $section) {
                ForEach(Section.allCases, id: \.self) { Text($0.rawValue).tag($0) }
            }.pickerStyle(.segmented).labelsHidden()
                .onChange(of: section) { if section != .records { initialRecord = nil } }
            if section == .summary {
                HStack {
                    FilterField(prompt: "Find a topic, record or file in this save", text: $query)
                        .onSubmit(search)
                    Button("Search", action: search).disabled(query.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty)
                    if !submitted.isEmpty {
                        Button("Reset") { query = ""; search() }
                    }
                }
            }
            if let error {
                Notice("Could not read this save. Check the project folder or select another save. \(error)", problem: true)
                Button("Try Again") { retry += 1 }
            } else if section == .summary {
                if let summary {
                    Summary(brief: summary, query: submitted) { path in
                        initialRecord = path
                        section = .records
                    }
                } else {
                    ProgressView("Checking retained files and preparing the summary…").controlSize(.small)
                }
            } else if let report {
                if report.interrupted { Notice("Capture stopped early. Check the working copy for unsaved changes.", problem: true) }
                switch section {
                case .summary: EmptyView()
                case .records: RecordBrowser(report: report, trail: initialRecord.map { [$0] } ?? [])
                case .links: Relations(report: report, impact: nil)
                case .impact:
                    if previous == nil {
                        Text("Choose a save under Compare from to trace changes and affected files.").foregroundStyle(.secondary)
                    } else if let summary {
                        Relations(report: report, impact: report.combinedImpact(summary))
                    } else { ProgressView("Tracing earlier revisions…").controlSize(.small) }
                case .gaps:
                    FileNotices(gaps: report.gaps, excluded: report.provenance?.excluded ?? [],
                                missing: report.missing, unknown: report.unknown)
                    if let omitted = report.provenance?.omitted, !omitted.isEmpty {
                        DisclosureGroup("Omitted on import (\(omitted.count))") {
                            PagedRows(items: omitted) { Text($0).textSelection(.enabled) }
                        }
                    }
                    Text("Inspection covers known formats and links only. Check the original selection before relying on these files.")
                        .foregroundStyle(.secondary)
                }
            } else { ProgressView("Reading records and dependencies…").controlSize(.small) }
        }
        .task(id: "\(section)/\(retry)") {
            error = nil
            do {
                if summary == nil && (section == .summary || section == .impact) {
                    let value = try await project.brief(draft, previous: previous, query: submitted)
                    guard !Task.isCancelled else { return }
                    summary = value
                }
                if section != .summary && report == nil {
                    let value = try await project.inspect(draft, previous: previous)
                    if !Task.isCancelled { report = value }
                }
            } catch {
                if !Task.isCancelled { self.error = error.localizedDescription }
            }
        }
    }

    private func search() {
        let term = query.trimmingCharacters(in: .whitespacesAndNewlines)
        guard term != submitted else { return }
        submitted = term
        summary = nil
        retry += 1
    }
}

private struct Summary: View {
    let brief: Brief
    let query: String
    let browse: (String?) -> Void

    var body: some View {
        let counts = brief.counts
        HStack {
            count("Files", counts.files)
            count("Revisions", counts.pins)
            count("Current", counts.current)
            count("Input links", counts.inputReferences)
            count("Missing", counts.missing)
            count("Conflicts", counts.conflicts)
        }
        if brief.interrupted { Notice("Capture stopped early. Check the working copy before relying on this save.", problem: true) }
        if !query.isEmpty {
            if brief.matches.isEmpty {
                Text("No specific matches for “\(query)”. Try a part name, a path or a shorter phrase. The project summary follows.")
            } else { group("Matches for “\(query)”", brief.matches, key: "matches", expanded: true) }
        }
        if counts.pins == 0 {
            Text("No imported revisions found. Search retained text or inspect file dependencies.")
                .foregroundStyle(.secondary)
        } else {
            Text("Imported records describe earlier work. They grant no approval. Browse Records to inspect every retained revision.")
                .foregroundStyle(.secondary)
        }
        if !brief.omitted.isEmpty {
            Text("Some groups show only the top matches. Narrow the search or browse Records.")
                .foregroundStyle(.secondary)
        }
        if let changes = brief.changes {
            group("Changed files", changes.files)
            group("Affected work", changes.affected)
            group("Configurations outside the known impact", changes.unaffectedConfigurations)
        }
        group("Conflicts", brief.conflicts, key: "conflicts")
        group("Open issues", brief.issues, key: "issues", expanded: query.isEmpty && brief.issues.count <= 4)
        group("Requirements and preferences", brief.constraints, key: "constraints")
        group("Recorded design decisions", brief.decisions, key: "decisions")
        group("Configurations", brief.configurations, key: "configurations")
        group("Work outside current configurations", brief.standalone, key: "standalone")
        group("Assumptions", brief.assumptions, key: "assumptions")
        DisclosureGroup("Read the service summary") {
            Text(verbatim: brief.brief).textSelection(.enabled).fixedSize(horizontal: false, vertical: true)
                .frame(maxWidth: .infinity, alignment: .leading).padding(8)
        }
        if counts.pins > 0 { Button("Browse All Revisions") { browse(nil) } }
    }

    private func count(_ title: String, _ value: Int) -> some View {
        VStack(alignment: .leading, spacing: 3) {
            Text(value.formatted()).font(.title2.weight(.semibold)).monospacedDigit()
            Text(title).font(.callout).foregroundStyle(.secondary)
        }.frame(maxWidth: .infinity, alignment: .leading)
    }

    @ViewBuilder private func group(_ label: String, _ items: [Brief.Item], key: String = "", expanded: Bool = false) -> some View {
        if !items.isEmpty {
            let omitted = brief.omitted[key] ?? 0
            let count = omitted > 0 ? "\(items.count) of \((items.count + omitted).formatted())" : items.count.formatted()
            SummaryRows(label: "\(label) (\(count))", items: items, browse: browse, expanded: expanded)
        }
    }
}

private struct SummaryRows: View {
    let label: String
    let items: [Brief.Item]
    let browse: (String?) -> Void
    @State var expanded: Bool

    var body: some View {
        DisclosureGroup(isExpanded: $expanded) {
            PagedRows(items: items) { item in
                VStack(alignment: .leading, spacing: 4) {
                    HStack {
                        Text(item.title ?? item.pin ?? item.kind ?? item.path ?? "Record").font(.headline)
                        Spacer()
                        if let path = item.path, item.pin != nil && item.present != false {
                            Button("Inspect") { browse(path) }.buttonStyle(.link)
                        }
                    }
                    if let choice = item.choice { Text("Choice · \(choice)") }
                    if let detail = item.text ?? item.excerpt ?? item.criterion ?? item.reason { Text(detail) }
                    if let target = item.target { Text("Target · \(target)") }
                    if let revises = item.revises { Text("Revises \(revises)") }
                    if let from = item.from { Text("From \(from)") }
                    references("Inputs", item.inputs)
                    references("Used by", item.consumers)
                    if item.present == false { Text("Absent from this save").foregroundStyle(.orange) }
                    else if item.current == false { Text("Earlier revision").foregroundStyle(.secondary) }
                    Text([item.pin, item.kind, item.state, item.path].compactMap { $0 }.joined(separator: " · ")
                         + (item.line.map { " · Line \($0)" } ?? ""))
                        .font(.callout).foregroundStyle(.secondary)
                }.textSelection(.enabled).frame(maxWidth: .infinity, alignment: .leading)
            }
        } label: { Text(label).fontWeight(.medium) }
    }

    @ViewBuilder private func references(_ title: String, _ values: [String]?) -> some View {
        if let values, !values.isEmpty {
            let more = values.count > 5 ? " and \(values.count - 5) more" : ""
            Text("\(title) · \(values.prefix(5).joined(separator: ", "))\(more)")
        }
    }
}

struct RecordBrowser: View {
    let report: InspectionReport
    @State var group = TraceRecord.Group.all
    @State private var query = ""
    @State private var results: [TraceRecord] = []
    @State var trail: [String] = []

    var body: some View {
        if let path = trail.last {
            HStack {
                Button("Back", systemImage: "chevron.left") { trail.removeLast() }
                Button("All Results") { trail.removeAll() }
                Spacer()
                Text("Imported history").foregroundStyle(.secondary)
            }
            if let record = report.records.first(where: { $0.path == path }) {
                Text(record.title).font(.title3.bold()).textSelection(.enabled)
                Text([record.pin, record.kind, record.state].filter { !$0.isEmpty }.joined(separator: " · "))
                    .foregroundStyle(.secondary)
                ForEach(record.fields.keys.sorted().filter { !["title", "kind", "id"].contains($0) }, id: \.self) { key in
                    VStack(alignment: .leading, spacing: 3) {
                        Text(key.replacingOccurrences(of: "_", with: " ").capitalized).font(.headline)
                        Text(record.fields[key] ?? "").textSelection(.enabled)
                    }
                }
            }
            Text(path).font(.callout.monospaced()).foregroundStyle(.secondary).textSelection(.enabled)
            links("Inputs", report.dependencies.filter { $0.to == path }, incoming: true)
            links("Used by", report.dependencies.filter { $0.from == path }, incoming: false)
        } else {
            HStack {
                FilterField(prompt: "Filter titles, fields, revisions or paths", text: $query)
                Picker("Category", selection: $group) {
                    ForEach(TraceRecord.Group.allCases, id: \.self) { Text($0.rawValue).tag($0) }
                }.labelsHidden().fixedSize()
            }.task(id: "\(group)/\(query)") {
                if !query.isEmpty {
                    do { try await Task.sleep(for: .milliseconds(150)) } catch { return }
                }
                let filtered = await matching(report, query, group)
                if !Task.isCancelled { results = filtered }
            }
            Text("Imported history · Matches across all revisions · \(results.count). Earlier questions and decisions may have changed.")
                .font(.callout).foregroundStyle(.secondary)
            if results.isEmpty {
                Text("No matching records. Clear the filter or choose All records. Check the import selection if records are missing.")
            }
            PagedRows(items: results) { record in
                Button { trail.append(record.path) } label: {
                    HStack {
                        VStack(alignment: .leading, spacing: 4) {
                            Text(record.title).font(.headline).lineLimit(2)
                            if let cost = record.fields["unit_cost"] {
                                Text("Unit cost · \(record.fields["currency"] ?? "") \(cost)")
                            }
                            if let text = record.fields["open"] ?? record.fields["criterion"] ?? record.fields["reason"] {
                                Text(text).lineLimit(2)
                            }
                            Text([record.pin, record.kind, record.state].filter { !$0.isEmpty }.joined(separator: " · "))
                                .foregroundStyle(.secondary).font(.callout)
                        }
                        Spacer()
                        Image(systemName: "chevron.right").foregroundStyle(.secondary)
                    }.contentShape(Rectangle())
                }.buttonStyle(.plain)
            }.id("\(group)/\(query)")
        }
    }

    private nonisolated func matching(_ report: InspectionReport, _ query: String,
                                     _ group: TraceRecord.Group) async -> [TraceRecord] {
        report.records(matching: query, in: group)
    }

    @ViewBuilder private func links(_ title: String, _ links: [InspectionReport.Dependency], incoming: Bool) -> some View {
        DisclosureGroup("\(title) (\(links.count))") {
            PagedRows(items: links) { link in
                let other = incoming ? link.from : link.to
                HStack {
                    let record = report.records.first { $0.path == other }
                    Button(record.map { "\($0.title) · \($0.pin)" } ?? other) { trail.append(other) }
                        .buttonStyle(.link).help(other)
                    Spacer()
                    Text(link.basis).foregroundStyle(.secondary)
                }
            }
        }
    }
}

private struct Relations: View {
    let report: InspectionReport
    let impact: [InspectionReport.Impact]?
    @State private var query = ""

    var body: some View {
        FilterField(prompt: "Filter paths or link types", text: $query)
        if let impact {
            Text("Changes can reach other work through links in either save. Review the affected files before relying on a check.")
                .foregroundStyle(.secondary)
            if !report.interfaceChanges.isEmpty {
                DisclosureGroup("Interface changes (\(report.interfaceChanges.count))") {
                    PagedRows(items: report.interfaceChanges) { item in
                        Text("\(item.kind) · \(item.path)").textSelection(.enabled)
                    }
                }
            }
            let changes = impact.filter { matches($0.from, $0.path, $0.reason) }
            if changes.isEmpty { Text("No matching changes. Check the filter and the two selected saves.") }
            PagedRows(items: changes) { row in
                relation(row.from, row.path, row.reason)
            }.id(query)
        } else {
            Text("Each arrow points from an input to a file that may use it. A link can be historical or provisional.")
                .foregroundStyle(.secondary)
            let links = report.dependencies.filter { matches($0.from, $0.to, $0.basis) }
            if links.isEmpty { Text("No matching links. Check the filter or inspect missing references under Gaps.") }
            PagedRows(items: links) { row in
                relation(row.from, row.to, [row.basis, row.confidence].compactMap { $0 }.joined(separator: " · "))
            }.id(query)
        }
    }

    private func matches(_ from: String?, _ to: String, _ detail: String) -> Bool {
        query.isEmpty || [from, to, detail].contains { $0?.localizedCaseInsensitiveContains(query) == true }
    }

    private func relation(_ from: String?, _ to: String, _ detail: String) -> some View {
        VStack(alignment: .leading, spacing: 5) {
            if let from { Text(from).foregroundStyle(.secondary) }
            Label(to, systemImage: from == nil ? "doc" : "arrow.turn.down.right").fontWeight(.medium)
            Text(detail).font(.callout).foregroundStyle(.secondary)
        }.textSelection(.enabled)
    }
}
