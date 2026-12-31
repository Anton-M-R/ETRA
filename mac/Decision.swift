import SwiftUI

struct Overview: View {
    @Environment(Session.self) private var session
    let context: Context
    private var status: Status { context.status }

    var body: some View {
        VStack(alignment: .leading, spacing: 10) {
            HStack {
                Title("Current goal", "scope")
                Spacer()
                Button(status.goal.isEmpty ? "Set Goal…" : "Revise Goal…") {
                    session.panel = .decide(.goal(status.goal))
                }
            }
            Text(status.goal.isEmpty ? "What should this project achieve?" : status.goal)
                .font(.system(size: 26, weight: .semibold)).textSelection(.enabled)
                .fixedSize(horizontal: false, vertical: true)
            Text(next).foregroundStyle(.secondary)
        }.padding(.vertical, 4)
        if let concern = status.concerns.last {
            VStack(alignment: .leading, spacing: 9) {
                HStack {
                    Label("Open observation", systemImage: "exclamationmark.triangle")
                        .font(.headline).foregroundStyle(.orange)
                    Text(concern.checkpoint == nil ? "Whole project" : status.label(concern.checkpoint))
                        .foregroundStyle(.secondary)
                    Spacer()
                    Button("Review All (\(status.concerns.count))") { session.page = .evidence }
                }
                Text(concern.text).textSelection(.enabled)
            }
            .padding(16).background(Color.orange.opacity(0.09), in: .rect(cornerRadius: 12))
        }
        Card {
            HStack {
                Title("Design direction", "arrow.triangle.branch")
                Spacer()
                Button("Add Files…", systemImage: "plus") { session.chooseSource(new: false) }
            }
            if status.drafts.isEmpty {
                Text("No proposals yet. Copy files from a project to save your first proposal.")
                    .foregroundStyle(.secondary)
            }
            if let selected = status.selected { row(selected, chosen: true) }
            else { Text("No intent selected.").foregroundStyle(.secondary) }
            let alternatives = status.heads.filter { $0.id != status.intent }
            ForEach(alternatives.prefix(3)) { draft in
                Divider()
                row(draft, chosen: false)
            }
            if alternatives.count > 3 {
                Button("View All Proposals (\(status.heads.count))") { session.page = .proposals }
            }
        }
        Card {
            HStack {
                Title("Recorded results", "checkmark.seal")
                Spacer()
                Button("View Evidence") { session.page = .evidence }
            }
            result("Last file check", status.checks.last)
            result("Last local release", status.releases.last)
            HStack {
                Text("Observations")
                Spacer()
                Text(status.decisions.contains { $0.op == "observe" } ? "\(status.concerns.count) open" : "None recorded")
                    .foregroundStyle(.secondary)
            }
            Text("Local checks cover retained files only. Record physical results as observations.")
                .font(.callout).foregroundStyle(.secondary)
        }
        HStack {
            Button("Report Observation…", systemImage: "square.and.pencil") {
                session.panel = .decide(.observe("", nil))
            }
            Spacer()
            Button("Back Up Project…", systemImage: "externaldrive") { session.panel = .folder(.backup) }
        }
    }

    private var next: String {
        if status.goal.isEmpty { return "Use your own words. Each revision stays in History." }
        if status.drafts.isEmpty { return "Add files when you are ready to compare a design." }
        if !status.concerns.isEmpty { return "Review the open evidence before choosing a direction. You can keep a proposal open." }
        if status.selected == nil { return "Inspect the saved proposals and choose a direction for further work." }
        return "Review the selected design and its evidence before the next change."
    }

    private func row(_ draft: Draft, chosen: Bool) -> some View {
        HStack(spacing: 12) {
            Image(systemName: chosen ? "checkmark.circle.fill" : "circle")
                .font(.title2).foregroundStyle(chosen ? Color.brand : .secondary)
            VStack(alignment: .leading, spacing: 4) {
                Text(draft.proposal).font(.headline)
                Text("\(chosen ? "Current intent" : "Proposal") · Save \(draft.seq)")
                    .foregroundStyle(.secondary)
            }
            Spacer()
            Button("Engineering", systemImage: "point.3.connected.trianglepath.dotted") {
                session.inspect(draft, page: .engineering)
            }
            if chosen {
                Button("Inspect") { session.inspect(draft) }
            } else {
                Button(status.drafts.count > 1 ? "Compare" : "Review") { session.inspect(draft) }
                    .buttonStyle(.borderedProminent)
            }
        }
    }

