import SwiftUI

struct FolderSheet: View {
    @Environment(Session.self) private var session
    let action: FolderAction
    let context: Context?
    @State private var name: String
    @State private var parent: URL
    @State private var proposal = "Baseline"
    @State private var inventory: Inventory?
    @State private var selected = Set<String>()
    @State private var search = ""
    @State private var loading = false

    init(action: FolderAction, context: Context?) {
        self.action = action
        self.context = context
        let title = context?.store.lastPathComponent ?? "Project"
        let initial: String
        switch action {
        case .empty: initial = ""
        case .sample: initial = "Sensor hub"
        case .fromSource(let url): initial = url.lastPathComponent + " history"
        case .recover(let url): initial = url.lastPathComponent + " recovered"
        case .backup: initial = title + " backup"
        case .restore(let draft): initial = "\(title) save \(draft.seq)"
        case .adopt: initial = title + " work"
        case .fork:
            initial = title + " alternative"
            _proposal = State(initialValue: "Alternative")
        }
        _name = State(initialValue: initial)
        _parent = State(initialValue: context?.store.deletingLastPathComponent() ?? FileManager.default.homeDirectoryForCurrentUser)
    }

    private var labels: (String, String, String) {
        switch action {
        case .empty:
            ("New project", "Create Project", "ETRA will create a local folder for design history and decisions. You can add a working copy later.")
        case .sample:
            ("Try the sensor hub", "Create Sample", "Save a local project with two fictional design proposals, a file check and an observation. You can explore it without an agent.")
        case .fromSource(let url):
            ("Copy a project", "Create and Review Files", "ETRA will create a separate history folder. Next, choose files from \(url.path) to copy. If you cancel that step, the empty history folder stays.")
        case .recover(let url):
            ("Recover a project", "Verify and Restore", "ETRA will verify \(url.path) and restore the history in a new project. Working copies and agent permissions stay disconnected.")
        case .backup:
            ("Back up this project", "Create Backup", "This backup covers retained files and history. It omits unsaved edits, live working folders and permissions. Refresh before you back up to include recent edits.")
        case .restore(let draft):
            ("Restore files", "Restore Files", "Copy the exact files from \(draft.label) into a fresh folder. Changes there will stay outside project history.")
        case .fork(let draft):
            ("Start an alternative", "Create Working Copy", "Create a proposal and an editable copy of \(draft.label). Changes to this copy can be saved on refresh and reopen.")
        case .adopt(let source):
            ("Choose files to copy", "Copy Selected Files", "Select the files to retain from \(source.path). Only edit the new working copy. Review hidden files and private data first.")
        }
    }

    private var needsProposal: Bool {
        switch action {
        case .adopt, .fork: true
        default: false
        }
    }

    private var valid: Bool {
        if case .adopt = action, selected.isEmpty || loading { return false }
        if needsProposal && proposal.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty { return false }
        return !name.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
            && ![".", ".."].contains(name) && !name.contains("/") && !name.contains(":")
    }

    var body: some View {
        FormSheet(title: labels.0, submit: labels.1, valid: valid, action: submit,
                  height: needsProposal ? (inventory == nil ? 390 : 560) : 325) {
            Text(labels.2).foregroundStyle(.secondary).fixedSize(horizontal: false, vertical: true)
            Grid(alignment: .leading, horizontalSpacing: 12, verticalSpacing: 12) {
                if needsProposal {
                    GridRow {
                        Text("Proposal")
                        TextField("Proposal name", text: $proposal).labelsHidden()
                    }
                }
                GridRow {
                    Text("New folder")
                    TextField("Folder name", text: $name).labelsHidden()
                }
                GridRow {
                    Text("Location")
                    HStack {
                        Text(parent.path).lineLimit(1).truncationMode(.middle).help(parent.path)
                        Spacer()
                        Button("Choose…") {
                            if let url = chooseFolder("Choose location", "Choose a local parent folder outside the source and project.") {
                                parent = url
                            }
                        }
                    }
                }
            }.textFieldStyle(.roundedBorder)
            if case .adopt(let source) = action {
                if loading { ProgressView("Reading file inventory…") }
                if let inventory { fileSelection(inventory) }
                Button("Scan Again") { scan(source) }.disabled(loading)
            }
        }
        .onAppear { if case .adopt(let source) = action { scan(source) } }
    }

