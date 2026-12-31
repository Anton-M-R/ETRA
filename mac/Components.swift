import SwiftUI

extension Color {
    static let brand = Color(nsColor: NSColor(name: nil) { appearance in
        appearance.bestMatch(from: [.darkAqua, .aqua]) == .darkAqua
        ? NSColor(srgbRed: 0.26, green: 0.80, blue: 0.76, alpha: 1)
        : NSColor(srgbRed: 0.02, green: 0.42, blue: 0.44, alpha: 1)
    })
}

struct Card<Content: View>: View {
    @ViewBuilder let content: () -> Content
    var body: some View {
        VStack(alignment: .leading, spacing: 13, content: content)
            .frame(maxWidth: .infinity, alignment: .leading)
            .padding(18)
            .background(Color(nsColor: .controlBackgroundColor), in: .rect(cornerRadius: 13))
            .overlay(RoundedRectangle(cornerRadius: 13).stroke(.quaternary))
    }
}

struct Notice: View {
    let message: String
    var problem: Bool
    init(_ message: String, problem: Bool = false) {
        self.message = message
        self.problem = problem
    }
    var body: some View {
        HStack(alignment: .firstTextBaseline, spacing: 10) {
            Image(systemName: problem ? "exclamationmark.triangle.fill" : "info.circle.fill")
                .foregroundStyle(problem ? Color.orange : .brand)
            Text(message).textSelection(.enabled).fixedSize(horizontal: false, vertical: true)
        }
        .padding(12)
        .frame(maxWidth: .infinity, alignment: .leading)
        .background((problem ? Color.orange : .brand).opacity(0.10), in: .rect(cornerRadius: 9))
    }
}

struct Title: View {
    let text, symbol: String
    init(_ text: String, _ symbol: String) {
        self.text = text
        self.symbol = symbol
    }
    var body: some View {
        HStack(spacing: 8) {
            Image(systemName: symbol).foregroundStyle(Color.brand)
            Text(text)
        }.font(.headline)
    }
}

struct FilterField: View {
    let prompt: String
    @Binding var text: String

    var body: some View {
        HStack {
            Image(systemName: "magnifyingglass").foregroundStyle(.secondary)
            TextField(prompt, text: $text).textFieldStyle(.plain)
            if !text.isEmpty {
                Button("Clear search", systemImage: "xmark.circle.fill") { text = "" }
                    .labelStyle(.iconOnly).buttonStyle(.plain).foregroundStyle(.secondary)
            }
        }
        .padding(8)
        .background(.quaternary.opacity(0.5), in: .rect(cornerRadius: 7))
    }
}

// Keep the cost of laying out expandable rows independent of the register size.
struct PagedRows<Item, Row: View>: View {
    let items: [Item]
    @ViewBuilder let row: (Item) -> Row
    @State private var page = 0
    private let size = 12

    var body: some View {
        let last = max(0, (items.count - 1) / size)
        let start = min(page, last) * size
        let end = min(start + size, items.count)
        if last > 0 {
            HStack {
                Text("\(start + 1) to \(end) of \(items.count)").foregroundStyle(.secondary).monospacedDigit()
                Spacer()
                Button("Previous page", systemImage: "chevron.left") { page -= 1 }
                    .disabled(page == 0).help("Previous page")
                Button("Next page", systemImage: "chevron.right") { page += 1 }
                    .disabled(page >= last).help("Next page")
            }.labelStyle(.iconOnly)
        }
        ForEach(start..<end, id: \.self) { i in
            Divider()
            row(items[i])
        }
    }
}

struct FormSheet<Content: View>: View {
    @Environment(Session.self) var session
    let title, submit: String
    var valid: Bool
    let action: () -> Void
    var height: CGFloat = 490
    @ViewBuilder let content: () -> Content

