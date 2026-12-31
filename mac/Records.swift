import SwiftUI

struct Evidence: View {
    @Environment(Session.self) private var session
    let context: Context
    private var status: Status { context.status }

    var body: some View {
        Card {
            HStack {
                Title("Open observations", "square.and.pencil")
                Spacer()
                Button("Report Observation…") { session.panel = .decide(.observe("", nil)) }
                    .buttonStyle(.borderedProminent)
            }
            if status.concerns.isEmpty { Text("None open. Resolved reports remain in History.").foregroundStyle(.secondary) }
            ForEach(status.concerns) { item in
                Divider()
                HStack {
                    Text(item.checkpoint == nil ? "Whole project" : status.label(item.checkpoint)).font(.headline)
                    Spacer()
                    Button("Resolve…") { session.panel = .decide(.resolve(item, "")) }
                }
                Text(item.text).textSelection(.enabled)
                Text(item.reason).foregroundStyle(.secondary)
            }
        }
        Card {
            HStack {
                Title("File checks", "checkmark.seal")
                Spacer()
                if !status.drafts.isEmpty {
                    Button("Run Check…") {
                        session.perform { try await session.prepareCheck() }
                    }
                }
                if !status.checks.isEmpty {
                    Button("Verify Saved Files") {
                        session.perform { try await session.load(context.project, verify: true) }
                    }
                }
            }
            Text("Verify saved files to check past receipts against retained bytes. These checks cover file integrity or test restores only.")
                .foregroundStyle(.secondary)
            rows(status.checks, checks: true)
        }
        Card {
            Title("Local releases", "shippingbox")
            rows(status.releases, checks: false)
        }
        if !status.drafts.isEmpty { Measurements(context: context).id(context.updated) }
    }

    @ViewBuilder private func rows(_ items: [Receipt], checks: Bool) -> some View {
        if items.isEmpty { Text("None recorded").foregroundStyle(.secondary) }
        ForEach(items.reversed()) { item in
            Divider()
            HStack {
                VStack(alignment: .leading, spacing: 5) {
                    Text(status.label(item.checkpoint)).font(.headline)
                    Text(item.label).foregroundStyle(.secondary)
                }
                Spacer()
                Text(item.standing).foregroundStyle(item.current ? Color.brand : .secondary)
                if checks && item.current {
                    Button("Record Local Release…") { session.panel = .decide(.release(item)) }
                }
            }
            ForEach(item.invalidatedBy, id: \.self) { id in
                if let detail = status.decisions.first(where: { $0.id == id })?.text {
                    Notice("Challenged by a later report. \(detail)", problem: true)
                }
            }
        }
    }
}

struct History: View {
    @Environment(Session.self) private var session
    let context: Context
    private var status: Status { context.status }

    var body: some View {
        Card {
            HStack {
                Title("Decisions and observations", "clock.arrow.circlepath")
                Spacer()
                Button("Undo Decision…") { session.panel = .decide(.undo) }
                    .disabled(status.undoable == nil)
            }
            if status.decisions.isEmpty { Text("None recorded").foregroundStyle(.secondary) }
            LazyVStack(alignment: .leading, spacing: 11) {
                ForEach(status.decisions.reversed()) { decision in
                    Divider()
                    HStack {
                        Text(decision.summary(in: status)).font(.headline)
                        Spacer()
                        Text(Date(timeIntervalSince1970: Double(decision.recordedAt)).formatted())
                            .foregroundStyle(.secondary)
                    }
                    if let text = decision.text, !text.isEmpty { Text(text).textSelection(.enabled) }
                    if let original = status.decisions.first(where: { $0.id == decision.target || $0.id == decision.observation }) {
                        Text("Earlier entry · \(original.text ?? original.summary(in: status))")
                    }
                    Text(decision.reason).foregroundStyle(.secondary).textSelection(.enabled)
                    if let draft = status.draft(decision.checkpoint) {
                        Button("Inspect \(draft.label)") { session.inspect(draft) }.buttonStyle(.link)
                    }
                }
            }
        }
        Card {
            Title("Saved files", "folder")
            if status.drafts.isEmpty { Text("None recorded").foregroundStyle(.secondary) }
            LazyVStack(spacing: 10) {
                ForEach(status.drafts.reversed()) { draft in
                    HStack {
                        Button(draft.label) { session.inspect(draft) }.buttonStyle(.link)
                        Spacer()
                        if let parent = status.draft(draft.parent) {
                            Text("From \(parent.label)").foregroundStyle(.secondary)
                        }
                        Button("Restore…") { session.panel = .folder(.restore(draft)) }
                    }
                }
            }
        }
    }
}

