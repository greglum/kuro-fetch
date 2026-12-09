import AppKit
import KuroFetchHostCore

@main
enum KuroFetchEntry {
    static func main() {
        MainActor.assumeIsolated {
            AppDelegate.runMain()
        }
    }
}
