import SwiftUI

struct Workshop: View {
    @Environment(Session.self) private var session
    let context: Context
    @State private var selected: Draft?
    @State private var refresh = 0

    var body: some View {
        let draft = selected ?? context.status.draft(session.candidate) ?? context.status.heads.first
        Card {
            HStack {
                Title("Planning and purchases", "shippingbox")
                Spacer()
                Button("Reload", systemImage: "arrow.clockwise") { refresh += 1 }
            }
            if draft != nil {
                Picker("Plan", selection: Binding(get: { draft }, set: { selected = $0 })) {
                    ForEach(context.status.drafts.reversed()) { item in
                        Text(item.label).tag(Optional(item))
                    }
                }
            }
            HStack {
                if let store = session.stockStore {
                    Label(store.lastPathComponent, systemImage: "folder").help(store.path)
                    Button("Disconnect") { session.stockStore = nil }
                } else {
                    Text("No stock store selected").foregroundStyle(.secondary)
                    if draft == nil { Button("Use This Store") { session.stockStore = context.store } }
                }
                Spacer()
                Button("Choose Stock Store…") {
                    if let url = chooseFolder("Choose stock store", "Select the ETRA history folder that holds your shared stock and orders.") {
                        session.stockStore = url
                    }
                }
            }
            Text("Estimates grant no purchasing authority. Check unrecorded orders and receipts before buying.")
                .foregroundStyle(.secondary)
        }
        WorkshopReport(context: context, draft: draft, store: session.stockStore)
            .id("\(context.status.project)/\(refresh)/\(draft?.id ?? "")/\(session.stockStore?.path ?? "")")
    }
}

private struct WorkshopReport: View {
    let context: Context
    let draft: Draft?
    let store: URL?
    @State private var saved: Bill?
    @State private var current: Bill?
    @State private var ledger: Stock?
    @State private var error: String?
    @State private var stockError: String?
    @State private var loading = true
    @State private var imported = false

    var body: some View {
        VStack(alignment: .leading, spacing: 16) {
            if loading { ProgressView("Reading the plan and workshop records…").controlSize(.small) }
            if let error { Notice("Check the selected plan and reload. \(error)", problem: true) }
            if let stockError { Notice("Current bill unavailable. Check the stock store and reload. \(stockError)", problem: true) }
            if let saved, !saved.lines.isEmpty {
                BillView(saved: saved, current: current)
                if current != nil, let draft, let store, let ledger {
                    CombinedPlans(context: context, draft: draft, store: store, authority: ledger.project)
                }
            } else if !loading {
                if error == nil {
                    Notice(draft == nil
                           ? "Choose a stock store to see counts and orders. A project with a saved plan can also show demand."
                           : "No fitted demand in a root etra.json. Inspect imported bills and part offers below. Choose a stock store to see live counts and orders.")
                }
                Card { BudgetView(saved: nil, current: nil) }
            }
            if let ledger { Ledger(ledger: ledger, project: context.status.project) }
            if let draft {
                Card {
                    DisclosureGroup("Imported bills, part offers, stock and builds", isExpanded: $imported) {
                        if imported {
                            ImportedWorkshop(project: context.project, draft: draft)
                        }
                    }
                }
            }
        }
        .task {
            defer { loading = false }
            if let store {
                do {
                    let stock = try await Project(store: store).stock()
                    guard stock.authority else { throw OwnerError("Select the personal store that owns the stock counts.") }
                    ledger = stock
                } catch { stockError = error.localizedDescription }
            }
            guard let draft, !Task.isCancelled else { return }
            do {
                saved = try await context.project.engineering(draft, previous: nil, on: context.status).bill
                if saved?.lines.isEmpty != false {
                    imported = try await context.project.entries(draft).contains { $0.path.contains(".engtrace/records/") }
                } else if let store, let ledger {
                    guard ledger.project != context.status.project else {
                        throw OwnerError("Choose a separate stock store for the current estimate.")
                    }
                    guard ledger.certain && ledger.reconciled else {
                        throw OwnerError("Reconcile the stock authority before using current balances.")
                    }
                    let bill = try await context.project.bill(draft, stock: store)
                    guard bill.current.authority == ledger.project else {
                        throw OwnerError("The stock store changed. Select it again.")
                    }
                    saved = bill.snapshot
                    current = bill.current
                }
            } catch {
                if saved != nil { stockError = error.localizedDescription }
                else { self.error = error.localizedDescription }
            }
        }
    }
}

