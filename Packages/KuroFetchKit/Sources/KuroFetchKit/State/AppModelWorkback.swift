import Foundation

public extension AppModel {
    private var defaultWorkbackDeadline: String {
        weekStart.isEmpty ? "" : WeekDateHelpers.addDays(weekStart, 11)
    }

    func loadWorkbackPlans() async {
        do {
            let list = try await store.listWorkbackPlans()
            workback.plans = list
            if !workback.dirty {
                if let activeId = workback.activeId, let match = list.first(where: { $0.id == activeId }) {
                    applySavedWorkbackPlan(match, preserveNewDep: true)
                } else if workback.activeId == nil, let first = list.first {
                    applySavedWorkbackPlan(first)
                } else if workback.activeId != nil, let first = list.first {
                    applySavedWorkbackPlan(first)
                } else {
                    if workback.activeId != nil {
                        workback.activeId = nil
                        workback.planName = ""
                        workback.tasks = []
                        workback.computed = nil
                        workback.loadedUpdatedAt = nil
                    }
                    if workback.anchorDate.isEmpty {
                        workback.anchorDate = defaultWorkbackDeadline
                    }
                }
            } else if workback.anchorDate.isEmpty {
                workback.anchorDate = defaultWorkbackDeadline
            }
            lastSyncedWorkbackRevision = uiRevision
            await recomputeWorkback()
        } catch {
            showNotice(error.localizedDescription)
        }
    }

    func syncWorkbackOnRevisionChange() async {
        guard uiRevision != lastSyncedWorkbackRevision else { return }
        lastSyncedWorkbackRevision = uiRevision
        do {
            let list = try await store.listWorkbackPlans()
            workback.plans = list
            if !workback.dirty, let id = workback.activeId, let match = list.first(where: { $0.id == id }) {
                applySavedWorkbackPlan(match, preserveNewDep: true)
            }
            await recomputeWorkback()
        } catch {
            // Keep existing draft on background sync failure.
        }
    }

    func applySavedWorkbackPlan(_ plan: SavedWorkbackPlan, preserveNewDep: Bool = false) {
        workbackEditSeq += 1
        workback.activeId = plan.id
        workback.planName = plan.name
        workback.mode = plan.mode
        workback.anchorDate = plan.anchorDate
        workback.holidaysRaw = plan.holidayDates.joined(separator: ", ")
        if !(preserveNewDep && plan.steps.contains(where: { $0.stepKey == workback.newDep })) {
            workback.newDep = ""
        }
        workback.dirty = false
        workback.loadedUpdatedAt = plan.updatedAt
        workback.tasks = plan.steps.map {
            WorkbackTaskInput(id: $0.stepKey, name: $0.name, estimateHours: $0.estimateHours, dependsOn: $0.dependsOn)
        }
    }

    func selectWorkbackPlan(_ plan: SavedWorkbackPlan) async {
        applySavedWorkbackPlan(plan)
        await recomputeWorkback()
    }

    func newWorkbackPlan() async {
        workbackEditSeq += 1
        workback.activeId = nil
        workback.planName = ""
        workback.mode = "workback"
        workback.anchorDate = defaultWorkbackDeadline
        workback.holidaysRaw = ""
        workback.newDep = ""
        workback.dirty = false
        workback.loadedUpdatedAt = nil
        workback.tasks = []
        workback.computed = nil
        await recomputeWorkback()
    }

    func recomputeWorkback() async {
        guard !workback.anchorDate.isEmpty, !workback.tasks.isEmpty else {
            workback.computed = nil
            return
        }
        let snapshotTasks = workback.tasks
        let anchor = workback.anchorDate
        let mode = workback.mode
        let holidays = workback.holidayDates
        let planId = workback.activeId
        let revAtStart = uiRevision
        do {
            let plan = try await store.planWorkback(
                tasks: snapshotTasks,
                anchorDate: anchor,
                mode: mode,
                holidayDates: holidays,
                planId: planId
            )
            if workback.anchorDate == anchor && workback.mode == mode && workback.tasks == snapshotTasks && workback.holidayDates == holidays && workback.activeId == planId && uiRevision == revAtStart {
                workback.computed = plan
            }
        } catch {
            workback.computed = nil
            showNotice(error.localizedDescription)
        }
    }

    func markWorkbackDirty() {
        workbackEditSeq += 1
        workback.dirty = true
    }

