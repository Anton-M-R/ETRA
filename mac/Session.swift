import AppKit
import Observation

enum Page: String, CaseIterable, Identifiable {
    case decision = "Decision", proposals = "Proposals", files = "Working copies"
    case evidence = "Evidence", engineering = "Engineering", agents = "Agents", history = "History"
    case bill = "Bill and stock", builds = "Builds"
    var id: String { rawValue }
    var symbol: String {
        switch self {
        case .decision: "scope"
        case .proposals: "arrow.triangle.branch"
        case .files: "folder"
        case .evidence: "checkmark.seal"
        case .engineering: "function"
        case .agents: "person.2"
        case .history: "clock.arrow.circlepath"
        case .bill: "shippingbox"
        case .builds: "wrench.and.screwdriver"
        }
    }
}

enum FolderAction {
    case empty, sample, fromSource(URL), recover(URL)
    case backup, restore(Draft), fork(Draft), adopt(URL)
}

enum Panel: Identifiable {
    case folder(FolderAction), decide(Action)
    var id: String { String(describing: self) }
}

struct Context {
    let project: Project
    let status: Status
    let workspaces: [Workspace]
    let syncError: String?
    let updated = Date()
    var store: URL { project.store }
}

@MainActor
@Observable
class Session {
    var context: Context?
    var page: Page = .decision
    var panel: Panel? { didSet { error = nil } }
    var busy = false
    var error: String?
    var notice: String? { didSet { savedFolder = nil } }
    var savedFolder: URL?
    var candidate: String?
    var previous: String?
    var stockStore: URL?
    private let rememberRecents: Bool
    var recent: [String]

    init(rememberRecents: Bool = true) {
        self.rememberRecents = rememberRecents
        recent = rememberRecents ? UserDefaults.standard.stringArray(forKey: "recentProjects") ?? [] : []
    }

    func perform(_ work: @escaping @MainActor () async throws -> Void) {
        guard !busy else { return }
        busy = true
        error = nil
        notice = nil
        Task {
            defer { busy = false }
            do { try await work() }
            catch {
                var message = error.localizedDescription
                if message.contains("refresh_required"), let context {
                    do {
                        try await load(context.project)
                        message = "The project changed. Review the refreshed information before you try again."
                    } catch { message += "\n" + error.localizedDescription }
                }
                self.error = message
            }
        }
    }

    enum Scan { case none, inspect, automatic, save }

    func load(_ project: Project, scan: Scan = .none, verify: Bool = false) async throws {
        let changed = context?.project !== project
        let mode = changed ? Scan.automatic : scan
        var copies = changed ? [] : context?.workspaces ?? []
        var warning = changed ? nil : context?.syncError
        var status = try await verify ? project.status() : project.overview()
        if changed {
            context = Context(project: project, status: status, workspaces: [], syncError: nil)
            page = .decision
        }
        if mode != .none {
            let save = mode == .save || (mode == .automatic && !status.paused)
            do {
                copies = try await project.workspaces(save: save)
                warning = nil
            } catch {
                warning = error.localizedDescription
            }
            if save { status = try await project.overview() }
        }
        context = Context(project: project, status: status, workspaces: copies, syncError: warning)
        if changed {
            page = .decision
            candidate = nil
            previous = nil
            stockStore = nil
            if rememberRecents {
                let path = project.store.path
                recent = Array(([path] + recent.filter { $0 != path }).prefix(5))
                UserDefaults.standard.set(recent, forKey: "recentProjects")
            }
        }
        if status.draft(candidate) == nil {
            candidate = (status.heads.first { $0.id != status.intent } ?? status.heads.first)?.id
            previous = baseline(for: status.draft(candidate))?.id
        }
    }

    func baseline(for draft: Draft?) -> Draft? {
        guard let status = context?.status, let draft else { return nil }
        if let selected = status.selected, selected != draft { return selected }
        return status.draft(draft.parent) ?? status.heads.first { $0 != draft }
    }

    func inspect(_ draft: Draft, page: Page = .proposals) {
        candidate = draft.id
        previous = baseline(for: draft)?.id
        self.page = page
    }

    func open(_ url: URL) {
        perform { try await self.load(Project(store: url)) }
    }

    func refresh() {
        guard let context else { return }
        perform { try await self.load(context.project, scan: .save) }
    }

    func prepareCheck() async throws {
        guard let project = context?.project else { return }
        try await load(project, scan: .automatic)
        guard let context, context.syncError == nil else { return }
        if context.workspaces.contains(where: { $0.unsettled == nil }) {
            error = "A working copy could not be scanned. Review the gap in Working copies before you run a check."
            return
        }
        if let draft = context.status.selected ?? context.status.heads.first {
            panel = .decide(.check(draft, "source-review"))
        }
    }

    // At most one scan per return. Keep an open form on its original revision.
    func reconcileAfterEditing() async {
        guard let context, !busy, panel == nil, !Task.isCancelled else { return }
        busy = true
        defer { busy = false }
        do {
            try await load(context.project, scan: .automatic)
            let count = self.context?.workspaces.filter(\.saved).count ?? 0
            if count > 0 { notice = "Saved changes in \(count) working \(count == 1 ? "copy" : "copies"). Review them in Working copies." }
        } catch { self.error = error.localizedDescription }
    }

    func chooseProject() {
        if let url = chooseFolder("Open ETRA project", "Select the project folder that contains project.sqlite.") {
            open(url)
        }
    }

    func chooseSource(new: Bool) {
        if let source = chooseFolder("Choose source", "Select a project to inspect. You choose the files to copy next.") {
            panel = .folder(new ? .fromSource(source) : .adopt(source))
        }
    }

    func recover() {
        if let folder = chooseFolder("Choose backup", "Select the folder that contains backup-manifest.json.") {
            panel = .folder(.recover(folder))
        }
    }
}

@MainActor
func chooseFolder(_ title: String, _ hint: String) -> URL? {
    let panel = NSOpenPanel()
    panel.title = title
    panel.message = hint
    panel.canChooseDirectories = true
    panel.canChooseFiles = false
    panel.allowsMultipleSelection = false
    panel.canCreateDirectories = false
    guard panel.runModal() == .OK, let url = panel.url else { return nil }
    return (try? localDirectory(url)) ?? url
}
