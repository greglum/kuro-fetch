import SwiftUI
import Shelfwake

struct SettingsCalendarSection: View {
    @Environment(\.kuroTheme) private var theme
    let model: AppModel
    let settings: KuroSettings

    private var isBusy: Bool {
        model.calendarSetupInFlight || model.calendarSyncInFlight
    }

    var body: some View {
        VStack(alignment: .leading, spacing: ShelfwakeSpacing.xs) {
            Text("Calendar").font(.system(size: 12, weight: .semibold))
            accessControls
            Text("To see Google or Outlook meetings, add the account in System Settings > Internet Accounts and turn on Calendars.")
                .font(.system(size: 11))
                .foregroundStyle(theme.mutedForeground)
                .fixedSize(horizontal: false, vertical: true)

            if model.calendarAccess != .unavailable {
                HStack(spacing: ShelfwakeSpacing.xs) {
                    Toggle(isOn: Binding(
                        get: { settings.calendarAutoSync },
                        set: { enabled in Task { await model.setMacCalendarAutoSync(enabled) } }
                    )) {
                        VStack(alignment: .leading, spacing: 1) {
                            Text("Sync automatically").font(.system(size: 12, weight: .semibold))
                            Text("Updates the week you’re viewing while Kuro Fetch is open.")
                                .font(.system(size: 11))
                                .foregroundStyle(theme.mutedForeground)
                        }
                    }
                    .toggleStyle(.switch)
                    .disabled(isBusy || (model.calendarAccess == .denied && !settings.calendarAutoSync))
                    Spacer(minLength: ShelfwakeSpacing.xs)
                    KuroSecondaryActionButton(
                        model.calendarSyncInFlight ? "Syncing…" : "Sync Now",
                        disabled: isBusy || model.calendarAccess == .denied
                    ) {
                        Task { await model.syncCalendar() }
                    }
                }
            }

            Toggle("Hide meeting start times", isOn: Binding(
                get: { settings.hideMeetingTimes },
                set: { next in Task { await model.updateSettings(UpdateSettingsPatch(hideMeetingTimes: next)) } }
            ))
            .font(.system(size: 12, weight: .semibold))
            .toggleStyle(.switch)

            if let error = model.calendarLastError {
                Text(error)
                    .font(.system(size: 11))
                    .foregroundStyle(theme.danger)
                    .fixedSize(horizontal: false, vertical: true)
                    .textSelection(.enabled)
            } else if let syncedAt = model.calendarLastSyncedAt {
                Text("Last synced \(syncedAt.formatted(date: .omitted, time: .shortened))")
                    .font(.system(size: 11))
                    .foregroundStyle(theme.mutedForeground)
            }
        }
        .task { await model.refreshMacCalendarAccess() }
    }

    @ViewBuilder
    private var accessControls: some View {
        switch model.calendarAccess {
        case .unavailable:
            Text("Mac Calendar is unavailable in this session.")
        case .notAsked:
            Text("Allow calendar access to choose the calendars you want to import.")
            KuroSecondaryActionButton(
                model.calendarSetupInFlight ? "Waiting for macOS…" : "Allow Calendar Access",
                disabled: isBusy
            ) {
                Task { await model.requestMacCalendarAccess() }
            }
        case .denied:
            Text("Calendar access is off. Allow full access for Kuro Fetch in System Settings.")
            KuroSecondaryActionButton("Open Calendar Privacy Settings") {
                let pane: String
                if #available(macOS 26.0, *) {
                    pane = "com.apple.settings.PrivacySecurity.extension"
                } else {
                    pane = "com.apple.preference.security"
                }
                if let url = URL(string: "x-apple.systempreferences:\(pane)?Privacy_Calendars") {
                    model.onOpenExternalURL?(url)
                }
            }
        case let .granted(calendars):
            Text("Calendar access is on. \(KuroFormatters.countLabel(calendars.count, "calendar")) available.")
            if !calendars.isEmpty {
                DisclosureGroup("Choose calendars to import") {
                    ScrollView {
                        VStack(alignment: .leading, spacing: ShelfwakeSpacing.xs) {
                            ForEach(calendars) { calendar in
                                Toggle(isOn: Binding(
                                    get: { model.selectedMacCalendarIDs?.contains(calendar.id) ?? true },
                                    set: { selected in
                                        Task { await model.setMacCalendar(calendar.id, selected: selected) }
                                    }
                                )) {
                                    Text("\(calendar.name) (\(calendar.account))")
                                }
#if os(macOS)
                                .toggleStyle(.checkbox)
#endif
                            }
                        }
                        .frame(maxWidth: .infinity, alignment: .leading)
                        .padding(.top, ShelfwakeSpacing.xs)
                    }
                    .frame(maxHeight: 150)
                }
                .disabled(isBusy)
            }
        }
    }
}
