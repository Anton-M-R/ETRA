import Foundation

@main
struct OwnerFlow {
    static func checkMissingReferences() {
        let historical = [
            Missing(path: ".engtrace/previous.json", target: "housing.step"),
            Missing(path: "controller/.engtrace/records/unit.json", target: "housing.step"),
            Missing(path: "controller/.engtrace/records/unit.json", target: "pin@2")
        ]
        let ordinary = [
            Missing(path: "board.kicad_pcb", target: "housing.step"),
            Missing(path: "old.engtrace/part.json", target: "housing.step"),
            Missing(path: ".engtrace-backup/config.json", target: ".engtrace/index.json")
        ]
        let mixed = MissingReferences(historical + ordinary, gaps: ["Missing inputs", "Other warning"])
        precondition(mixed.inputs == ["housing.step": ["board.kicad_pcb", "old.engtrace/part.json"],
                                     ".engtrace/index.json": [".engtrace-backup/config.json"]])
        precondition(mixed.history == ["housing.step": [historical[0].path, historical[1].path],
                                      "pin@2": [historical[2].path]])
        precondition(mixed.gaps == ["Missing inputs", "Other warning"])
        let historyOnly = MissingReferences(historical, gaps: mixed.gaps)
        precondition(historyOnly.inputs.isEmpty && historyOnly.history == mixed.history)
        precondition(historyOnly.gaps == ["Missing references in .engtrace history", "Other warning"])
    }