    func addWorkbackTask() async {
        let clean = workback.newName.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !clean.isEmpty else { return }
        let trimmedHours = workback.newHours.trimmingCharacters(in: .whitespacesAndNewlines)
        let hrs: Int64
        if trimmedHours.isEmpty {
            hrs = 1
        } else if let parsed = Double(trimmedHours), parsed.isFinite, parsed >= 0.5, parsed <= 999 {
            hrs = Int64(max(1, min(999, Int(parsed.rounded()))))
        } else {
            showNotice("Estimate hours must be a number between 1 and 999")
            return
        }
        let validDep = workback.tasks.contains(where: { $0.id == workback.newDep }) ? workback.newDep : ""
        workbackTaskSeq += 1
        let id = "t-\(Int64(Date().timeIntervalSince1970 * 1000))-\(workbackTaskSeq)"
        workback.tasks.append(
            WorkbackTaskInput(
                id: id,
                name: clean,
                estimateHours: hrs,
                dependsOn: validDep.isEmpty ? [] : [validDep]
            )
        )
        markWorkbackDirty()
        workback.newName = ""
        workback.newHours = "4"
        workback.newDep = id
        await recomputeWorkback()
    }

    func removeWorkbackTask(id: String) async {
        workback.tasks = workback.tasks
            .filter { $0.id != id }
            .map { task in
                var copy = task
                copy.dependsOn.removeAll { $0 == id }
                return copy
            }
        markWorkbackDirty()
        if workback.newDep == id {
            workback.newDep = ""
        }
        await recomputeWorkback()
    }

    func updateWorkbackTaskHours(id: String, hours: Int64) async {
        let safe = max(1, hours)
        guard let idx = workback.tasks.firstIndex(where: { $0.id == id }) else { return }
        workback.tasks[idx].estimateHours = safe
        markWorkbackDirty()
        await recomputeWorkback()
    }

    func updateWorkbackTaskDep(id: String, depId: String) async {
        guard let idx = workback.tasks.firstIndex(where: { $0.id == id }) else { return }
        let rest = workback.tasks[idx].dependsOn.dropFirst().filter { $0 != depId }
        workback.tasks[idx].dependsOn = depId.isEmpty ? Array(rest) : [depId] + Array(rest)
        markWorkbackDirty()
        await recomputeWorkback()
    }

    func toggleWorkbackTaskDep(id: String, depId: String) async {
        guard let idx = workback.tasks.firstIndex(where: { $0.id == id }), !depId.isEmpty else { return }
        var deps = workback.tasks[idx].dependsOn
        if deps.contains(depId) {
            deps.removeAll { $0 == depId }
        } else {
            guard !Self.wouldCreateWorkbackCycle(taskId: id, candidateDepId: depId, tasks: workback.tasks) else {
                showNotice("That order creates a loop between steps")
                return
            }
            deps.append(depId)
        }
        workback.tasks[idx].dependsOn = deps
        markWorkbackDirty()
        await recomputeWorkback()
    }

    func renameWorkbackTask(id: String, name: String) async {
        let clean = name.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !clean.isEmpty, let idx = workback.tasks.firstIndex(where: { $0.id == id }) else { return }
        guard workback.tasks[idx].name != clean else { return }
        workback.tasks[idx].name = clean
        markWorkbackDirty()
        await recomputeWorkback()
    }

    func importWorkbackFromObsidian(relativePath: String) async {
        guard !workback.busy else { return }
        workback.busy = true
        defer { workback.busy = false }
        do {
            let steps = try await store.scanObsidianOutline(relPath: relativePath, vaultDirOverride: nil)
            guard !steps.isEmpty else {
                showNotice("No checklist steps found in \(relativePath)")
                return
            }
            workback.tasks = steps
            if workback.planName.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty || workback.planName == "Untitled Plan" {
                let stem = URL(fileURLWithPath: relativePath).deletingPathExtension().lastPathComponent
                if !stem.isEmpty { workback.planName = stem }
            }
            markWorkbackDirty()
            await recomputeWorkback()
            showNotice("Imported \(KuroFormatters.countLabel(steps.count, "step")) from \(relativePath)")
        } catch {
            showNotice(error.localizedDescription)
        }
    }

    func pickAndImportObsidianOutline() async {
        guard let dir = week?.settings.obsidianDir?.trimmingCharacters(in: .whitespacesAndNewlines), !dir.isEmpty else {
            showNotice("Configure an Obsidian folder in Settings first")
            return
        }
        guard let picker = onPickObsidianOutlineFile else {
            showNotice("Obsidian file picker runs inside the Kuro Fetch desktop app")
            return
        }
        do {
            if let rel = try await picker(dir) {
                await importWorkbackFromObsidian(relativePath: rel)
            }
        } catch {
            showNotice(error.localizedDescription)
        }
    }

