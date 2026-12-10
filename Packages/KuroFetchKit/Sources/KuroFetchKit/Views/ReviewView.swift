import Foundation
import Shelfwake
import SwiftUI

public struct ReviewView: View {
    private let model: AppModel
    @Environment(\.kuroTheme) private var theme

    @State private var balance: [GoalBalanceRow] = []
    @State private var staleItems: [StaleItem] = []
    @State private var digest: String = ""
    @State private var loading: Bool = true
    @State private var loadSeq: Int = 0
    @State private var fromDay: DayKey = .mon
    @State private var toDay: DayKey = .tue
    @State private var didInitCloseDays: Bool = false
    @State private var closePlan: CloseDayPlan?
    @State private var closeBusy: Bool = false

    public init(model: AppModel) {
        self.model = model
    }

    private var activeWeekStart: String {
        model.weekStart.isEmpty ? model.store.currentWeekStartDate() : model.weekStart
    }

    public var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: ShelfwakeSpacing.sm) {
                headerSection
                summaryStrip
                ReviewReflectionSection(model: model)
                if let week = model.week {
                    ReviewTriageSection(model: model, week: week)
                }
                staleItemsSection
                closeDaySection
                goalBalanceSection
                digestSection
            }
            .padding(ShelfwakeSpacing.md)
            .frame(maxWidth: .infinity, alignment: .leading)
        }
        .background(theme.background)
        .task {
            if !didInitCloseDays {
                fromDay = model.todayDayKey
                toDay = model.todayDayKey.nextDay
                didInitCloseDays = true
            }
            await loadReviewData()
        }
        .onChange(of: model.uiRevision) { _, _ in Task { await loadReviewData() } }
        .onChange(of: model.weekStart) { _, _ in
            closePlan = nil
            Task { await loadReviewData() }
        }
    }

    private var headerSection: some View {
        let title = VStack(alignment: .leading, spacing: 2) {
            Text("Weekly Review")
                .font(.title2.weight(.semibold))
                .foregroundStyle(theme.foreground)
            Text(WeekDateHelpers.formatMonthDayRange(startIso: activeWeekStart))
                .font(.caption)
                .foregroundStyle(theme.mutedForeground)
        }
        let reviewed = model.week?.reviewed ?? false
        let reviewToggleBtn = Button(reviewed ? "Reviewed ✓" : "Mark Reviewed") {
            Task { await model.setWeekReviewed(!reviewed) }
        }
        .buttonStyle(.bordered)
        .controlSize(.small)
        .tint(reviewed ? theme.success : theme.primary)
        .disabled(model.week == nil)
        .accessibilityLabel(reviewed ? "Mark week unreviewed" : "Mark week reviewed")

        let exportBtn = Button("Export Review") { Task { await model.exportReview() } }
            .buttonStyle(.bordered)
            .controlSize(.small)

        let actionRow = HStack(spacing: ShelfwakeSpacing.xs) {
            reviewToggleBtn
            exportBtn
        }

        return ViewThatFits(in: .horizontal) {
            HStack(alignment: .center, spacing: ShelfwakeSpacing.sm) {
                title; Spacer(minLength: ShelfwakeSpacing.sm); actionRow
            }
            VStack(alignment: .leading, spacing: ShelfwakeSpacing.xs) { title; actionRow }
        }
    }

    @ViewBuilder
    private var summaryStrip: some View {
        if let week = model.week {
            let total = KuroFormatters.saturatingAdd(week.totalDone, week.totalOpen)
            let fraction = total > 0 ? Double(week.totalDone) / Double(total) : 0
            let counts = HStack(spacing: 4) {
                Text("\(week.totalDone)/\(total)").fontWeight(.semibold).foregroundStyle(theme.foreground)
                Text("tasks done").foregroundStyle(theme.mutedForeground)
            }.font(.caption).monospacedDigit()

            let bar = GeometryReader { geo in
                ZStack(alignment: .leading) {
                    Capsule().fill(theme.panel)
                    Capsule().fill(theme.primary).frame(width: max(0, geo.size.width * min(1, max(0, fraction))))
                }
            }.frame(height: 6).frame(minWidth: 48, maxWidth: 160)

            let cap = Text("\(KuroFormatters.formatMinutes(week.totalPlannedMinutes)) planned / \(KuroFormatters.formatMinutes(week.weekCapacityMinutes)) capacity")
                .font(.caption).foregroundStyle(theme.mutedForeground).monospacedDigit()

            ViewThatFits(in: .horizontal) {
                HStack(spacing: ShelfwakeSpacing.sm) { counts; bar; cap }
                VStack(alignment: .leading, spacing: ShelfwakeSpacing.xs) {
                    HStack(spacing: ShelfwakeSpacing.sm) { counts; Spacer(minLength: 0); cap }
                    bar
                }
            }
            .padding(.horizontal, ShelfwakeSpacing.sm)
            .padding(.vertical, ShelfwakeSpacing.xs)
            .background(theme.cardSurface, in: RoundedRectangle(cornerRadius: ShelfwakeRadius.md, style: .continuous))
            .overlay(RoundedRectangle(cornerRadius: ShelfwakeRadius.md, style: .continuous).stroke(theme.border, lineWidth: 1))
        }
    }

    private var goalBalanceSection: some View {
        let summary = KuroFormatters.goalBalanceSummary(balance)
        let totalMins = summary.totalMinutes
        let maxRowMins = summary.maxRowMinutes
        return VStack(alignment: .leading, spacing: ShelfwakeSpacing.sm) {
            HStack {
                Text("Goal Balance").font(.headline).foregroundStyle(theme.foreground)
                Spacer()
                Text("\(KuroFormatters.formatMinutes(totalMins)) allocated")
                    .font(.caption).foregroundStyle(theme.mutedForeground).monospacedDigit()
            }
            if balance.isEmpty {
                Text(loading ? "Loading goal balance…" : "No active goals tracked.")
                    .font(.caption).foregroundStyle(theme.mutedForeground)
            } else {
                VStack(alignment: .leading, spacing: ShelfwakeSpacing.xs) {
                    ForEach(balance) { row in goalBalanceRow(row, maxMinutes: maxRowMins) }
                }
            }
        }
        .reviewCard(theme)
    }

    private func goalBalanceRow(_ row: GoalBalanceRow, maxMinutes: Int64) -> some View {
        let color = theme.goalColor(hue: row.hue)
        let rowTotal = KuroFormatters.saturatingAdd(max(0, row.doneMinutes), max(0, row.openMinutes))
        let doneFrac = min(1, max(0, Double(row.doneMinutes) / Double(maxMinutes)))
        let openFrac = min(1 - doneFrac, max(0, Double(row.openMinutes) / Double(maxMinutes)))

        let title = HStack(spacing: 6) {
            Circle().fill(color).frame(width: 10, height: 10)
            Text(row.goalName).font(.subheadline.weight(.medium)).foregroundStyle(theme.foreground)
            if rowTotal == 0 {
                Text("Neglected")
                    .font(.caption2.weight(.semibold)).foregroundStyle(theme.warning)
                    .padding(.horizontal, 6).padding(.vertical, 1)
                    .background(theme.warningSoft, in: Capsule())
            }
        }
        let stats = Text("\(KuroFormatters.formatMinutes(row.doneMinutes)) done · \(KuroFormatters.formatMinutes(row.openMinutes)) open (\(row.doneCount)/\(KuroFormatters.saturatingAdd(row.doneCount, row.openCount)))")
            .font(.caption).foregroundStyle(theme.mutedForeground).monospacedDigit()

        return VStack(alignment: .leading, spacing: 4) {
            ViewThatFits(in: .horizontal) {
                HStack(spacing: ShelfwakeSpacing.xs) { title; Spacer(minLength: ShelfwakeSpacing.xs); stats }
                VStack(alignment: .leading, spacing: 2) { title; stats }
            }
            GeometryReader { geo in
                let w = max(1, geo.size.width)
                ZStack(alignment: .leading) {
                    Capsule().fill(theme.panel)
                    HStack(spacing: 0) {
                        if doneFrac > 0 { Rectangle().fill(color).frame(width: w * doneFrac) }
                        if openFrac > 0 { Rectangle().fill(color.opacity(0.35)).frame(width: w * openFrac) }
                    }
                    .clipShape(Capsule())
                }
            }
            .frame(height: 8)
        }
        .padding(.vertical, 2)
    }

    private var staleItemsSection: some View {
        VStack(alignment: .leading, spacing: ShelfwakeSpacing.sm) {
            HStack {
                Text("Tasks Put Off (2+ times)").font(.headline).foregroundStyle(theme.foreground)
                Spacer()
                Text(KuroFormatters.countLabel(staleItems.count, "task"))
                    .font(.caption).foregroundStyle(theme.mutedForeground).monospacedDigit()
            }
            if staleItems.isEmpty {
                VStack(spacing: ShelfwakeSpacing.xs) {
                    KuroPupView(mood: .happy, width: 44)
                    Text("No tasks have been moved forward more than once.").font(.caption).foregroundStyle(theme.mutedForeground)
                }
                .frame(maxWidth: .infinity)
                .padding(.vertical, ShelfwakeSpacing.sm)
            } else {
                VStack(spacing: ShelfwakeSpacing.xs) {
                    ForEach(staleItems) { staleItemRow($0) }
                }
            }
        }
        .reviewCard(theme)
    }

    private var closeDaySection: some View {
        let planMatches = closePlan.map {
            $0.weekStart == activeWeekStart && $0.fromDay == fromDay && $0.toDay == toDay
        } ?? false
        let controls = ViewThatFits(in: .horizontal) {
            HStack(spacing: ShelfwakeSpacing.sm) {
                closeDayPickers
                closeDayButtons(planMatches: planMatches)
            }
            VStack(alignment: .leading, spacing: ShelfwakeSpacing.xs) {
                closeDayPickers
                closeDayButtons(planMatches: planMatches)
            }
        }
        return VStack(alignment: .leading, spacing: ShelfwakeSpacing.sm) {
            HStack {
                Text("Move Unfinished Tasks").font(.headline).foregroundStyle(theme.foreground)
                Spacer()
                Text("Move unfinished tasks to another day")
                    .font(.caption).foregroundStyle(theme.mutedForeground)
            }
            controls
            if let plan = closePlan, planMatches {
                Text(
                    plan.openBlockIds.isEmpty
                        ? "No unfinished tasks in \(plan.fromDay.label)."
                        : "Will move \(KuroFormatters.countLabel(plan.openBlockIds.count, "unfinished task")) from \(plan.fromDay.label) to \(plan.toDay.label): \(plan.openTitles.map { KuroMarkdownParser.plainText(from: $0) }.joined(separator: ", "))"
                )
                .font(.caption)
                .foregroundStyle(theme.mutedForeground)
            }
        }
        .reviewCard(theme)
    }

    private var closeDayPickers: some View {
        HStack(spacing: ShelfwakeSpacing.sm) {
            Picker("From", selection: $fromDay) {
                ForEach(DayKey.all) { day in Text(day.label).tag(day) }
            }
            .frame(maxWidth: 160)
            .onChange(of: fromDay) { _, _ in closePlan = nil }

            Picker("To", selection: $toDay) {
                ForEach(DayKey.all) { day in Text(day.label).tag(day) }
            }
            .frame(maxWidth: 160)
            .onChange(of: toDay) { _, _ in closePlan = nil }
        }
    }

    private func closeDayButtons(planMatches: Bool) -> some View {
        let canConfirm = planMatches && !(closePlan?.openBlockIds.isEmpty ?? true)
        return HStack(spacing: ShelfwakeSpacing.xs) {
            Button("Preview") { Task { await runCloseDay(apply: false) } }
                .buttonStyle(.bordered).controlSize(.small)
                .disabled(closeBusy || fromDay == toDay)
            Button("Confirm Move") { Task { await runCloseDay(apply: true) } }
                .buttonStyle(.borderedProminent).controlSize(.small)
                .tint(theme.primary)
                .disabled(closeBusy || fromDay == toDay || !canConfirm)
        }
    }

    private func runCloseDay(apply: Bool) async {
        guard !closeBusy, fromDay != toDay, !activeWeekStart.isEmpty else { return }
        closeBusy = true
        defer { closeBusy = false }
        do {
            let res = try await model.store.closeDay(
                weekStart: activeWeekStart,
                fromDay: fromDay,
                toDay: toDay,
                blockIds: apply ? closePlan?.openBlockIds : nil
            )
            if apply {
                closePlan = nil
                try await model.refresh(targetStart: activeWeekStart)
                model.showNotice("Moved \(KuroFormatters.countLabel(res.openBlockIds.count, "open task")) to \(toDay.label)")
            } else {
                closePlan = res
            }
        } catch {
            model.showNotice(error.localizedDescription)
        }
    }

    private func staleItemRow(_ item: StaleItem) -> some View {
        let info = VStack(alignment: .leading, spacing: 4) {
            KuroInlineMarkdownText(item.textMd, onOpenURL: model.openSafeURL)
            HStack(spacing: 6) {
                Text("Moved \(item.carries)×")
                    .font(.caption2.weight(.semibold)).foregroundStyle(theme.warning)
                    .padding(.horizontal, 6).padding(.vertical, 2)
                    .background(theme.warningSoft, in: Capsule()).monospacedDigit()
                Text(staleDateLabel(weekStart: item.weekStart, dayKey: item.dayKey))
                    .font(.caption).foregroundStyle(theme.mutedForeground)
                if let mins = item.minutes {
                    Text(KuroFormatters.formatMinutes(mins))
                        .font(.caption).foregroundStyle(theme.mutedForeground).monospacedDigit()
                }
            }
        }
        let itemTitle = KuroMarkdownParser.plainText(from: item.textMd)
        let actions = HStack(spacing: 6) {
            Button("Move to Today") { Task { await model.moveToToday(blockId: item.blockId) } }
                .buttonStyle(.bordered).controlSize(.small)
                .accessibilityLabel("Move \(itemTitle) to Today")
            Button("Send to Backlog") { Task { await model.sendToBacklog(blockId: item.blockId) } }
                .buttonStyle(.bordered).controlSize(.small)
                .accessibilityLabel("Send \(itemTitle) to Backlog")
            Button(role: .destructive) { Task { await model.deleteBlock(blockId: item.blockId) } } label: {
                Image(systemName: "trash").foregroundStyle(theme.danger)
            }
            .buttonStyle(.borderless)
            .accessibilityLabel("Delete \(itemTitle)")
        }

        return ViewThatFits(in: .horizontal) {
            HStack(alignment: .center, spacing: ShelfwakeSpacing.sm) {
                info; Spacer(minLength: ShelfwakeSpacing.xs); actions
            }
            VStack(alignment: .leading, spacing: ShelfwakeSpacing.xs) { info; actions }
        }
        .padding(ShelfwakeSpacing.sm)
        .background(theme.elevated, in: RoundedRectangle(cornerRadius: ShelfwakeRadius.md, style: .continuous))
        .overlay(RoundedRectangle(cornerRadius: ShelfwakeRadius.md, style: .continuous).stroke(theme.border, lineWidth: 1))
    }

    private var digestSection: some View {
        let lines = digest.split(separator: "\n", omittingEmptySubsequences: false).map(String.init)
        return VStack(alignment: .leading, spacing: ShelfwakeSpacing.sm) {
            HStack {
                Text("Weekly Summary").font(.headline).foregroundStyle(theme.foreground)
                Spacer()
                Button("Copy") {
                    KuroClipboard.copy(digest)
                    model.showNotice("Copied weekly summary to clipboard")
                }
                .buttonStyle(.bordered).controlSize(.small)
                .disabled(digest.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty)
            }
            if digest.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty {
                Text(loading ? "Generating summary…" : "No completed or planned notes recorded for this week.")
                    .font(.caption).foregroundStyle(theme.mutedForeground)
            } else {
                VStack(alignment: .leading, spacing: 6) {
                    ForEach(Array(lines.enumerated()), id: \.offset) { _, line in digestLineView(line) }
                }
                .textSelection(.enabled)
            }
        }
        .reviewCard(theme)
    }

    @ViewBuilder
    private func digestLineView(_ raw: String) -> some View {
        let trimmed = raw.trimmingCharacters(in: .whitespaces)
        if trimmed.isEmpty {
            Spacer().frame(height: 2)
        } else if trimmed.hasPrefix("### ") {
            KuroInlineMarkdownText(String(trimmed.dropFirst(4)), fontSize: 13, onOpenURL: model.openSafeURL)
                .fontWeight(.semibold).padding(.top, 1)
        } else if trimmed.hasPrefix("## ") {
            KuroInlineMarkdownText(String(trimmed.dropFirst(3)), fontSize: 14, onOpenURL: model.openSafeURL)
                .fontWeight(.semibold).padding(.top, 2)
        } else if trimmed.hasPrefix("# ") {
            KuroInlineMarkdownText(String(trimmed.dropFirst(2)), fontSize: 15, onOpenURL: model.openSafeURL)
                .fontWeight(.bold)
        } else if trimmed.hasPrefix("- ") || trimmed.hasPrefix("* ") {
            HStack(alignment: .top, spacing: 6) {
                Text("•").font(.caption).foregroundStyle(theme.mutedForeground).padding(.top, 2)
                KuroInlineMarkdownText(String(trimmed.dropFirst(2)), onOpenURL: model.openSafeURL)
            }
        } else {
            KuroInlineMarkdownText(trimmed, onOpenURL: model.openSafeURL)
        }
    }

    private func staleDateLabel(weekStart: String, dayKey: DayKey) -> String {
        if let dateIso = WeekDateHelpers.dateIso(weekStart: weekStart, dayKey: dayKey), dayKey != .weekend {
            return "\(WeekDateHelpers.formatShortDate(dateIso)) · \(dayKey.label)"
        }
        return "Week of \(WeekDateHelpers.formatShortDate(weekStart)) · \(dayKey.label)"
    }

    private func loadReviewData() async {
        loadSeq += 1
        let seq = loadSeq
        let ws = activeWeekStart
        guard !ws.isEmpty else { return }
        do {
            async let balReq = model.store.goalBalance(weekStart: ws)
            async let staleReq = model.store.getStaleItems(minCarries: 2)
            async let digReq = model.store.mineWeekDigest(weekStart: ws)
            let (b, s, d) = try await (balReq, staleReq, digReq)
            guard seq == loadSeq else { return }
            balance = b
            staleItems = s
            digest = d
            loading = false
        } catch {
            guard seq == loadSeq else { return }
            loading = false
            model.showNotice(error.localizedDescription)
        }
    }
}

private extension View {
    func reviewCard(_ theme: KuroTheme) -> some View {
        self
            .padding(theme.cardPadding)
            .background(theme.cardSurface, in: RoundedRectangle(cornerRadius: ShelfwakeRadius.lg, style: .continuous))
            .overlay(RoundedRectangle(cornerRadius: ShelfwakeRadius.lg, style: .continuous).stroke(theme.border, lineWidth: 1))
    }
}
