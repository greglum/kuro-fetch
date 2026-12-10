import Foundation
import Shelfwake
import SwiftUI

public struct ArchiveView: View {
    private let model: AppModel
    @Environment(\.kuroTheme) private var theme

    @State private var weeks: [ArchiveWeekSummary] = []
    @State private var loading: Bool = true
    @State private var loadSeq: Int = 0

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
                listSection
            }
            .padding(ShelfwakeSpacing.md)
            .frame(maxWidth: .infinity, alignment: .leading)
        }
        .background(theme.background)
        .task { await loadArchive() }
        .onChange(of: model.uiRevision) { _, _ in
            Task { await loadArchive() }
        }
        .onChange(of: model.weekStart) { _, _ in
            Task { await loadArchive() }
        }
    }

    private var headerSection: some View {
        HStack(alignment: .firstTextBaseline) {
            Text("Archive")
                .font(.title2.weight(.semibold))
                .foregroundStyle(theme.foreground)
            Spacer()
            Text(KuroFormatters.countLabel(weeks.count, "past week"))
                .font(.caption)
                .foregroundStyle(theme.mutedForeground)
                .monospacedDigit()
        }
    }

    @ViewBuilder
    private var listSection: some View {
        if loading && weeks.isEmpty {
            Text("Loading archive…")
                .font(.caption)
                .foregroundStyle(theme.mutedForeground)
                .padding(.vertical, ShelfwakeSpacing.sm)
        } else if weeks.isEmpty {
            VStack(spacing: ShelfwakeSpacing.xs) {
                KuroPupView(mood: .resting, width: 48)
                Text("No archived weeks before \(activeWeekStart).")
                    .font(.caption)
                    .foregroundStyle(theme.mutedForeground)
            }
            .frame(maxWidth: .infinity)
            .padding(ShelfwakeSpacing.lg)
            .background(theme.cardSurface, in: RoundedRectangle(cornerRadius: ShelfwakeRadius.lg, style: .continuous))
            .overlay(
                RoundedRectangle(cornerRadius: ShelfwakeRadius.lg, style: .continuous)
                    .stroke(theme.border, lineWidth: 1)
            )
        } else {
            LazyVStack(spacing: ShelfwakeSpacing.xs) {
                ForEach(weeks) { row in
                    archiveRow(row)
                }
            }
        }
    }

    private func archiveRow(_ row: ArchiveWeekSummary) -> some View {
        Button {
            Task { await model.openWeek(row.startDate) }
        } label: {
            ViewThatFits(in: .horizontal) {
                HStack(alignment: .center, spacing: ShelfwakeSpacing.sm) {
                    archiveRowSummary(row)
                    Spacer(minLength: ShelfwakeSpacing.xs)
                    archiveRowTrailing
                }
                VStack(alignment: .leading, spacing: ShelfwakeSpacing.xs) {
                    archiveRowSummary(row)
                    HStack {
                        Spacer(minLength: 0)
                        archiveRowTrailing
                    }
                }
            }
            .padding(theme.cardPadding)
            .frame(maxWidth: .infinity, alignment: .leading)
            .background(theme.cardSurface, in: RoundedRectangle(cornerRadius: ShelfwakeRadius.md, style: .continuous))
            .overlay(
                RoundedRectangle(cornerRadius: ShelfwakeRadius.md, style: .continuous)
                    .stroke(theme.border, lineWidth: 1)
            )
            .contentShape(RoundedRectangle(cornerRadius: ShelfwakeRadius.md, style: .continuous))
        }
        .buttonStyle(.plain)
        .accessibilityLabel("Open week of \(row.startDate)")
    }

    private func archiveRowSummary(_ row: ArchiveWeekSummary) -> some View {
        let trimmedIntention = row.intention.trimmingCharacters(in: .whitespacesAndNewlines)
        return VStack(alignment: .leading, spacing: 4) {
            HStack(spacing: 6) {
                Text(WeekDateHelpers.formatMonthDayRange(startIso: row.startDate))
                    .font(.subheadline.weight(.semibold))
                    .foregroundStyle(theme.foreground)
                Text("Week of \(row.startDate)")
                    .font(.caption)
                    .foregroundStyle(theme.mutedForeground)
                    .monospacedDigit()
            }

            if !trimmedIntention.isEmpty {
                Text(trimmedIntention)
                    .font(.caption)
                    .foregroundStyle(theme.mutedForeground)
                    .lineLimit(2)
            }

            HStack(spacing: ShelfwakeSpacing.sm) {
                Text("\(row.doneCount) done")
                Text("\(row.openCount) open")
                Text("\(KuroFormatters.formatMinutes(row.plannedMinutes)) planned")
            }
            .font(.caption)
            .foregroundStyle(theme.mutedForeground)
            .monospacedDigit()
        }
    }

    private var archiveRowTrailing: some View {
        HStack(spacing: 4) {
            Text("Open Week")
            Image(systemName: "chevron.right")
                .font(.caption2.weight(.semibold))
        }
        .font(.caption.weight(.medium))
        .foregroundStyle(theme.primary)
        .padding(.horizontal, 10)
        .padding(.vertical, 5)
        .background(theme.primarySoft, in: RoundedRectangle(cornerRadius: ShelfwakeRadius.sm, style: .continuous))
        .overlay(
            RoundedRectangle(cornerRadius: ShelfwakeRadius.sm, style: .continuous)
                .stroke(theme.primaryTintBorder, lineWidth: 1)
        )
    }

    private func loadArchive() async {
        loadSeq += 1
        let seq = loadSeq
        let ws = activeWeekStart
        guard !ws.isEmpty else { return }
        do {
            let list = try await model.store.listArchivedWeeks(currentWeekStart: ws)
            guard seq == loadSeq else { return }
            weeks = list
            loading = false
        } catch {
            guard seq == loadSeq else { return }
            loading = false
            model.showNotice(error.localizedDescription)
        }
    }
}
