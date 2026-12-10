import AppKit
import Darwin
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
            appendLogLine(line, toPath: logPath)
        }

        if env["KURO_FETCH_BENCH_EXIT"] == "1" {
            DispatchQueue.main.async {
                NSApplication.shared.terminate(nil)
            }
        }
    }

    private func appendLogLine(_ line: String, toPath logPath: String) {
        let dirURL = URL(fileURLWithPath: logPath).deletingLastPathComponent()
        do {
            try FileManager.default.createDirectory(at: dirURL, withIntermediateDirectories: true)
        } catch {
            fputs("kuro-fetch bench mkdir failed: \(error.localizedDescription)\n", stderr)
            return
        }
        let fd = Darwin.open(logPath, O_WRONLY | O_CREAT | O_APPEND, 0o600)
        guard fd >= 0 else {
            fputs("kuro-fetch bench open failed (errno=\(errno))\n", stderr)
            return
        }
        defer { Darwin.close(fd) }
        let bytes = Array(line.utf8)
        bytes.withUnsafeBytes { raw in
            guard let base = raw.baseAddress else { return }
            var offset = 0
            while offset < bytes.count {
                let n = Darwin.write(fd, base.advanced(by: offset), bytes.count - offset)
                if n > 0 {
                    offset += n
                } else if errno == EINTR {
                    continue
                } else {
                    fputs("kuro-fetch bench write failed (errno=\(errno))\n", stderr)
                    break
                }
            }
        }
    }
}