    @ViewBuilder private func fileSelection(_ inventory: Inventory) -> some View {
        let files = inventory.files.filter { search.isEmpty || $0.path.localizedCaseInsensitiveContains(search) }
        HStack {
            Text("\(selected.count) of \(inventory.files.count) files selected").font(.headline)
            Spacer()
            Button("Select Filtered") { selected.formUnion(files.map(\.path)) }
            Button("Clear") { selected.removeAll() }
        }
        TextField("Filter paths", text: $search).textFieldStyle(.roundedBorder)
        List(files) { file in
            Toggle(file.path, isOn: Binding(get: { selected.contains(file.path) }, set: { checked in
                if checked { selected.insert(file.path) } else { selected.remove(file.path) }
            })).toggleStyle(.checkbox)
        }.frame(height: 180).border(.quaternary)
        FileNotices(gaps: inventory.gaps, excluded: inventory.excluded, missing: inventory.missing,
                    unknown: inventory.unknown)
    }

    private func scan(_ source: URL) {
        guard let context else { return }
        loading = true
        selected = []
        inventory = nil
        session.error = nil
        Task {
            defer { loading = false }
            do { inventory = try await context.project.inventory(source) }
            catch { session.error = error.localizedDescription }
        }
    }

    private func submit() {
        let folder = parent.appending(path: name, directoryHint: .isDirectory)
        session.perform {
            switch action {
            case .empty, .sample, .fromSource, .recover:
                let project = Project(store: folder)
                switch action {
                case .sample: try await project.createSample()
                case .fromSource(let source): try await project.create(avoiding: source)
                case .recover(let backup): try await project.recover(from: backup)
                default: try await project.create()
                }
                try await session.load(project)
                if case .fromSource(let source) = action {
                    session.panel = .folder(.adopt(source))
                    return
                }
            default:
                guard let context else { return }
                let project = context.project
                switch action {
                case .backup:
                    try await project.backup(to: folder)
                case .restore(let draft): try await project.restore(draft, to: folder)
                case .fork(let draft): try await project.fork(draft, proposal: proposal, to: folder)
                case .adopt(let source):
                    guard let inventory else { return }
                    try await project.adopt(source, inventory: inventory.inventory, include: selected.sorted(),
                                            proposal: proposal, to: folder)
                default: return
                }
                if needsProposal {
                    try await session.load(project, scan: .inspect)
                    session.page = .files
                }
                session.notice = "Saved to \(folder.path)"
                session.savedFolder = folder
            }
            session.panel = nil
        }
    }
}

struct WorkingCopies: View {
    @Environment(Session.self) private var session
    let context: Context
    @State private var stopping: Workspace?

    var body: some View {
        HStack {
            Title("Managed folders", "folder")
            Spacer()
            Button("Copy Existing Files…", systemImage: "plus") { session.chooseSource(new: false) }
            Button("Save and Refresh", systemImage: "arrow.clockwise") { session.refresh() }.buttonStyle(.borderedProminent)
        }
        .alert("Stop tracking this folder?", isPresented: Binding(get: { stopping != nil }, set: {
            if !$0 { stopping = nil }
        }), presenting: stopping) { copy in
            Button("Stop Tracking", role: .destructive) {
                session.perform {
                    do { try await context.project.detach(copy) }
                    catch {
                        try? await session.load(context.project, scan: .inspect)
                        throw OwnerError("Could not stop tracking \(copy.proposal). Review the latest folder state. \(error.localizedDescription)")
                    }
                    try await session.load(context.project, scan: .inspect)
                    session.notice = "Stopped tracking \(copy.proposal). Files and saved history stay in place."
                }
            }
            Button("Cancel", role: .cancel) {}
        } message: { copy in
            Text("ETRA will stop scanning \(copy.destination). It will not delete files or saved history. Future edits will remain outside this project.")
        }
        Text("Edit these folders in your own tools. Finish saving before you return. ETRA checks for changes on return or reopen. Use Save and Refresh to save edits even while paused.")
            .foregroundStyle(.secondary)
        if context.workspaces.isEmpty && context.syncError == nil {
            Card {
                Text("No managed copies").font(.headline)
                Text("Copy selected files from a source or start an alternative from a saved proposal.")
                if !context.status.drafts.isEmpty {
                    Button("Browse Proposals") { session.page = .proposals }
                }
            }
        }
        ForEach(context.workspaces) { copy in
            Card {
                HStack {
                    Text(copy.proposal).font(.title3.bold())
                    Spacer()
                    Text(copy.state.capitalized).foregroundStyle(copy.state == "captured" ? Color.brand : .orange)
                }
                Text(copy.destination).textSelection(.enabled).foregroundStyle(.secondary)
                FileNotices(gaps: copy.gaps, excluded: copy.excluded ?? [], missing: copy.missing ?? [])
                if !copy.changes.isEmpty {
                    DisclosureGroup("Changed files (\(copy.changes.count))") {
                        ForEach(copy.changes) { change in
                            LabeledContent(change.path, value: change.kind)
                        }
                    }
                }
                HStack {
                    if copy.published {
                        Button("Open in Finder", systemImage: "folder") {
                            NSWorkspace.shared.selectFile(nil, inFileViewerRootedAtPath: copy.destination)
                        }.disabled(copy.unsettled == nil)
                    } else {
                        Button("Retry Copy…") { retry(copy) }.buttonStyle(.borderedProminent)
                    }
                    if let draft = context.status.draft(copy.checkpoint) {
                        Button("Inspect Save \(draft.seq)") { session.inspect(draft) }
                        Button("Start Alternative…") { session.panel = .folder(.fork(draft)) }
                    }
                    Spacer()
                    Button("Stop Tracking…") { stopping = copy }
                }
                if let newer = context.status.heads.first(where: { $0.proposal == copy.proposal && $0.id != copy.checkpoint }) {
                    HStack {
                        Text("The proposal has a newer save outside this copy.").foregroundStyle(.secondary)
                        Button("Inspect Save \(newer.seq)") { session.inspect(newer) }
                    }
                }
            }
        }
    }