private struct ImportedWorkshop: View {
    let project: Project
    let draft: Draft
    @State private var report: InspectionReport?
    @State private var error: String?

    var body: some View {
        VStack(alignment: .leading, spacing: 10) {
            Text("Historical records only. Imported quantities and prices do not update shared stock or the current estimate.")
                .foregroundStyle(.secondary)
            if let report { RecordBrowser(report: report, group: .workshop) }
            else if let error { Notice("Reload to retry the import review. \(error)", problem: true) }
            else { ProgressView("Reading imported records…").controlSize(.small) }
        }.padding(.top, 8)
            .task {
                do { report = try await project.inspect(draft, previous: nil) }
                catch { self.error = error.localizedDescription }
            }
    }
}

private func date(_ seconds: Int) -> String {
    Date(timeIntervalSince1970: Double(seconds)).formatted(date: .abbreviated, time: .standard)
}

private struct CombinedPlans: View {
    struct Plan: Identifiable {
        let project: Project
        let status: Status
        var selected: Draft?
        var id: String { status.project }
    }

    let context: Context
    let draft: Draft
    let store: URL
    let authority: String
    @State private var plans: [Plan] = []
    @State private var combined: Bill?
    @State private var loading = false
    @State private var error: String?

    var body: some View {
        Card {
            HStack {
                Title("Combine projects", "square.stack.3d.up")
                Spacer()
                Button("Add Project…") { addProject() }
            }
            Text("Include all fitted jobs in \(draft.label) and each added plan. ETRA counts shared stock once before rounding to packs.")
                .foregroundStyle(.secondary)
            ForEach($plans) { $plan in
                HStack {
                    Picker(plan.project.store.lastPathComponent, selection: $plan.selected) {
                        Text("Choose a plan").tag(Draft?.none)
                        ForEach(plan.status.drafts.reversed()) { item in Text(item.label).tag(Optional(item)) }
                    }.help(plan.project.store.path)
                    Button("Remove", systemImage: "minus.circle") { plans.removeAll { $0.id == plan.id } }.labelStyle(.iconOnly)
                }
            }
            if !plans.isEmpty {
                Button("Calculate Combined Bill") { calculate() }
                    .disabled(plans.contains { $0.selected == nil })
            }
            if loading { ProgressView("Reading selected plans…").controlSize(.small) }
            if let error { Notice("Check the selected saves and stock store. \(error)", problem: true) }
        }
        .disabled(loading)
        .onChange(of: plans.map(\.selected)) { combined = nil }
        if let combined {
            let names = plans.reduce(into: [context.status.project: context.store.lastPathComponent]) {
                $0[$1.id] = $1.project.store.lastPathComponent
            }
            BillView(saved: nil, current: combined, names: names)
        }
    }

    private func addProject() {
        guard let url = chooseFolder("Add project", "Select an ETRA store with a saved engineering plan.") else { return }
        loading = true
        error = nil
        Task {
            defer { loading = false }
            do {
                let project = Project(store: url)
                let status = try await project.overview()
                guard status.project != context.status.project, !plans.contains(where: { $0.id == status.project }) else {
                    throw OwnerError("This project is already included.")
                }
                guard !status.drafts.isEmpty else { throw OwnerError("This project has no saves yet.") }
                plans.append(Plan(project: project, status: status))
            } catch { self.error = error.localizedDescription }
        }
    }

    private func calculate() {
        let selections = plans.compactMap { plan in plan.selected.map { (plan.project, $0) } }
        loading = true
        combined = nil
        error = nil
        Task {
            defer { loading = false }
            do {
                let bill = try await Project(store: store).combinedBill([(context.project, draft)] + selections)
                guard bill.authority == authority else { throw OwnerError("The stock store changed. Reload the bill.") }
                combined = bill
            } catch { self.error = error.localizedDescription }
        }
    }
}

