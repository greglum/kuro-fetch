#if os(macOS) && canImport(KuroFetchFFI)
import Foundation
import KuroFetchFFI

extension FFIMap {
    static func remoteStatus(_ s: FfiRemoteConnectorStatus) -> RemoteConnectorStatus? {
        guard let service = RemoteService(rawValue: s.service) else { return nil }
        let state: RemoteConnectionState
        switch s.state {
        case .notConnected: state = .notConnected
        case .connected: state = .connected
        case .needsReconnect: state = .needsReconnect
        }
        return RemoteConnectorStatus(
            service: service,
            connectorId: s.connectorId,
            state: state,
            usesApiKey: s.usesApiKey,
            accountLabel: s.accountLabel,
            notionDatabaseTitle: s.notionDatabaseTitle
        )
    }

    static func requireRemoteStatus(_ s: FfiRemoteConnectorStatus) throws -> RemoteConnectorStatus {
        guard let status = remoteStatus(s) else { throw KuroStoreError.validation("Unknown connected service.") }
        return status
    }
}

extension LiveFFIStoreClient {
    /// Release builds refuse every hosted-connector call, so they never reach Notion or Linear.
    private func requireRemoteConnectors() throws {
        guard RemoteService.isAvailableInThisBuild else {
            throw KuroStoreError.validation("Notion and Linear are not available in this version of Kuro Fetch.")
        }
    }

    private func reserveTicket() throws -> UInt64 {
        do { return try engine.reserveConnectorRun() } catch { throw FFIMap.mapError(error) }
    }

    public func remoteConnectorStatuses() async throws -> [RemoteConnectorStatus] {
        try requireRemoteConnectors()
        return try await onConnector { try $0.remoteConnectorStatuses().compactMap(FFIMap.remoteStatus) }
    }

    public func beginRemoteSignIn(service: RemoteService) async throws -> URL {
        try requireRemoteConnectors()
        let ticket = try reserveTicket()
        let raw = try await onConnector { try $0.beginRemoteSignIn(ticketSeq: ticket, service: service.rawValue) }
        guard let url = URL(string: raw), url.scheme == "https" || url.host == "127.0.0.1" else {
            throw KuroStoreError.validation("The sign-in page address is not secure.")
        }
        return url
    }

    public func finishRemoteSignIn(service: RemoteService) async throws -> RemoteConnectorStatus {
        try requireRemoteConnectors()
        let ticket = try reserveTicket()
        return try await onConnector {
            try FFIMap.requireRemoteStatus(try $0.finishRemoteSignIn(ticketSeq: ticket, service: service.rawValue))
        }
    }

    public func connectRemoteApiKey(service: RemoteService, apiKey: String) async throws -> RemoteConnectorStatus {
        try requireRemoteConnectors()
        let ticket = try reserveTicket()
        return try await onConnector {
            try FFIMap.requireRemoteStatus(
                try $0.connectRemoteApiKey(ticketSeq: ticket, service: service.rawValue, apiKey: apiKey)
            )
        }
    }

    public func disconnectRemote(service: RemoteService) async throws -> RemoteDisconnectResult {
        try requireRemoteConnectors()
        return try await onConnector {
            let result = try $0.disconnectRemote(service: service.rawValue)
            let revoke: RemoteRevokeOutcome
            switch result.revoke {
            case .revoked: revoke = .revoked
            case .notNeeded: revoke = .notNeeded
            case .notSupported: revoke = .notSupported
            case .failed: revoke = .failed
            }
            return RemoteDisconnectResult(status: try FFIMap.requireRemoteStatus(result.status), revoke: revoke)
        }
    }

    public func listNotionDatabases(query: String) async throws -> [RemoteDatabaseOption] {
        try requireRemoteConnectors()
        let ticket = try reserveTicket()
        return try await onConnector {
            try $0.listNotionDatabases(ticketSeq: ticket, query: query).map {
                RemoteDatabaseOption(url: $0.url, title: $0.title)
            }
        }
    }

    public func chooseNotionDatabase(_ option: RemoteDatabaseOption) async throws -> RemoteConnectorStatus {
        try requireRemoteConnectors()
        return try await onConnector {
            try FFIMap.requireRemoteStatus(try $0.chooseNotionDatabase(url: option.url, title: option.title))
        }
    }

    public func pullRemoteTasks(service: RemoteService) async throws -> McpPullResult {
        try requireRemoteConnectors()
        let ticket = try reserveTicket()
        return try await onConnector {
            FFIMap.mcpPullResult(try $0.pullRemoteTasks(ticketSeq: ticket, service: service.rawValue))
        }
    }
}
#endif