    private func result(_ label: String, _ receipt: Receipt?) -> some View {
        HStack {
            Text(label)
            Spacer()
            Text(receipt.map { "\(status.label($0.checkpoint)) · \($0.label) · \($0.standing)" } ?? "None recorded")
                .foregroundStyle(.secondary)
        }
    }
}

extension Receipt {
    var standing: String {
        if !invalidatedBy.isEmpty { return "Challenged" }
        if verification == "pending" { return "Verify files" }
        return current ? "Current" : "Unavailable"
    }
}

struct DecisionSheet: View {
    @Environment(Session.self) private var session
    let context: Context
    let action: Action
    @State private var text = ""
    @State private var reason = ""
    @State private var scope: String?
    @State private var withdraw = false
    @State private var purpose = "source-review"
    @State private var checked = false
    private var status: Status { context.status }

    private var title: String {
        switch action {
        case .goal: status.goal.isEmpty ? "Set a goal" : "Revise the goal"
        case .pause(let stop): stop ? "Pause work" : "Resume work"
        case .undo: "Undo the last decision"
        case .observe: "Report an observation"
        case .resolve: "Resolve an observation"
        case .select: "Choose design intent"
        case .check: "Run a local check"
        case .release: "Record a local release"
        }
    }

    private var submit: String {
        switch action {
        case .goal: withdraw ? "Withdraw Goal" : "Save Goal"
        case .pause(let stop): stop ? "Pause" : "Resume"
        case .undo: "Undo Decision"
        case .observe: "Save Observation"
        case .resolve: "Resolve"
        case .select: "Choose Intent"
        case .check: "Run Check"
        case .release: "Record Release"
        }
    }

    private var valid: Bool {
        guard !reason.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty else { return false }
        let hasText = !text.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
        switch action {
        case .goal: return withdraw || (hasText && text != status.goal)
        case .observe, .resolve: return hasText
        case .select: return status.concerns.isEmpty || checked
        case .check: return scope != nil && !blocked
        case .undo: return status.undoable != nil
        default: return true
        }
    }

    private var blocked: Bool {
        guard let draft = status.draft(scope) else { return false }
        return status.concerns.contains { status.applies($0, to: draft) }
    }