private struct BillView: View {
    let saved: Bill?
    let current: Bill?
    var names: [String: String] = [:]
    @State private var filter = ""

    var body: some View {
        Card {
            Title(saved == nil ? "Combined purchase estimate" : "Estimated purchase cost", "sum")
            if let saved { total("Saved plan", saved) }
            if let current {
                total("Current", current)
                if let time = current.asOf, let generation = current.generation {
                    Text("Calculated \(date(time)) · Stock generation \(generation) · Uses the saved offers.")
                        .font(.callout).foregroundStyle(.secondary)
                }
                if let orders = current.unmatchedOrders, !orders.isEmpty {
                    Notice("Pending orders outside this bill · \(orders.map(\.source).joined(separator: ", ")). Check the item and job assignments.", problem: true)
                }
            } else {
                Text("The saved plan uses only recorded counts and holds. Choose the shared stock store to compare current demand.")
                    .foregroundStyle(.secondary)
            }
            BudgetView(saved: saved, current: current)
            let lines = current?.lines ?? saved?.lines ?? [:]
            let keys = lines.keys.filter { filter.isEmpty || $0.localizedCaseInsensitiveContains(filter) }.sorted()
            FilterField(prompt: "Filter \(lines.count) fitted items", text: $filter)
            if keys.isEmpty { Text("No matching item. Clear the filter to see the full bill.") }
            PagedRows(items: keys) { key in
                if let line = lines[key] {
                    VStack(alignment: .leading, spacing: 8) {
                        Text([key, line.item?.variant, line.item?.location, line.item?.unit].compactMap { $0 }.joined(separator: " · "))
                            .font(.headline).textSelection(.enabled)
                        if let prior = saved?.lines[key] { figures("Saved", prior) }
                        if let live = current?.lines[key] { figures("Current", live) }
                        if let conflicts = current?.conflicts?[key] {
                            Text("The plans disagree. Check each definition and offer.").foregroundStyle(.orange)
                            ForEach(conflicts, id: \.project) { row in
                                let offer = row.item?.offer
                                Text([names[row.project] ?? row.project, row.item?.unit, row.item?.location,
                                      row.item?.variant, row.item?.substitutionClass, offer?.currency, offer?.price]
                                    .compactMap { $0 }.joined(separator: " · "))
                            }
                        }
                        DisclosureGroup("Demand and offer") {
                            ForEach(line.paths.indices, id: \.self) { i in
                                let path = line.paths[i]
                                let name = path.project.map { (names[$0] ?? $0) + " · " } ?? ""
                                LabeledContent(name + path.path.joined(separator: " → "), value: String(path.quantity))
                            }
                            if let offer = line.item?.offer {
                                Text("\(offer.date) · \(offer.currency) \(offer.price) per pack of \(offer.pack) · Fee \(offer.fee ?? "0") · Tax \(offer.tax)")
                                if let value = line.installedValue { Text("Fitted value · \(offer.currency) \(value)") }
                            } else { Text("No dated offer. No purchase estimate for this item.") }
                        }
                    }
                }
            }.id(filter)
        }
    }

    private func total(_ name: String, _ bill: Bill) -> some View {
        let totals = bill.subtotals.map { "\($0.currency) \($0.amount) · Tax \($0.tax)" }
        return LabeledContent(name + (bill.incomplete ? " · Partial" : ""),
                              value: totals.isEmpty ? "Unknown" : totals.joined(separator: "\n"))
            .font(.headline).monospacedDigit()
    }