    static func wouldCreateWorkbackCycle(
        taskId: String,
        candidateDepId: String,
        tasks: [WorkbackTaskInput]
    ) -> Bool {
        guard !candidateDepId.isEmpty else { return false }
        if candidateDepId == taskId { return true }
        let depsById = Dictionary(uniqueKeysWithValues: tasks.map { ($0.id, $0.dependsOn) })
        var visited: Set<String> = []
        var queue: [String] = [candidateDepId]
        while !queue.isEmpty {
            let cur = queue.removeFirst()
            if cur == taskId { return true }
            guard visited.insert(cur).inserted else { continue }
            for next in depsById[cur] ?? [] where !visited.contains(next) {
                queue.append(next)
            }
        }
        return false
    }

    func persistCurrentWorkbackPlan() async -> SavedWorkbackPlan? {
        guard !workback.busy else { return nil }
        workback.busy = true
        defer { workback.busy = false }
        return await saveWorkbackInternal()
    }

    func scheduleWorkbackToWeek() async {
        guard !workback.busy else { return }
        workback.busy = true
        defer { workback.busy = false }
        let planId: String?
        if let activeId = workback.activeId, !workback.dirty {
            planId = activeId
        } else {
            planId = (await saveWorkbackInternal())?.id
        }
        guard let planId else { return }
        let seqAtStart = workbackEditSeq
        do {
            let res = try await store.scheduleWorkbackPlan(planId: planId)
            workback.plans = workback.plans.map { $0.id == res.plan.id ? res.plan : $0 }
            if workbackEditSeq == seqAtStart {
                applySavedWorkbackPlan(res.plan)
            } else if workback.activeId == res.plan.id {
                workback.loadedUpdatedAt = res.plan.updatedAt
            }
            if !weekStart.isEmpty {
                try await refresh(targetStart: weekStart)
            }
            await recomputeWorkback()
            let msg = res.createdBlockIds.isEmpty
                ? "All plan steps are already scheduled"
                : "Scheduled \(KuroFormatters.countLabel(res.createdBlockIds.count, "step")) onto the week"
            showNotice(msg)
        } catch {
            showNotice(error.localizedDescription)
        }
    }

    func deleteWorkbackPlan() async {
        guard !workback.busy, let activeId = workback.activeId else { return }
        workback.busy = true
        defer { workback.busy = false }
        do {
            try await store.deleteWorkbackPlan(planId: activeId)
            let list = try await store.listWorkbackPlans()
            workback.plans = list
            if let first = list.first {
                applySavedWorkbackPlan(first)
                await recomputeWorkback()
            } else {
                await newWorkbackPlan()
            }
            showNotice("Deleted workback plan")
        } catch {
            showNotice(error.localizedDescription)
        }
    }

    private func saveWorkbackInternal() async -> SavedWorkbackPlan? {
        let trimmedName = workback.planName.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmedName.isEmpty, !workback.anchorDate.isEmpty, !workback.tasks.isEmpty else {
            showNotice("Enter a plan name, due date, and at least one step")
            return nil
        }
        let seqAtStart = workbackEditSeq
        let idAtStart = workback.activeId
        do {
            let saved = try await store.saveWorkbackPlan(
                SaveWorkbackPlanInput(
                    id: workback.activeId,
                    name: trimmedName,
                    anchorDate: workback.anchorDate,
                    mode: workback.mode,
                    holidayDates: workback.holidayDates,
                    steps: workback.tasks,
                    expectedUpdatedAt: workback.activeId != nil ? workback.loadedUpdatedAt : nil
                )
            )
            let list = try await store.listWorkbackPlans()
            workback.plans = list
            if workbackEditSeq == seqAtStart {
                applySavedWorkbackPlan(list.first(where: { $0.id == saved.id }) ?? saved)
            } else if workback.activeId == idAtStart || workback.activeId == saved.id {
                workback.activeId = saved.id
                workback.loadedUpdatedAt = saved.updatedAt
            }
            await recomputeWorkback()
            showNotice("Saved workback plan \"\(saved.name)\"")
            return saved
        } catch {
            showNotice(error.localizedDescription)
            return nil
        }
    }
}
