// Debug builds only: Notion and Linear stay out of Release until they are tested against the
// real services (see `RemoteService.isAvailableInThisBuild`).
#if DEBUG
import SwiftUI
import Shelfwake

/// "Connect Notion" and "Connect Linear" cards. Sign-in happens in the default browser;
/// the app only shows plain-English state and never a token, tool name, or JSON.
struct SettingsRemoteConnectorsSection: View {
    @Environment(\.kuroTheme) private var theme
    let model: AppModel

    @State private var showsApiKeyField = false
    @State private var apiKey = ""
    @State private var choosingDatabase = false
    @State private var databaseQuery = ""

    private var remote: RemoteConnectorsState { model.connectors.remote }
    /// One connector run at a time: starting another would cancel a sign-in that is waiting.
    private var signInRunning: Bool { remote.connecting != nil }

    var body: some View {
        VStack(alignment: .leading, spacing: ShelfwakeSpacing.xs) {
            Text("Notion and Linear")
                .font(.system(size: 12, weight: .semibold))
            Text("Sign in once in your browser. Kuro Fetch only reads your open tasks, never changes anything, and keeps the sign-in in your Mac's Keychain.")
                .font(.system(size: 11))
                .foregroundStyle(theme.mutedForeground)
            ForEach(RemoteService.allCases) { service in
                card(remote.status(service))
            }
        }
        .task { await model.refreshRemoteStatuses() }
    }

    private func card(_ status: RemoteConnectorStatus) -> some View {
        let service = status.service
        let isConnecting = remote.connecting == service
        return VStack(alignment: .leading, spacing: 6) {
            HStack(alignment: .center, spacing: ShelfwakeSpacing.xs) {
                VStack(alignment: .leading, spacing: 2) {
                    HStack(spacing: 6) {
                        Text(service.label)
                            .font(.system(size: 12.5, weight: .semibold))
                        stateBadge(status, isConnecting: isConnecting)
                    }
                    Text(summary(status, isConnecting: isConnecting))
                        .font(.system(size: 11))
                        .foregroundStyle(theme.mutedForeground)
                }
                Spacer(minLength: 8)
                actions(status, isConnecting: isConnecting)
            }
            if let err = remote.errors[service], !err.isEmpty {
                Text(err)
                    .font(.system(size: 11))
                    .padding(ShelfwakeSpacing.xs)
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .background(theme.dangerSoft, in: RoundedRectangle(cornerRadius: ShelfwakeRadius.sm))
                    .foregroundStyle(theme.danger)
            }
            if let note = remote.notes[service], !note.isEmpty {
                Text(note)
                    .font(.system(size: 11))
                    .padding(ShelfwakeSpacing.xs)
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .background(theme.warningSoft, in: RoundedRectangle(cornerRadius: ShelfwakeRadius.sm))
                    .foregroundStyle(theme.foreground)
                    .textSelection(.enabled)
            }
            if service == .notion && status.state == .connected {
                notionDatabaseRow(status)
            }
            if service == .linear && status.state != .connected && !isConnecting {
                linearApiKeyRow
            }
        }
        .padding(ShelfwakeSpacing.xs)
        .background(theme.background, in: RoundedRectangle(cornerRadius: ShelfwakeRadius.sm))
        .overlay(RoundedRectangle(cornerRadius: ShelfwakeRadius.sm).stroke(theme.border, lineWidth: 1))
    }

    @ViewBuilder
    private func actions(_ status: RemoteConnectorStatus, isConnecting: Bool) -> some View {
        let service = status.service
        let otherBusy = remote.connecting != nil && !isConnecting
        if isConnecting {
            KuroSecondaryActionButton("Cancel") { model.cancelRemoteSignIn() }
        } else {
            switch status.state {
            case .notConnected:
                KuroPrimaryActionButton("Connect \(service.label)", disabled: otherBusy) {
                    Task { await model.connectRemote(service) }
                }
            case .needsReconnect:
                KuroPrimaryActionButton("Reconnect", disabled: otherBusy) {
                    Task { await model.connectRemote(service) }
                }
                KuroSecondaryActionButton("Disconnect") {
                    Task { await model.disconnectRemote(service) }
                }
            case .connected:
                if status.canPull {
                    KuroSecondaryActionButton("Import Tasks…", disabled: remote.connecting != nil) {
                        model.connectors.activeConnectorId = status.connectorId
                        model.connectors.activeToolName = ""
                        model.openModal(.externalInbox)
                    }
                }
                KuroSecondaryActionButton("Disconnect") {
                    Task { await model.disconnectRemote(service) }
                }
            }
        }
    }