    private func figures(_ label: String, _ line: Bill.Line) -> some View {
        VStack(alignment: .leading, spacing: 4) {
            HStack {
                Text(label).fontWeight(.medium).frame(width: 60, alignment: .leading)
                if let fitted = line.fitted, let held = line.heldForJobs {
                    Text("Need \(fitted) · Held for jobs \(held)")
                } else { Text("Quantities unresolved") }
                if let free = line.free, let missing = line.missing { Text("· Free \(free) · Missing \(missing)") }
                Spacer()
                if let buy = line.buy, let cost = line.cost, let offer = line.item?.offer {
                    Text("Buy \(buy) · \(offer.currency) \(cost)").fontWeight(.medium)
                } else { Text("Estimate unavailable").foregroundStyle(.secondary) }
            }
            if let issue = line.stockIssue {
                Text("Unresolved stock · \(issue.replacingOccurrences(of: "_", with: " ")). Check counts, holds and receipts.")
                    .foregroundStyle(.orange)
            }
            if label == "Current" {
                if let pending = line.pending {
                    Text("Pending \(pending) · Covered by orders \(line.coveredByOrders.map(String.init) ?? "unknown") · \(line.orders?.map(\.source).joined(separator: ", ") ?? "")")
                    if let uncovered = line.uncovered { Text("Uncovered demand · \(uncovered)") }
                } else { Text("Order coverage unknown. Check the order records.").foregroundStyle(.secondary) }
            }
        }.monospacedDigit()
    }
}

private struct Ledger: View {
    let ledger: Stock
    let project: String
    @State private var filter = ""
    @State private var onlyProject = false

    var body: some View {
        Card {
            Title("Shared stock", "shippingbox")
            if !ledger.certain || !ledger.reconciled {
                Notice("This store needs reconciliation. Treat previous counts and commitments as uncertain.", problem: true)
            }
            FilterField(prompt: "Filter stock and orders by item, location, job or source", text: $filter)
            let lots = ledger.lots.filter { matches([$0.item, $0.location]) }
            if lots.isEmpty { Text("No matching counts. An absent count leaves availability unknown.").foregroundStyle(.secondary) }
            PagedRows(items: lots) { lot in
                VStack(alignment: .leading, spacing: 5) {
                    Text("\(lot.item) · \(lot.location) · \(lot.unit)").font(.headline)
                    if lot.orderCheckRequired {
                        Text("Availability unknown. Reservations are blocked until you confirm or close the recovered orders for this lot. Clear the filters to see all projects.")
                            .foregroundStyle(.orange)
                    } else if ledger.certain && ledger.reconciled, let usable = lot.usable, let free = lot.available {
                        Text("Usable \(usable) · Committed \(lot.committed) · Free \(free)")
                        if lot.shortage > 0 { Text("Overcommitted by \(lot.shortage)").foregroundStyle(.orange) }
                    } else {
                        Text("Availability unknown. Check the count and reconciliation.").foregroundStyle(.orange)
                    }
                    if let time = lot.observedAt { Text("Last count \(date(time))").foregroundStyle(.secondary) }
                }.monospacedDigit().textSelection(.enabled)
            }.id(filter)
        }
        Card {
            HStack {
                Title("Logged orders", "shippingbox.and.arrow.backward")
                Spacer()
                Toggle("This project only", isOn: $onlyProject)
            }
            Text("Pending units can cover a job. Only confirmed receipts add stock. Check the supplier records for missing orders.")
                .foregroundStyle(.secondary)
            let orders = ledger.orders.filter { (!onlyProject || $0.holder == project) && matches([$0.item, $0.location, $0.job, $0.source]) }
            if orders.isEmpty { Text("No matching orders. Review the filter and the selected stock store.") }
            PagedRows(items: orders) { order in
                VStack(alignment: .leading, spacing: 6) {
                    Text("\(order.source) · \(order.item) · \(order.job)").font(.headline)
                    Text("\(order.holder == project ? "This project" : order.holder ?? "Unknown project") · \(order.location) · \(order.unit)")
                        .foregroundStyle(.secondary)
                    Text("Job share \(order.quantity) of \(order.ordered) · Received \(order.received) · Cancelled \(order.cancelled) · Pending \(order.pending)")
                    if order.reported > 0 { Text("Delivery reported for \(order.reported) pending. Confirm the receipt.").foregroundStyle(.orange) }
                    if !order.certain { Text("Order needs confirmation after recovery.").foregroundStyle(.orange) }
                    if !order.events.isEmpty {
                        DisclosureGroup("Delivery and refund history") {
                            ForEach(order.events.indices, id: \.self) { i in
                                let event = order.events[i]
                                Text("\(date(event.at)) · \(event.source) · \(event.state) \(event.quantity) · \(event.reason)")
                                    .frame(maxWidth: .infinity, alignment: .leading)
                            }
                        }
                    }
                }.textSelection(.enabled)
            }.id("\(filter)/\(onlyProject)")
        }
    }

