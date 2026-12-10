import Shelfwake
import SwiftUI

struct KuroCapacityBar: View {
    @Environment(\.kuroTheme) private var theme

    let meetingMins: Int64
    let taskMins: Int64
    let capMins: Int64
    let overloaded: Bool
    let accessibilityLabel: String

    var body: some View {
        let cap = max(Double(capMins), 1)
        let meetFrac = min(1.0, Double(meetingMins) / cap)
        let taskFrac = min(max(0, 1.0 - meetFrac), Double(taskMins) / cap)

        GeometryReader { geo in
            ZStack(alignment: .leading) {
                Capsule().fill(theme.muted)
                HStack(spacing: 1.5) {
                    if meetFrac > 0 {
                        Capsule()
                            .fill(theme.accent)
                            .frame(width: max(3, geo.size.width * meetFrac))
                    }
                    if taskFrac > 0 {
                        Capsule()
                            .fill(overloaded ? theme.warning : theme.primary)
                            .frame(width: max(3, geo.size.width * taskFrac))
                    }
                }
            }
        }
        .accessibilityElement(children: .ignore)
        .accessibilityLabel(accessibilityLabel)
    }
}