    var body: some View {
        VStack(spacing: 0) {
            Text(title).font(.title2.bold()).frame(maxWidth: .infinity, alignment: .leading).padding(22)
            Divider()
            ScrollView {
                VStack(alignment: .leading, spacing: 16, content: content)
                    .padding(22).frame(maxWidth: .infinity, alignment: .leading)
            }.scrollBounceBehavior(.basedOnSize)
            if let error = session.error {
                ScrollView { Notice(error, problem: true) }.frame(maxHeight: 84).padding(.horizontal)
            }
            Divider()
            HStack {
                if session.busy { ProgressView().controlSize(.small) }
                Spacer()
                Button("Cancel") { session.panel = nil }.keyboardShortcut(.cancelAction)
                Button(submit, action: action).keyboardShortcut(.defaultAction).disabled(!valid)
            }.padding(18)
        }
        .disabled(session.busy)
        .interactiveDismissDisabled(session.busy)
        .frame(width: 580, height: height)
        .background(Color(nsColor: .windowBackgroundColor))
    }
}

struct Welcome: View {
    @Environment(Session.self) var session
    var body: some View {
        HStack(alignment: .center, spacing: 48) {
            VStack(alignment: .leading, spacing: 16) {
                Image(nsImage: NSApp.applicationIconImage).resizable().frame(width: 96, height: 96)
                    .padding(.leading, -6)
                Text("ETRA").font(.system(size: 40, weight: .bold, design: .rounded))
                Text("Compare design proposals and keep the evidence behind each decision.")
                    .font(.title3).foregroundStyle(.secondary).fixedSize(horizontal: false, vertical: true)
                Divider().padding(.vertical, 4)
                Button("Open Project…", systemImage: "folder") { session.chooseProject() }
                    .buttonStyle(.borderedProminent).controlSize(.large)
                Button("Restore a Backup…", systemImage: "clock.arrow.circlepath") { session.recover() }
                    .buttonStyle(.link)
            }.frame(width: 270)
            VStack(alignment: .leading, spacing: 18) {
                Text("Start a project").font(.title2.bold())
                Card {
                    option("New empty project", "Start with a goal and add files later.", "doc.badge.plus") {
                        session.panel = .folder(.empty)
                    }
                    Divider()
                    option("Copy an existing project", "Review the files before you copy them.", "folder.badge.plus") {
                        session.chooseSource(new: true)
                    }
                    Divider()
                    option("Try the sensor hub sample", "Compare two power estimates for a 5 W supply.", "bolt.circle") {
                        session.panel = .folder(.sample)
                    }
                }
                if !session.recent.isEmpty {
                    HStack {
                        Text("Recent projects").font(.headline)
                        Spacer()
                        Button("Clear") {
                            session.recent = []
                            UserDefaults.standard.removeObject(forKey: "recentProjects")
                        }.buttonStyle(.link)
                    }
                    ForEach(session.recent.prefix(3), id: \.self) { path in
                        let url = URL(fileURLWithPath: path)
                        Button { session.open(url) } label: {
                            HStack {
                                Label(url.lastPathComponent, systemImage: "folder")
                                Spacer()
                                Text(url.deletingLastPathComponent().path).foregroundStyle(.secondary)
                                    .lineLimit(1).truncationMode(.middle).frame(maxWidth: 200, alignment: .trailing)
                            }.contentShape(Rectangle())
                        }.buttonStyle(.plain).help(path)
                    }
                }
                if session.busy { ProgressView("Opening project…").controlSize(.small) }
                if let error = session.error { Notice(error, problem: true) }
            }.frame(width: 415)
        }
        .padding(40)
        .frame(maxWidth: .infinity, maxHeight: .infinity)
        .background(LinearGradient(colors: [Color.brand.opacity(0.10), .clear], startPoint: .topLeading, endPoint: .bottomTrailing))
        .background(Color(nsColor: .windowBackgroundColor))
    }

    private func option(_ title: String, _ explanation: String, _ icon: String, action: @escaping () -> Void) -> some View {
        Button(action: action) {
            HStack(spacing: 14) {
                Image(systemName: icon).font(.title2).foregroundStyle(Color.brand)
                    .frame(width: 42, height: 42).background(Color.brand.opacity(0.09), in: .rect(cornerRadius: 10))
                VStack(alignment: .leading, spacing: 4) {
                    Text(title).font(.headline)
                    Text(explanation).foregroundStyle(.secondary).font(.callout)
                }
                Spacer()
                Image(systemName: "chevron.right").foregroundStyle(.tertiary)
            }.contentShape(Rectangle())
        }.buttonStyle(.plain)
    }
}