    private func matches(_ values: [String]) -> Bool {
        filter.isEmpty || values.contains { $0.localizedCaseInsensitiveContains(filter) }
    }
}


private struct BudgetView: View {
    let saved: Bill?
    let current: Bill?
    @State private var budget = Budget()
    @State private var selection: String?
    @State private var checked = false

    var body: some View {
        let options = choices
        let subtotal = options.first { $0.title == selection }?.amount
        DisclosureGroup("Estimate final cost and remaining budget") {
            VStack(alignment: .leading, spacing: 10) {
                Text("This estimate lasts until you leave the page, change the plan or reload. Use one currency and tax treatment. Enter 0 for a known zero. Omit thousands separators.")
                    .foregroundStyle(.secondary)
                if !options.isEmpty {
                    Picker("Include", selection: $selection) {
                        Text("Manual figures only").tag(String?.none)
                        ForEach(options, id: \.title) { option in Text(option.title).tag(Optional(option.title)) }
                    }
                    .onChange(of: selection) {
                        budget = Budget(currency: subtotal?.currency ?? "", tax: subtotal?.tax ?? "")
                    }
                    Text("Changing the subtotal clears the entries.").font(.callout).foregroundStyle(.secondary)
                }
                if subtotal == nil {
                    HStack {
                        field("Currency code", $budget.currency, hint: "EUR, USD…")
                            .onChange(of: budget.currency) { budget.currency = budget.currency.uppercased() }
                        field("Tax treatment", $budget.tax, hint: "Included, excluded…")
                    }
                }
                HStack {
                    field("Budget", $budget.limit)
                    field("Paid to date", $budget.paid)
                    field("Unpaid commitments", $budget.committed)
                }
                Text("Other costs to finish").font(.headline)
                ForEach($budget.costs) { $cost in
                    HStack(alignment: .bottom) {
                        field("Name", $cost.name, hint: "Shipping, fixtures…")
                        field("Amount", $cost.amount)
                        if budget.costs.count > 1 {
                            Button("Remove cost", systemImage: "minus.circle") {
                                budget.costs.removeAll { $0.id == cost.id }
                            }.labelStyle(.iconOnly)
                        }
                    }
                }
                Button("Add Cost", systemImage: "plus") { budget.costs.append(.init()) }
                Toggle("I checked that the amounts use the same currency and tax treatment and count each cost once.", isOn: $checked)
                if let result = budget.forecast(bill: subtotal, checked: checked) {
                    if let known = result.known {
                        LabeledContent(result.gaps.isEmpty ? "Forecast" : "Known costs only", value: "\(budget.currency) \(known.formatted())")
                    }
                    if let remaining = result.remaining {
                        LabeledContent(remaining < 0 ? "Over budget" : "Remaining budget",
                                       value: "\(budget.currency) \(abs(remaining).formatted())")
                            .font(.headline).foregroundStyle(remaining < 0 ? Color.orange : .brand)
                    } else {
                        Notice("Provisional estimate. The remaining budget is unknown. Check these entries or use manual figures for an incomplete bill. \(result.gaps.joined(separator: ", ")).", problem: true)
                    }
                } else if checked {
                    Text("Enter a three-letter currency code and a tax treatment.").foregroundStyle(.orange)
                }
            }
            .onChange(of: budget) { checked = false }
            .textFieldStyle(.roundedBorder)
            .padding(.top, 10)
        }
    }

    private func field(_ title: String, _ value: Binding<String>, hint: String = "") -> some View {
        VStack(alignment: .leading, spacing: 3) {
            Text(title).font(.callout).foregroundStyle(.secondary)
            TextField(title, text: value, prompt: Text(hint)).labelsHidden()
        }
    }

    private var choices: [(title: String, amount: Bill.Subtotal)] {
        [("Saved", saved), (saved == nil ? "Combined" : "Current", current)].flatMap { label, bill in
            (bill?.subtotals ?? []).map { amount in
                ("\(label) · \(amount.currency) \(amount.amount) · Tax \(amount.tax)" + (amount.partial ? " · Partial" : ""), amount)
            }
        }
    }
}
