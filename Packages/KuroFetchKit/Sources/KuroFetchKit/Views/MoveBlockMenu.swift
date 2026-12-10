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
        let capMins = week.settings.dayHours * 60
        let freeMins = capMins - bucket.plannedMinutes
        let capText: String
        if freeMins > 0 {
            capText = "\(KuroFormatters.formatMinutes(freeMins)) free"
        } else if freeMins == 0 {
            capText = "Full"
        } else {
            capText = "\(KuroFormatters.formatMinutes(-freeMins)) over"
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
                    let moved = await model.moveBlock(blockId: block.id, targetDay: targetDay)
                    if moved && model.activeView == .today && targetDay != model.todayDayKey {
                        model.showNotice("Moved to \(targetDay.label)")
                    }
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
