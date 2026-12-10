import Foundation

public extension AppModel {
    static let stalePlacementNotice = "Moved or changed elsewhere; view refreshed"

    /// Guarded move shared by drag and drop and menus. On a stale target (the block or anchor moved,
    /// for example through MCP) it refreshes the week, Backlog, and Today before saying so.
    @discardableResult
    func placeBlock(_ request: PlaceBlockRequest, successToast: String? = nil) async -> Bool {
        do {
            _ = try await store.placeBlock(request)
        } catch {
            if Self.isStalePlacementError(error) {
                await refreshAfterPlacement()
                showNotice(Self.stalePlacementNotice)
            } else {
                showNotice(error.localizedDescription)
            }
            return false
        }
        await refreshAfterPlacement()
        if let successToast { showNotice(successToast) }
        return true
    }

    /// Core reports a moved block or anchor as a `conflict:` validation error, and a deleted block
    /// as not found. Both mean the screen was stale. The FFI layer prefixes validation messages
    /// with `validation error: `, so that prefix is skipped before matching.
    static func isStalePlacementError(_ error: Error) -> Bool {
        switch error as? KuroStoreError {
        case .validation(let message):
            let ffiPrefix = "validation error: "
            let body = message.hasPrefix(ffiPrefix) ? message.dropFirst(ffiPrefix.count) : Substring(message)
            return body.hasPrefix("conflict:")
        case .notFound: return true
        default: return false
        }
    }
}

extension AppModel {
    /// Best-effort reload of the visible week (which also reloads Backlog and Today).
    func refreshAfterPlacement() async {
        if weekStart.isEmpty {
            if let icebox = try? await store.listIcebox() {
                iceboxItems = icebox
                iceboxCount = Int64(icebox.count)
            }
            await refreshTodaySnapshot()
            return
        }
        do {
            try await refresh(targetStart: weekStart)
        } catch {
            showNotice(error.localizedDescription)
        }
    }
}
