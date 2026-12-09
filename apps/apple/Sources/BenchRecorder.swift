import AppKit
import Foundation
import os

public final class BenchRecorder: @unchecked Sendable {
    private let start = DispatchTime.now().uptimeNanoseconds
    private let state = OSAllocatedUnfairLock(initialState: (stamps: [(String, Double)](), recorded: false))

    public init() {}

    public func stamp(_ name: String) {
        let elapsedMs = Double(DispatchTime.now().uptimeNanoseconds - start) / 1_000_000.0
        state.withLock { s in
            s.stamps.append((name, elapsedMs))
        }
    }

    public func formatLine(stamps: [(String, Double)], totalMs: Double) -> String {
        let prefix = stamps.map { "\($0.0)_ms=\(String(format: "%.2f", $0.1))" }.joined(separator: " ")
        if prefix.isEmpty {
            return "total_to_data_paint_ms=\(String(format: "%.2f", totalMs))\n"
        }
        return "\(prefix) total_to_data_paint_ms=\(String(format: "%.2f", totalMs))\n"
    }

    public func finishFrame1(env: [String: String] = ProcessInfo.processInfo.environment) {
        let totalMs = Double(DispatchTime.now().uptimeNanoseconds - start) / 1_000_000.0
        let captured: [(String, Double)]? = state.withLock { s in
            guard !s.recorded else { return nil }
            s.recorded = true
            return s.stamps
        }
        guard let stamps = captured else { return }

        if let logPath = env["KURO_FETCH_BENCH_LOG"]?.trimmingCharacters(in: .whitespacesAndNewlines),
           !logPath.isEmpty {
            let line = formatLine(stamps: stamps, totalMs: totalMs)
            let url = URL(fileURLWithPath: logPath)
            try? FileManager.default.createDirectory(at: url.deletingLastPathComponent(), withIntermediateDirectories: true)
            if let handle = try? FileHandle(forWritingTo: url) {
                _ = try? handle.seekToEnd()
                _ = try? handle.write(contentsOf: Data(line.utf8))
                try? handle.close()
            } else {
                try? Data(line.utf8).write(to: url)
            }
        }

        if env["KURO_FETCH_BENCH_EXIT"] == "1" {
            DispatchQueue.main.async {
                NSApplication.shared.terminate(nil)
            }
        }
    }
}
