import Foundation

/// Fixture hosted connectors: no network, no Keychain. Sign-in completes at once.
extension FixtureStoreClient {
    private func remoteStatusLocked(_ service: RemoteService) -> RemoteConnectorStatus {
        connectorFixture.remote[service] ?? .notConnected(service)
    }

    private func takeCancelLocked() throws {
        if connectorFixture.cancelled {
            connectorFixture.cancelled = false
            throw KuroStoreError.cancelled
        }
    }

    public func remoteConnectorStatuses() async throws -> [RemoteConnectorStatus] {
        try sync { RemoteService.allCases.map(remoteStatusLocked) }
    }

    public func beginRemoteSignIn(service: RemoteService) async throws -> URL {
        try sync {
            try takeCancelLocked()
            return URL(string: "https://example.com/authorize?service=\(service.rawValue)")!
        }
    }

    public func finishRemoteSignIn(service: RemoteService) async throws -> RemoteConnectorStatus {
        try sync {
            try takeCancelLocked()
            let status = RemoteConnectorStatus(
                service: service, connectorId: "remote:\(service.rawValue)", state: .connected,
                accountLabel: "Mock Workspace"
            )
            connectorFixture.remote[service] = status
            return status
        }
    }

    public func connectRemoteApiKey(service: RemoteService, apiKey: String) async throws -> RemoteConnectorStatus {
        try sync {
            guard service == .linear else {
                throw KuroStoreError.validation("Notion connects with a browser sign-in.")
            }
            guard apiKey.count >= 8, !apiKey.contains(where: \.isWhitespace) else {
                throw KuroStoreError.validation("That API key does not look right. Copy it again from Linear.")
            }
            let status = RemoteConnectorStatus(
                service: service, connectorId: "remote:linear", state: .connected, usesApiKey: true
            )
            connectorFixture.remote[service] = status
            return status
        }
    }

    public func disconnectRemote(service: RemoteService) async throws -> RemoteDisconnectResult {
        try sync {
            let previous = remoteStatusLocked(service)
            connectorFixture.remote[service] = .notConnected(service)
            let revoke: RemoteRevokeOutcome = previous.state == .notConnected
                ? .notNeeded
                : (previous.usesApiKey ? .notSupported : .revoked)
            return RemoteDisconnectResult(status: .notConnected(service), revoke: revoke)
        }
    }

    public func listNotionDatabases(query: String) async throws -> [RemoteDatabaseOption] {
        try sync {
            let all = [
                RemoteDatabaseOption(url: "https://www.notion.so/team-tasks-0123456789abcdef0123456789abcdef", title: "Team Tasks"),
                RemoteDatabaseOption(url: "https://www.notion.so/reading-list-fedcba9876543210fedcba9876543210", title: "Reading List"),
            ]
            let q = query.trimmingCharacters(in: .whitespaces)
            return q.isEmpty ? all : all.filter { $0.title.localizedCaseInsensitiveContains(q) }
        }
    }

    public func chooseNotionDatabase(_ option: RemoteDatabaseOption) async throws -> RemoteConnectorStatus {
        try sync {
            let current = remoteStatusLocked(.notion)
            guard current.state == .connected else {
                throw KuroStoreError.validation("Connect Notion first.")
            }
            let status = RemoteConnectorStatus(
                service: .notion, connectorId: current.connectorId, state: .connected,
                accountLabel: current.accountLabel, notionDatabaseTitle: option.title
            )
            connectorFixture.remote[.notion] = status
            return status
        }
    }

    public func pullRemoteTasks(service: RemoteService) async throws -> McpPullResult {
        try sync {
            try takeCancelLocked()
            let status = remoteStatusLocked(service)
            guard status.canPull else {
                throw KuroStoreError.validation("Connect \(service.label) in Settings > Connected Tools first.")
            }
            let rows: [(id: String, url: String, text: String, due: String?, detail: String)]
            switch service {
            case .linear:
                rows = [
                    ("lin-1", "https://linear.app/fixture/issue/ENG-12", "Fix sign-in redirect on Safari", "2026-12-11", "ENG-12 · In Progress"),
                    ("lin-2", "https://linear.app/fixture/issue/ENG-15", "Write release notes for 1.0", nil, "ENG-15 · Todo"),
                ]
            case .notion:
                let db = status.notionDatabaseTitle ?? "Tasks"
                rows = [
                    ("0123456789abcdef0123456789abcd01", "https://www.notion.so/0123456789abcdef0123456789abcd01", "Plan Q1 offsite agenda", "2026-12-12", "\(db) · In progress"),
                    ("0123456789abcdef0123456789abcd02", "https://www.notion.so/0123456789abcdef0123456789abcd02", "Review onboarding checklist", nil, "\(db) · Not started"),
                ]
            }
            let drafts = rows.map {
                enrichedDraftLocked(
                    connectorId: status.connectorId, sourceKind: service.rawValue, sourceLabel: service.label,
                    externalId: $0.id, externalUrl: $0.url, textMd: $0.text, minutes: nil, dueDate: $0.due,
                    detail: $0.detail
                )
            }
            return McpPullResult(
                connectorId: status.connectorId, serverName: service.label,
                toolName: "\(service.rawValue)-open-tasks", drafts: drafts, truncated: false
            )
        }
    }
}