struct AgentActivity: View {
    @Environment(Session.self) private var session
    let context: Context
    @State private var agents: Agents?
    @State private var error: String?
    var body: some View {
        VStack(alignment: .leading, spacing: 16) {
            if let error { Notice(error, problem: true) }
            else if let agents {
                Card {
                    HStack {
                        Title("Agent activity", "person.2")
                        Spacer()
                        Button(context.status.paused ? "Resume…" : "Pause Work…") {
                            session.panel = .decide(.pause(!context.status.paused))
                        }
                    }
                    Text("Protection · \(agents.protection.capitalized)").font(.headline)
                    Text("Anyone who can access the store and service can act as the owner. Revoking a grant does not confirm that a process stopped.")
                        .foregroundStyle(.secondary)
                    if agents.delegations.isEmpty {
                        Text("No delegations recorded. Owner decisions work without an agent.")
                    }
                }
                items("Delegations", agents.delegations)
                items("Assignments", agents.assignments)
                items("Attempts", agents.attempts)
                if !agents.effects.isEmpty {
                    Card {
                        Title("External actions", "arrow.up.right.square")
                        ForEach(agents.effects.indices.reversed(), id: \.self) { i in
                            let effect = agents.effects[i]
                            LabeledContent("\(effect.operation) · \(effect.destination)", value: effect.state)
                            Text("Maximum \(effect.maximum) · Held \(effect.held) · Actual \(effect.actual.map(String.init) ?? "unknown")")
                                .foregroundStyle(.secondary)
                        }
                    }
                }
                if !agents.results.isEmpty {
                    Card {
                        Title("Submitted results", "tray")
                        ForEach(agents.results.indices.reversed(), id: \.self) { i in
                            let result = agents.results[i]
                            Divider()
                            Text(result.question).font(.headline)
                            Text("\(result.outcome) · \(result.standing)").foregroundStyle(.secondary)
                            Text(result.summary).textSelection(.enabled)
                            if let next = result.nextCheck { Text("Next check · \(next)") }
                            if !result.files.isEmpty { Text("Proposed files · \(result.files.joined(separator: ", "))") }
                        }
                    }
                }
            } else { ProgressView("Reading agent records…") }
        }
        .task(id: context.updated) {
            error = nil
            do { agents = try await context.project.agents() }
            catch { self.error = error.localizedDescription }
        }
    }

    @ViewBuilder private func items(_ label: String, _ records: [Agents.Item]) -> some View {
        if !records.isEmpty {
            Card {
                Text(label).font(.headline)
                ForEach(records.reversed()) { item in
                    Divider()
                    let title = item.body?.purpose ?? item.body?.question ?? item.provider ?? "Action"
                    LabeledContent(title, value: item.state.capitalized)
                    if let reason = item.reason { Text(reason).foregroundStyle(.secondary) }
                    if let body = item.body {
                        Text([body.mode, body.deliverable, body.stopRule, body.approach, body.nextCheck]
                            .compactMap { $0 }.joined(separator: " · "))
                    }
                    if let process = item.process {
                        Text("Process · \(process)   Model · \(item.reportedModel ?? item.requestedModel ?? "Unknown") (\(item.modelStatus ?? "unknown"))")
                    }
                }
            }
        }
    }
}

private struct Measurements: View {
    let context: Context
    @State private var selected: String?
    @State private var claims: [String]?
    @State private var error: String?

    var body: some View {
        let status = context.status
        let draft = status.draft(selected) ?? status.selected ?? status.heads.first
        Card {
            HStack {
                Title("Recorded trials", "waveform.path.ecg")
                Spacer()
                Picker("Files", selection: $selected) {
                    ForEach(status.drafts.reversed()) { item in
                        Text(item.label).tag(Optional(item.id))
                    }
                }.labelsHidden().onAppear { selected = draft?.id }
            }
            if let error { Notice(error, problem: true) }
            else if let draft, let claims {
                if claims.isEmpty {
                    Text("No trial methods in this save.").foregroundStyle(.secondary)
                }
                ForEach(claims, id: \.self) { name in
                    Trial(context: context, draft: draft, name: name).id("\(draft.id)/\(name)")
                }
            } else { ProgressView().controlSize(.small) }
        }
        .task(id: draft?.id) {
            claims = nil
            error = nil
            guard let draft else { return }
            do {
                let found = try await context.project.claims(draft)
                if !Task.isCancelled { claims = found }
            } catch { if !Task.isCancelled { self.error = error.localizedDescription } }
        }
    }
}

private struct Trial: View {
    let context: Context
    let draft: Draft
    let name: String
    @State private var report: Assessment?
    @State private var error: String?
    @State private var expanded = false

    var body: some View {
        DisclosureGroup(name, isExpanded: $expanded) {
            if let error { Notice(error, problem: true) }
            else if let report {
                let summary = report.baseline.observations
                VStack(alignment: .leading, spacing: 10) {
                    Text(report.source).textSelection(.enabled)
                    LabeledContent("Criterion", value: summary.criterion.capitalized)
                    LabeledContent("Reliance", value: report.reliance.capitalized)
                    if summary.conflict { Notice("The recorded trials disagree.", problem: true) }
                    ForEach(summary.runs.indices, id: \.self) { i in
                        let run = summary.runs[i]
                        Divider()
                        Text("\(run.trial) · \(run.mode)").font(.headline)
                        Text("Applicability · \(run.applicability)    Prediction · \(run.agreement)    Limit · \(run.criterion)")
                        if !run.gaps.isEmpty { Notice(run.gaps.joined(separator: ", "), problem: true) }
                        if report.raw.observations.indices.contains(i) {
                            let sample = report.raw.observations[i]
                            Text("\(sample.specimen) · \(sample.at) · \(sample.conditions)").foregroundStyle(.secondary)
                            ForEach(sample.readings.indices, id: \.self) { j in
                                let reading = sample.readings[j]
                                Text("\(reading.signal) at \(reading.point) · \(reading.bounds.map(String.init).joined(separator: " to ")) \(reading.unit)")
                            }
                        }
                    }
                    Text("Qualification gaps · \(report.qualification.reasons.joined(separator: ", "))")
                        .foregroundStyle(.secondary)
                }.frame(maxWidth: .infinity, alignment: .leading).padding(10)
            } else { ProgressView().controlSize(.small) }
        }
        .task(id: expanded) {
            guard expanded else { return }
            do {
                let result = try await context.project.assess(draft, claim: name)
                guard result.revision == context.status.revision else { throw OwnerError("Refresh the project before reviewing these trials.") }
                report = result
            } catch { self.error = error.localizedDescription }
        }
    }
}
