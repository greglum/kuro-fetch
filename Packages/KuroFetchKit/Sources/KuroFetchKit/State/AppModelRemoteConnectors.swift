import Foundation

/// UI state for hosted connections (Notion, Linear). Holds no credentials.
public struct RemoteConnectorsState: Sendable {
    public var statuses: [RemoteService: RemoteConnectorStatus] = [:]
    /// The service whose browser sign-in or API-key check is running.
    public var connecting: RemoteService?
    public var notionDatabases: [RemoteDatabaseOption] = []
    public var loadingDatabases = false
    public var errors: [RemoteService: String] = [:]
    /// Follow-up steps after a disconnect the service could not revoke.
    public var notes: [RemoteService: String] = [:]
    public var signInGeneration: UInt64 = 0

    public init() {}

    public func status(_ service: RemoteService) -> RemoteConnectorStatus {
        statuses[service] ?? .notConnected(service)
    }

    /// Services ready to preview in Import Tasks.
    public var pullable: [RemoteService] {
        guard RemoteService.isAvailableInThisBuild else { return [] }
        return RemoteService.allCases.filter { status($0).canPull }
    }
}

public extension AppModel {
    func refreshRemoteStatuses() async {
        do {
            let list = try await store.remoteConnectorStatuses()
            for status in list { connectors.remote.statuses[status.service] = status }
        } catch {
            // Keep the last known cards if the status read fails.
        }
    }

    /// Opens the service's sign-in page in the default browser and waits for it to come back.
    func connectRemote(_ service: RemoteService) async {
        connectors.remote.signInGeneration &+= 1
        let gen = connectors.remote.signInGeneration
        connectors.remote.connecting = service
        connectors.remote.errors[service] = nil
        defer {
            if connectors.remote.signInGeneration == gen { connectors.remote.connecting = nil }
        }
        connectors.remote.notes[service] = nil
        do {
            let url = try await store.beginRemoteSignIn(service: service)
            guard connectors.remote.signInGeneration == gen else { return }
            onOpenExternalURL?(url)
            let status = try await store.finishRemoteSignIn(service: service)
            guard connectors.remote.signInGeneration == gen else { return }
            connectors.remote.statuses[service] = status
            showNotice("Connected to \(service.label).")
            if service == .notion, status.notionDatabaseTitle == nil {
                await loadNotionDatabases(query: "")
            }
        } catch {
            guard connectors.remote.signInGeneration == gen else { return }
            recordRemoteError(error, service: service)
        }
    }

    func cancelRemoteSignIn() {
        connectors.remote.signInGeneration &+= 1
        connectors.remote.connecting = nil
        store.cancelConnectorRun()
    }

    func connectLinearApiKey(_ apiKey: String) async -> Bool {
        let service = RemoteService.linear
        connectors.remote.signInGeneration &+= 1
        let gen = connectors.remote.signInGeneration
        connectors.remote.connecting = service
        connectors.remote.errors[service] = nil
        defer {
            if connectors.remote.signInGeneration == gen { connectors.remote.connecting = nil }
        }
        do {
            let key = apiKey.trimmingCharacters(in: .whitespacesAndNewlines)
            let status = try await store.connectRemoteApiKey(service: service, apiKey: key)
            guard connectors.remote.signInGeneration == gen else { return false }
            connectors.remote.statuses[service] = status
            showNotice("Connected to Linear with an API key.")
            return true
        } catch {
            guard connectors.remote.signInGeneration == gen else { return false }
            recordRemoteError(error, service: service)
            return false
        }
    }

    func disconnectRemote(_ service: RemoteService) async {
        connectors.remote.errors[service] = nil
        connectors.remote.notes[service] = nil
        let usedApiKey = connectors.remote.status(service).usesApiKey
        do {
            let result = try await store.disconnectRemote(service: service)
            connectors.remote.statuses[service] = result.status
            if service == .notion { connectors.remote.notionDatabases = [] }
            switch result.revoke {
            case .revoked:
                showNotice("Disconnected \(service.label). Removed from this Mac and access revoked at \(service.label).")
            case .notNeeded:
                showNotice("Disconnected \(service.label). Removed from this Mac.")
            case .notSupported, .failed:
                let lead = result.revoke == .failed
                    ? "Removed from this Mac, but \(service.label) did not confirm it revoked access."
                    : "Removed from this Mac. \(service.label) does not let apps revoke this sign-in."
                connectors.remote.notes[service] = "\(lead) \(service.manualRevokeSteps(usesApiKey: usedApiKey))"
                showNotice("Disconnected \(service.label). Removed from this Mac.")
            }
        } catch {
            recordRemoteError(error, service: service)
        }
    }

    func loadNotionDatabases(query: String) async {
        connectors.remote.loadingDatabases = true
        connectors.remote.errors[.notion] = nil
        defer { connectors.remote.loadingDatabases = false }
        do {
            connectors.remote.notionDatabases = try await store.listNotionDatabases(query: query)
        } catch {
            recordRemoteError(error, service: .notion)
            await refreshRemoteStatuses()
        }
    }

    func chooseNotionDatabase(_ option: RemoteDatabaseOption) async {
        connectors.remote.errors[.notion] = nil
        do {
            connectors.remote.statuses[.notion] = try await store.chooseNotionDatabase(option)
        } catch {
            recordRemoteError(error, service: .notion)
        }
    }

    /// Previews open tasks from a hosted service in the Import Tasks sheet.
    @discardableResult
    func pullRemoteTasks(_ service: RemoteService) async -> McpPullResult? {
        connectors.pullGeneration &+= 1
        let gen = connectors.pullGeneration
        connectors.pulling = true
        connectors.lastError = nil
        defer {
            if connectors.pullGeneration == gen { connectors.pulling = false }
        }
        do {
            let result = try await store.pullRemoteTasks(service: service)
            guard connectors.pullGeneration == gen else { return nil }
            connectors.lastMcpPull = result
            connectors.lastObsidianScan = nil
            connectors.activeConnectorId = result.connectorId
            connectors.activeToolName = ""
            connectors.activeSourceLabel = service.label
            connectors.drafts = result.drafts
            return result
        } catch {
            guard connectors.pullGeneration == gen else { return nil }
            if let storeErr = error as? KuroStoreError, storeErr == .cancelled {
                showNotice("Cancelled external pull.")
                return nil
            }
            connectors.lastError = error.localizedDescription
            showNotice(error.localizedDescription)
            await refreshRemoteStatuses()
            return nil
        }
    }

    private func recordRemoteError(_ error: Error, service: RemoteService) {
        if let storeErr = error as? KuroStoreError, storeErr == .cancelled {
            showNotice("Sign-in cancelled.")
            return
        }
        connectors.remote.errors[service] = error.localizedDescription
        Task { await refreshRemoteStatuses() }
    }
}