    var body: some View {
        FormSheet(title: title, submit: submit, valid: valid, action: commit) {
            switch action {
            case .goal:
                if !status.goal.isEmpty {
                    LabeledContent("Current wording", value: status.goal)
                    Toggle("Withdraw the goal", isOn: $withdraw)
                }
                if !withdraw { editor("Goal in your words") }
                Notice("This ends current delegations. Earlier wording, proposals and recorded results remain in history. Review their relevance to the new goal.")
                concerns
            case .select(let draft):
                LabeledContent("Current intent", value: status.label(status.intent))
                LabeledContent("New intent", value: draft.label)
                Notice("This selects a direction for further work and ends current delegations. It does not approve the design or release files.")
                concerns
                if !status.concerns.isEmpty {
                    Toggle("Keep these concerns open with this choice.", isOn: $checked)
                }
            case .pause(let stop):
                Notice(stop ? "This revokes current delegations. A running process may still be active. Check Agents for reported process states and unresolved effects." :
                            "This permits new delegations. Previous grants stay revoked.")
            case .undo:
                if let target = status.undoable {
                    Text("Undo “\(target.summary(in: status))”").font(.headline)
                    switch target.op {
                    case "goal":
                        let old = status.decisions.first { $0.id == target.basis.goal }?.text
                        LabeledContent("Previous goal", value: old?.isEmpty == false ? old! : "No active goal")
                    case "select": LabeledContent("Previous intent", value: status.label(target.basis.intent))
                    default:
                        LabeledContent("Previous work state", value: target.basis.paused == true ? "Paused" : "Permitted")
                    }
                    Notice("This records a reversal. It keeps saved work and observations, ends active delegations and cannot reverse physical actions.")
                    concerns
                }
            case .observe:
                editor("What did you observe?")
                draftPicker("Applies to", allowProject: true)
                Notice("This report stays pending. It challenges existing checks and releases for the same files or the whole project. It records text only.")
            case .resolve(let report, _):
                Text(report.text).textSelection(.enabled)
                editor("What explains or resolves this observation?")
                Notice("The report stays in history. Run fresh checks before relying on these files again.")
            case .check:
                draftPicker("Saved proposal", allowProject: false)
                ForEach(context.workspaces.filter { $0.state != "captured" }) { copy in
                    Notice("\(copy.proposal) · \(copy.unsettled ?? 0) unsaved changes. This check covers the selected save only. \(copy.gaps.joined(separator: " "))", problem: true)
                }
                Picker("Check", selection: $purpose) {
                    Text("File integrity").tag("source-review")
                    Text("Test restore").tag("restore")
                }
                Text(purpose == "restore" ? "Restore files in a temporary folder and verify the result." :
                        "Verify the retained files against the hashes saved with this proposal.")
                if blocked {
                    Notice("An open observation affects these files. Resolve it in Evidence before running this check.", problem: true)
                }
            case .release(let receipt):
                LabeledContent("Saved proposal", value: status.label(receipt.checkpoint))
                LabeledContent("Scope", value: receipt.label)
                Notice("This records an exact local release for the stated file check. It sends nothing and grants no manufacturing approval.")
            }
            VStack(alignment: .leading) {
                Text("Reason").font(.headline)
                TextField("Why are you recording this?", text: $reason, axis: .vertical)
                    .lineLimit(1...4).textFieldStyle(.roundedBorder)
            }
        }
        .onChange(of: status.revision) { checked = false }
        .onAppear {
            switch action {
            case .goal(let value): text = value
            case .observe(_, let draft): scope = draft?.id; reason = "Record for review."
            case .check(let draft, let kind): scope = draft.id; purpose = kind; reason = "Verify retained files."
            default: break
            }
        }
    }

    @ViewBuilder private var concerns: some View {
        if !status.concerns.isEmpty {
            Text("Open observations (\(status.concerns.count))").font(.headline)
            ForEach(status.concerns) { item in
                Text("\(item.checkpoint == nil ? "Whole project" : status.label(item.checkpoint)) · \(item.text)")
                    .fixedSize(horizontal: false, vertical: true)
            }
        }
    }

    private func draftPicker(_ label: String, allowProject: Bool) -> some View {
        Picker(label, selection: $scope) {
            if allowProject { Text("Whole project").tag(String?.none) }
            ForEach(status.drafts.reversed()) { draft in Text(draft.label).tag(Optional(draft.id)) }
        }
    }

    private func editor(_ label: String) -> some View {
        VStack(alignment: .leading, spacing: 6) {
            Text(label).font(.headline)
            TextField(label, text: $text, axis: .vertical).lineLimit(3...7)
                .textFieldStyle(.roundedBorder).labelsHidden()
        }
    }

    private func commit() {
        let form: Action
        switch action {
        case .observe: form = .observe(text, status.draft(scope))
        case .goal: form = .goal(withdraw ? "" : text)
        case .resolve(let report, _): form = .resolve(report, text)
        case .check:
            guard let draft = status.draft(scope) else { return }
            form = .check(draft, purpose)
        default: form = action
        }
        session.perform {
            try await context.project.decide(form, reason: reason, on: status)
            session.panel = nil
            try await session.load(context.project)
            switch form {
            case .select: session.page = .decision
            case .check, .observe, .resolve, .release: session.page = .evidence
            default: break
            }
        }
    }
}

extension Decision {
    func summary(in status: Status) -> String {
        switch op {
        case "goal": text == "" ? "Withdrew the goal" : "Set the goal"
        case "select": "Selected \(status.label(checkpoint))"
        case "pause": paused == true ? "Paused work" : "Resumed work"
        case "undo": "Reversed a decision"
        case "observe": "Reported an observation"
        case "resolve": "Resolved an observation"
        case "check": "Checked \(status.label(checkpoint))"
        case "release": "Recorded a local release for \(status.label(checkpoint))"
        default: op.capitalized
        }
    }
}