    private func stateBadge(_ status: RemoteConnectorStatus, isConnecting: Bool) -> some View {
        let (label, fg, bg): (String, Color, Color) = {
            if isConnecting { return ("Connecting", theme.primary, theme.primarySoft) }
            switch status.state {
            case .connected: return ("Connected", theme.success, theme.successSoft)
            case .needsReconnect: return ("Needs reconnect", theme.warning, theme.warningSoft)
            case .notConnected: return ("Not connected", theme.mutedForeground, theme.muted)
            }
        }()
        return Text(label)
            .font(.system(size: 10.5, weight: .semibold))
            .padding(.horizontal, 6)
            .padding(.vertical, 2)
            .background(bg, in: Capsule())
            .foregroundStyle(fg)
    }

    private func summary(_ status: RemoteConnectorStatus, isConnecting: Bool) -> String {
        if isConnecting {
            return status.service == .linear && showsApiKeyField
                ? "Checking your API key…"
                : "Finish signing in to \(status.service.label) in your browser, then come back here."
        }
        switch status.state {
        case .notConnected:
            return status.service.readsSummary
        case .needsReconnect:
            return "Your sign-in expired or was removed. Reconnect to keep importing."
        case .connected:
            if status.usesApiKey { return "Connected with an API key. \(status.service.readsSummary)" }
            if let account = status.accountLabel, !account.isEmpty { return "Connected as \(account)" }
            return "Connected. \(status.service.readsSummary)"
        }
    }

    @ViewBuilder
    private var linearApiKeyRow: some View {
        if showsApiKeyField {
            HStack(spacing: ShelfwakeSpacing.xs) {
                SecureField(text: $apiKey, prompt: Text("Paste your Linear API key")) { EmptyView() }
                    .kuroModalInput(theme, fontSize: 12)
                    .accessibilityLabel("Linear API key")
                KuroPrimaryActionButton("Save Key", disabled: signInRunning || apiKey.trimmingCharacters(in: .whitespaces).isEmpty) {
                    let key = apiKey
                    Task {
                        if await model.connectLinearApiKey(key) {
                            apiKey = ""
                            showsApiKeyField = false
                        }
                    }
                }
                KuroSecondaryActionButton("Cancel") {
                    apiKey = ""
                    showsApiKeyField = false
                }
            }
            Text("Create a personal API key in Linear under Settings > Security & access. Kuro Fetch keeps it in your Keychain.")
                .font(.system(size: 10.5))
                .foregroundStyle(theme.mutedForeground)
        } else {
            Button("Use an API key instead") { showsApiKeyField = true }
                .buttonStyle(.plain)
                .font(.system(size: 11, weight: .medium))
                .foregroundStyle(theme.primary)
        }
    }

    @ViewBuilder
    private func notionDatabaseRow(_ status: RemoteConnectorStatus) -> some View {
        let picking = choosingDatabase || status.notionDatabaseTitle == nil
        HStack(spacing: ShelfwakeSpacing.xs) {
            if let title = status.notionDatabaseTitle {
                Text("Tasks come from \(title)")
                    .font(.system(size: 11.5, weight: .medium))
            } else {
                Text("Choose the Notion database that holds your tasks.")
                    .font(.system(size: 11.5, weight: .medium))
            }
            Spacer(minLength: 4)
            if status.notionDatabaseTitle != nil && !choosingDatabase {
                KuroSecondaryActionButton("Change", disabled: signInRunning) {
                    choosingDatabase = true
                    Task { await model.loadNotionDatabases(query: "") }
                }
            }
        }
        if picking {
            HStack(spacing: ShelfwakeSpacing.xs) {
                TextField(text: $databaseQuery, prompt: Text("Search databases")) { EmptyView() }
                    .kuroModalInput(theme, fontSize: 12)
                    .onSubmit {
                        guard !signInRunning else { return }
                        Task { await model.loadNotionDatabases(query: databaseQuery) }
                    }
                    .accessibilityLabel("Search Notion databases")
                KuroSecondaryActionButton(remote.loadingDatabases ? "Searching…" : "Search", disabled: remote.loadingDatabases || signInRunning) {
                    Task { await model.loadNotionDatabases(query: databaseQuery) }
                }
            }
            if remote.notionDatabases.isEmpty && !remote.loadingDatabases {
                Text("No databases yet. Search by name, or make sure you shared the database with Kuro Fetch when you signed in.")
                    .font(.system(size: 10.5))
                    .foregroundStyle(theme.mutedForeground)
            }
            ForEach(remote.notionDatabases) { option in
                Button {
                    Task {
                        await model.chooseNotionDatabase(option)
                        choosingDatabase = false
                    }
                } label: {
                    HStack {
                        Image(systemName: option.title == status.notionDatabaseTitle ? "largecircle.fill.circle" : "circle")
                        Text(option.title).lineLimit(1)
                        Spacer(minLength: 0)
                    }
                    .font(.system(size: 11.5))
                    .padding(.horizontal, ShelfwakeSpacing.xs)
                    .padding(.vertical, 4)
                    .background(theme.cardSurface, in: RoundedRectangle(cornerRadius: ShelfwakeRadius.xs))
                }
                .buttonStyle(.plain)
                .accessibilityLabel("Use \(option.title)")
            }
        }
    }
}
#endif
