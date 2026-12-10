#if os(macOS)
import XCTest
@testable import KuroFetchKit

final class StoreErrorHardeningTests: XCTestCase {
    private func makeTempDBPath() throws -> URL {
        let dir = FileManager.default.temporaryDirectory
            .appendingPathComponent("kf_kit_err_tests_\(UUID().uuidString)", isDirectory: true)
        try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        return dir.appendingPathComponent("test.db")
    }

    func testLiveStoreSurfacesTypedValidationNotFoundAndCancelledErrors() async throws {
        let dbURL = try makeTempDBPath()
        defer { try? FileManager.default.removeItem(at: dbURL.deletingLastPathComponent()) }

        let store = try LiveFFIStoreClient.open(dbPath: dbURL.path)
        let weekStart = store.currentWeekStartDate()

        do {
            _ = try await store.getWeek("not-a-date")
            XCTFail("expected invalidDate")
        } catch let err as KuroStoreError {
            guard case .invalidDate = err else {
                XCTFail("unexpected error: \(err)")
                return
            }
        }

        do {
            _ = try await store.toggleTodo(blockId: "missing-block-id")
            XCTFail("expected notFound")
        } catch let err as KuroStoreError {
            guard case .notFound = err else {
                XCTFail("unexpected error: \(err)")
                return
            }
        }

        store.shutdownAi()
        do {
            _ = try await store.runAiPlan(
                weekStart: weekStart,
                provider: "ollama",
                model: nil,
                preset: "rebalance",
                userPrompt: ""
            )
            XCTFail("expected cancelled after shutdownAi")
        } catch KuroStoreError.cancelled {
        }
    }
}
#endif