    @MainActor
    static func main() async throws {
        checkMissingReferences()
        let root = URL(fileURLWithPath: FileManager.default.currentDirectoryPath)
        let executable = root.appending(path: "ETRA.app/Contents/MacOS/etrad")
        func project(_ name: String) -> Project {
            Project(store: root.appending(path: name), executable: executable)
        }

        let source = root.appending(path: "My copy")
        try FileManager.default.createDirectory(at: source, withIntermediateDirectories: false)
        let bytes = Data([0, 3, 255])
        try bytes.write(to: source.appending(path: "board"))
        do {
            try await project("My copy/Nested").create(avoiding: source)
            fatalError("Creation inside the source must fail before any write.")
        } catch {
            precondition(!FileManager.default.fileExists(atPath: source.appending(path: "Nested").path))
        }
        let imported = project("My project")
        try Data([2]).write(to: source.appending(path: "skip.txt"))
        try Data([3]).write(to: source.appending(path: ".env"))
        try await imported.create(avoiding: source)
        let inventory = try await imported.inventory(source)
        precondition(inventory.excluded.map(\.path) == [".env"])
        let workspace = root.appending(path: "Work")
        try await imported.adopt(source, inventory: inventory.inventory, include: ["board"],
                                 proposal: "Original", to: workspace)
        precondition(!FileManager.default.fileExists(atPath: workspace.appending(path: "skip.txt").path))
        let original = try await imported.status()
        let input = try original.drafts.first.unwrap()
        try Data([4]).write(to: workspace.appending(path: "board"))
        let claim = workspace.appending(path: "evidence/timing")
        try FileManager.default.createDirectory(at: claim, withIntermediateDirectories: true)
        try Data("Measure at the input.".utf8).write(to: claim.appending(path: "source.txt"))
        try Data("[]".utf8).write(to: claim.appending(path: "observations.json"))
        let method = """
        {"schema":"etra.method/1","scope":"delay","subject":"board","specimen":"unit A",
         "inputs":[],"modes":["start"],"repeats":1,"conditions":"20 C","tool":"timer",
         "environment":"bench","settings":"1 ms",
         "controls":[{"signal":"trigger","point":"input","unit":"count","lower":1}],
         "criteria":[{"signal":"time","point":"input","unit":"ms","upper":120}]}
        """
        try Data(method.utf8).write(to: claim.appending(path: "method.json"))
        let reopened = project("My project")
        let session = Session()
        session.context = Context(project: reopened, status: original, workspaces: [], syncError: nil)
        session.panel = .decide(.goal("Unsaved text"))
        await session.reconcileAfterEditing()
        let pending = try await reopened.overview()
        precondition(pending.drafts.count == 1 && session.panel != nil)
        session.panel = nil
        try await reopened.decide(.pause(true), reason: "Wait for the save.", on: original)
        await session.reconcileAfterEditing()
        let paused = try await reopened.overview()
        precondition(paused.drafts.count == 1 && session.context?.status.paused == true)
        let pausedWindow = Session()
        try await pausedWindow.load(project("My project"))
        precondition(pausedWindow.context?.workspaces.first?.state == "editing")
        let saved = try pausedWindow.context.unwrap().workspaces.first.unwrap()
        precondition(saved.checkpoint == input.id && saved.published)
        try await reopened.retryCopy(saved, on: paused, source: source)
        let edited = try Data(contentsOf: workspace.appending(path: "board"))
        precondition(edited == Data([4]))
        try await pausedWindow.prepareCheck()
        precondition(pausedWindow.context?.status.drafts.count == 1)
        precondition(pausedWindow.context?.workspaces.first?.unsettled != 0)
        try await reopened.decide(.pause(false), reason: "Resume.", on: paused)
        await session.reconcileAfterEditing()
        precondition(session.context?.workspaces.first?.saved == true)
        let updated = try await reopened.status()
        precondition(updated.drafts.count == 2)
        let tested = try updated.drafts.last.unwrap()
        let inspection = try await reopened.inspect(tested, previous: input)
        precondition(inspection.impact.contains { $0.path == "board" })
        precondition(inspection.provenance?.omitted == ["skip.txt"])
        let claims = try await reopened.claims(tested)
        precondition(claims == ["timing"])
        let assessment = try await reopened.assess(tested, claim: claims[0])
        precondition(assessment.baseline.observations.criterion == "unchecked")
        try await reopened.fork(input, proposal: "New option", to: root.appending(path: "Option"))
        let forked = try Data(contentsOf: root.appending(path: "Option/board"))
        precondition(forked == bytes)
        let output = root.appending(path: "Recovered")
        try await imported.restore(input, to: output)
        let copy = try Data(contentsOf: output.appending(path: "board"))
        precondition(copy == bytes)
        try Data([1]).write(to: output.appending(path: "board"))
        do {
            try await imported.restore(input, to: output)
            fatalError("Restore replaced an existing directory.")
        } catch {
            let unchanged = try Data(contentsOf: output.appending(path: "board"))
            precondition(unchanged == Data([1]))
        }
        let unchanged = try Data(contentsOf: source.appending(path: "board"))
        precondition(unchanged == bytes)
        let backup = root.appending(path: "Backup")
        try await imported.backup(to: backup)
        let recovered = project("Restored")
        try await recovered.recover(from: backup)
        let detached = try await recovered.workspaces()
        let restored = try await recovered.status()
        precondition(detached.isEmpty && restored.drafts.count == 3)

        let model = root.appending(path: "ETRA.app/Contents/Resources/etra.json")
        let data = try Data(contentsOf: model)
        let document = try JSONSerialization.jsonObject(with: data, options: .mutableContainers) as! NSMutableDictionary
        let checks = document["checks"] as! NSMutableDictionary
        let budget = checks["budget"] as! NSMutableDictionary
        budget["requires"] = ["plan"]
        func editModel() throws {
            try JSONSerialization.data(withJSONObject: document).write(to: workspace.appending(path: "etra.json"))
        }
        try editModel()
        try await session.prepareCheck()
        guard case .decide(.check(let latest, _)) = session.panel, let fresh = session.context?.status else {
            fatalError("Run Check did not select the newly saved proposal.")
        }
        precondition(latest.seq == 4 && latest == fresh.heads.first)
        let first = try await reopened.engineering(latest, previous: nil, on: fresh).checks["budget"].unwrap()
        precondition(first.criterion == "met" && first.support == "violated")
        precondition(first.modes["normal"]?.support == "violated")
        session.panel = nil
        checks.removeObject(forKey: "plan")
        try editModel()
        try await session.load(reopened, scan: .inspect)
        precondition(session.context?.status.drafts.count == 4)
        await session.reconcileAfterEditing()
        let second = try await reopened.overview()
        let follow = try await reopened.engineering(second.drafts.last.unwrap(), previous: latest, on: second)
        precondition(follow.checks["budget"]?.support == "unresolved")
        precondition(follow.checks["budget"]?.modes["normal"]?.support == "unresolved")
        let option = try await reopened.workspaces().first { $0.proposal == "New option" }.unwrap()
        try await imported.retryCopy(option, on: second, source: nil)
        precondition(second.draft(saved.checkpoint)?.seq == 1)
        precondition(second.heads.first(where: { $0.proposal == saved.proposal })?.seq == 5)
        try FileManager.default.moveItem(at: workspace, to: root.appending(path: "Moved"))
        try await session.prepareCheck()
        precondition(session.panel == nil && session.context?.workspaces.contains { $0.unsettled == nil } == true)
        let missing = try session.context.unwrap().workspaces.first { $0.proposal == "Original" }.unwrap()
        do {
            try await reopened.detach(saved)
            fatalError("A stale checkpoint detached the working copy.")
        } catch { }
        try await reopened.detach(missing)
        let remaining = try await reopened.workspaces()
        precondition(remaining.count == 1 && remaining.first?.proposal == option.proposal)
        let preserved = try Data(contentsOf: root.appending(path: "Moved/board"))
        precondition(preserved == Data([4]))
        let freshFolder = root.appending(path: "Clean copy")
        try await reopened.fork(input, proposal: "Clean copy", to: freshFolder)
        let clean = try await reopened.workspaces().first { $0.proposal == "Clean copy" }.unwrap()
        try await reopened.detach(clean)
        let cleanBytes = try Data(contentsOf: freshFolder.appending(path: "board"))
        let retained = try await reopened.overview()
        precondition(cleanBytes == bytes && retained.draft(clean.checkpoint) != nil)

        let sample = project("Sensor hub")
        try await sample.createSample()
        let quick = try await sample.overview()
        precondition(quick.checks.first?.verification == "pending" && quick.checks.first?.current == false)
        let start = try await sample.status()
        let agents = try await sample.agents()
        precondition(agents.protection == "advisory" && agents.delegations.isEmpty)
        let baseline = try start.selected.unwrap()
        let candidate = try start.drafts.last.unwrap()
        precondition(baseline != candidate && !start.concerns.isEmpty && !start.checks.isEmpty)
        let diff = try await sample.compare(baseline, candidate, on: start)
        precondition(diff.changes.map(\.path).contains("etra.json"))
        let report = try await sample.engineering(candidate, previous: baseline, on: start)
        precondition(report.checks["budget"]?.modes["normal"]?.max == "5.14")
        precondition(report.impact.contains { $0.path == ["load", "budget"] })
        try await sample.decide(.select(candidate), reason: "Explore this option.", on: start)
        do {
            try await sample.decide(.pause(true), reason: "Out of date.", on: start)
            fatalError("A stale view changed the project.")
        } catch {
            precondition(error.localizedDescription.contains("refresh_required"))
        }
        var state = try await sample.status()
        precondition(state.selected == candidate && !state.concerns.isEmpty && state.releases.isEmpty)
        try await sample.decide(.undo, reason: "Keep the first option.", on: state)
        state = try await sample.status()
        precondition(state.selected == baseline)
        for action in [Action.pause(true), .goal("  Revised goal.\n"), .goal(""), .undo,
                       .observe("A second measurement.", baseline)] {
            try await sample.decide(action, reason: "Owner review.", on: state)
            state = try await sample.status()
        }
        precondition(state.goal == "  Revised goal.\n" && state.paused)
        precondition(state.concerns.count == start.concerns.count + 1)
        for concern in state.concerns {
            try await sample.decide(.resolve(concern, "Fixture changed."), reason: "Repeat.", on: state)
            state = try await sample.status()
        }
        try await sample.decide(.check(baseline, "restore"), reason: "Verify the files.", on: state)
        state = try await sample.status()
        precondition(state.concerns.isEmpty && state.checks.last?.current == true)
    }
}

extension Optional {
    func unwrap() throws -> Wrapped {
        guard let value = self else { throw CocoaError(.fileReadCorruptFile) }
        return value
    }
}
