import Foundation

/// Hosted services Kuro Fetch connects to with a browser sign-in.
public enum RemoteService: String, CaseIterable, Identifiable, Sendable {
    case linear
    case notion

    public var id: String { rawValue }

    public var label: String {
        switch self {
        case .linear: return "Linear"
        case .notion: return "Notion"
        }
    }

    /// What a preview reads, in words a non-developer recognizes.
    public var readsSummary: String {
        switch self {
        case .linear: return "Reads open issues assigned to you."
        case .notion: return "Reads open tasks from one database you choose."
        }
    }
}

public enum RemoteConnectionState: String, Sendable {
    case notConnected
    case connected
    case needsReconnect
}

/// What the app knows about a hosted connection. Never holds a credential.
public struct RemoteConnectorStatus: Identifiable, Hashable, Sendable {
    public var id: String { service.rawValue }
    public let service: RemoteService
    public let connectorId: String
    public let state: RemoteConnectionState
    public let usesApiKey: Bool
    public let accountLabel: String?
    public let notionDatabaseTitle: String?

    public init(
        service: RemoteService,
        connectorId: String,
        state: RemoteConnectionState,
        usesApiKey: Bool = false,
        accountLabel: String? = nil,
        notionDatabaseTitle: String? = nil
    ) {
        self.service = service
        self.connectorId = connectorId
        self.state = state
        self.usesApiKey = usesApiKey
        self.accountLabel = accountLabel
        self.notionDatabaseTitle = notionDatabaseTitle
    }

    public static func notConnected(_ service: RemoteService) -> RemoteConnectorStatus {
        RemoteConnectorStatus(service: service, connectorId: "remote:\(service.rawValue)", state: .notConnected)
    }

    /// Ready to preview tasks: connected, and for Notion a database is chosen.
    public var canPull: Bool {
        state == .connected && (service != .notion || notionDatabaseTitle != nil)
    }
}

public struct RemoteDatabaseOption: Identifiable, Hashable, Sendable {
    public var id: String { url }
    public let url: String
    public let title: String

    public init(url: String, title: String) {
        self.url = url
        self.title = title
    }
}
