import SwiftUI

@main
struct ETRA: App {
    @State private var session = Session()
    var body: some Scene {
        Window("ETRA", id: "owner") {
            Root().environment(session)
                .task {
                    NSApplication.shared.activate(ignoringOtherApps: true)
                    if let index = CommandLine.arguments.firstIndex(of: "--project"), index + 1 < CommandLine.arguments.count {
                        session.open(URL(fileURLWithPath: CommandLine.arguments[index + 1]))
                    }
                }
        }
        .defaultSize(width: 1100, height: 760)
        .windowResizability(.contentMinSize)
        .commands {
            CommandGroup(replacing: .newItem) {
                Button("New Project…") { session.panel = .folder(.empty) }.keyboardShortcut("n")
                    .disabled(session.busy || session.panel != nil)
                Button("Open Project…") { session.chooseProject() }.keyboardShortcut("o")
                    .disabled(session.busy || session.panel != nil)
                Button("Restore Backup…") { session.recover() }
                    .disabled(session.busy || session.panel != nil)
            }
            SidebarCommands()
        }
    }
}

struct Root: View {
    @Environment(Session.self) var session
    @Environment(\.scenePhase) private var phase
    var body: some View {
        @Bindable var session = session
        Group {
            if let context = session.context {
                NavigationSplitView {
                    List(selection: $session.page) {
                        Section("Project") {
                            ForEach([Page.decision, .proposals, .files]) { page in
                                Label(page.rawValue, systemImage: page.symbol).tag(page)
                            }
                        }
                        Section("Review") {
                            ForEach([Page.evidence, .engineering, .agents, .history]) { page in
                                Label(page.rawValue, systemImage: page.symbol)
                                    .badge(page == .evidence ? context.status.concerns.count : 0)
                                    .tag(page)
                            }
                        }
                        Section("Workshop") {
                            ForEach([Page.bill, .builds]) { page in
                                Label(page.rawValue, systemImage: page.symbol).tag(page)
                            }
                        }
                    }
                    .safeAreaInset(edge: .top) {
                        HStack(spacing: 10) {
                            Image(nsImage: NSApp.applicationIconImage).resizable().frame(width: 40, height: 40)
                            VStack(alignment: .leading) {
                                Text(context.store.lastPathComponent).font(.headline).lineLimit(2)
                                Text("Local project").foregroundStyle(.secondary).font(.callout)
                            }
                            Spacer()
                        }.padding(.horizontal, 12).padding(.top, 12).help(context.store.path)
                    }
                    .safeAreaInset(edge: .bottom) {
                        VStack(alignment: .leading, spacing: 10) {
                            Label("Advisory access", systemImage: "lock.open").help("Anyone with access to the project and service can act as the owner.")
                            Text("Updated \(context.updated.formatted(date: .abbreviated, time: .shortened))")
                                .font(.caption).foregroundStyle(.secondary)
                            Divider()
                            Button("Back to Projects", systemImage: "chevron.left") {
                                session.context = nil
                                session.error = nil
                                session.notice = nil
                            }.buttonStyle(.plain)
                        }.padding(16).frame(maxWidth: .infinity, alignment: .leading)
                    }
                    .navigationSplitViewColumnWidth(min: 190, ideal: 214, max: 285)
                } detail: {
                    detail(context)
                        .navigationTitle(session.page.rawValue)
                        .navigationSubtitle(context.store.lastPathComponent)
                        .toolbar {
                            if session.busy { ProgressView().controlSize(.small) }
                            Button("Sync and Refresh", systemImage: "arrow.clockwise") { session.refresh() }
                                .keyboardShortcut("r").help("Save changes in working copies and refresh")
                            Button(context.status.paused ? "Resume" : "Pause", systemImage: context.status.paused ? "play" : "pause") {
                                session.panel = .decide(.pause(!context.status.paused))
                            }
                            Button("Undo Decision", systemImage: "arrow.uturn.backward") {
                                session.panel = .decide(.undo)
                            }.disabled(context.status.undoable == nil).help("Review and undo the last decision")
                            Button("Report Observation", systemImage: "square.and.pencil") {
                                session.panel = .decide(.observe("", nil))
                            }.help("Report an observation")
                            Menu("Project", systemImage: "ellipsis.circle") {
                                Button("Back Up Project…") { session.panel = .folder(.backup) }
                                Button("Restore Backup…") { session.recover() }
                                Button("Show Project in Finder") { NSWorkspace.shared.activateFileViewerSelecting([context.store]) }
                            }
                        }
                }
            } else {
                Welcome()
            }
        }
        .disabled(session.busy)
        .frame(minWidth: 930, minHeight: 620)
        .task(id: phase) {
            guard phase == .active, session.context != nil else { return }
            do { try await Task.sleep(for: .milliseconds(500)) } catch { return }
            await session.reconcileAfterEditing()
        }
        .sheet(item: $session.panel) { panel in
            switch panel {
            case .folder(let action): FolderSheet(action: action, context: session.context)
            case .decide(let action):
                if let context = session.context { DecisionSheet(context: context, action: action) }
            }
        }
        .tint(.brand)
    }

    private func detail(_ context: Context) -> some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 18) {
                if let error = session.error { Notice(error, problem: true) }
                if let notice = session.notice {
                    HStack {
                        Notice(notice)
                        if let folder = session.savedFolder {
                            Button("Show in Finder") { NSWorkspace.shared.activateFileViewerSelecting([folder]) }
                        }
                    }
                }
                if let error = context.syncError {
                    Notice("Working copies could not be saved. \(error)", problem: true)
                }
                if session.page != .files, context.workspaces.contains(where: { $0.state != "captured" }) {
                    Notice("Some working copies have gaps. See Working copies for missing files and capture details.", problem: true)
                }
                if context.status.paused {
                    Notice("Work is paused. Automatic capture is off. Prior delegations stay revoked after you resume.", problem: true)
                }
                switch session.page {
                case .decision: Overview(context: context)
                case .proposals, .engineering: Review(context: context, engineering: session.page == .engineering)
                case .files: WorkingCopies(context: context)
                case .evidence: Evidence(context: context)
                case .history: History(context: context)
                case .agents: AgentActivity(context: context)
                case .bill: Workshop(context: context)
                case .builds: Builds(context: context)
                }
            }
            .padding(28).frame(maxWidth: 940, alignment: .leading)
            .frame(maxWidth: .infinity)
        }
        .id(session.page)
        .background(Color(nsColor: .windowBackgroundColor))
    }
}