    private func retry(_ copy: Workspace) {
        var source: URL?
        if context.status.draft(copy.checkpoint)?.parent == nil {
            source = chooseFolder("Choose the original source", "ETRA uses the saved file selection and original destination.")
            if source == nil { return }
        }
        session.perform {
            do { try await context.project.retryCopy(copy, on: context.status, source: source) }
            catch {
                try? await session.load(context.project, scan: .inspect)
                if error.localizedDescription.contains("request_mismatch") {
                    throw OwnerError("The request differs from the original copy. Check the source and destination.")
                }
                throw error
            }
            try await session.load(context.project, scan: .inspect)
            session.notice = "Finished copying \(copy.proposal)."
        }
    }
}

struct FileNotices: View {
    let gaps: [String]
    let excluded: [Exclusion]
    let missing: [Missing]
    var unknown: [String] = []

    var body: some View {
        let references = MissingReferences(missing, gaps: gaps)
        if references.gaps.count > 4 {
            Notice("Inspection found \(references.gaps.count) gaps. Review the details below.", problem: true)
            DisclosureGroup("Inspection gaps") {
                PagedRows(items: references.gaps) { Text($0).textSelection(.enabled) }
            }
        } else if !references.gaps.isEmpty {
            Notice(references.gaps.joined(separator: "\n"), problem: true)
        }
        targets("Missing inputs", references.inputs)
        targets("Historical .engtrace references", references.history,
                detail: "Older records can refer to files or revisions outside the current design.")
        group("Excluded paths", excluded.map { "\($0.path) · \($0.reason)" })
        group("Unknown formats", unknown)
    }

    @ViewBuilder private func targets(_ label: String, _ sources: [String: [String]], detail: String? = nil) -> some View {
        if !sources.isEmpty {
            let count = sources.values.reduce(0) { $0 + $1.count }
            let summary = "\(sources.count) \(sources.count == 1 ? "target" : "targets"), \(count) \(count == 1 ? "reference" : "references")"
            DisclosureGroup("\(label) (\(summary))") {
                LazyVStack(alignment: .leading) {
                    if let detail { Text(detail).foregroundStyle(.secondary) }
                    Text("Expand a target to see which files refer to it.").foregroundStyle(.secondary)
                    ForEach(sources.keys.sorted(), id: \.self) { target in
                        group(target, sources[target] ?? [])
                    }
                }.padding(.leading)
            }
        }
    }

    @ViewBuilder private func group(_ label: String, _ details: [String]) -> some View {
        if !details.isEmpty {
            DisclosureGroup("\(label) (\(details.count))") {
                LazyVStack(alignment: .leading) {
                    ForEach(details.indices, id: \.self) { i in Text(details[i]).textSelection(.enabled) }
                }.padding(.leading)
            }
        }
    }
}
