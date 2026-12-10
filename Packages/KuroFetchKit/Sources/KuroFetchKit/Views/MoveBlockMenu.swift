import Foundation
import Shelfwake
import SwiftUI

public enum MoveBlockCapacity {
    public static func destinationLabel(
        for dayKey: DayKey,
        week: WeekView?,
        todayIso: String
    ) -> String {
        guard let week else { return dayKey.label }
        let bucket = week.bucket(for: dayKey)
        if dayKey == .notes {
            return dayKey.cardLabel
        }
        if dayKey == .weekend {
            let sat = WeekDateHelpers.formatShortDate(WeekDateHelpers.addDays(week.startDate, 5))
            let sun = WeekDateHelpers.formatShortDate(WeekDateHelpers.addDays(week.startDate, 6))
            return "Weekend (\(sat)–\(sun))"
        }
        let dateIso = WeekDateHelpers.dateIso(weekStart: week.startDate, dayKey: dayKey)
        let shortDate = dateIso.map { WeekDateHelpers.formatShortDate($0) } ?? dayKey.shortLabel
        let capMins = KuroFormatters.saturatingMultiply(week.settings.dayHours, 60)
        let capText: String
        if capMins > bucket.plannedMinutes {
            let freeMins = KuroFormatters.saturatingSubtract(capMins, bucket.plannedMinutes)
            capText = "\(KuroFormatters.formatMinutes(freeMins)) free"
        } else if capMins == bucket.plannedMinutes {
            capText = "Full"
        } else {
            let overMins = KuroFormatters.saturatingSubtract(bucket.plannedMinutes, capMins)
            capText = "\(KuroFormatters.formatMinutes(overMins)) over"
        }
        let todayTag = (dateIso == todayIso) ? " · Today" : ""
        return "\(dayKey.shortLabel) \(shortDate)\(todayTag) · \(capText)"
    }
}

public struct MoveBlockMenuContent: View {
    public let model: AppModel
    public let block: KuroBlock
    public let includeBacklog: Bool

    public init(model: AppModel, block: KuroBlock, includeBacklog: Bool = true) {
        self.model = model
        self.block = block
        self.includeBacklog = includeBacklog
    }

    public var body: some View {
        ForEach(DayKey.all) { targetDay in
            let label = MoveBlockCapacity.destinationLabel(
                for: targetDay,
                week: model.week,
                todayIso: model.todayIso
            )
            Button {
                Task {
                    let toast = (model.activeView == .today && targetDay != model.todayDayKey)
                        ? "Moved to \(targetDay.label)"
                        : nil
                    await model.moveBlock(blockId: block.id, targetDay: targetDay, toast: toast)
                }
            } label: {
                if targetDay == block.dayKey {
                    Label(label, systemImage: "checkmark")
                } else {
                    Text(label)
                }
            }
            .disabled(targetDay == block.dayKey)
        }

        Divider()

        Button {
            Task { await model.moveBlockToNextWeek(blockId: block.id) }
        } label: {
            Label("Next Week (Mon)", systemImage: "arrow.right.to.line")
        }

        if includeBacklog {
            Button {
                Task { await model.sendToBacklog(blockId: block.id) }
            } label: {
                Label("Send to Backlog", systemImage: "archivebox")
            }
        }
    }
}
