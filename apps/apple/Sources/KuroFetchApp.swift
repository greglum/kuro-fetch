import AppKit

@main
enum KuroFetchEntry {
    static func main() {
        MainActor.assumeIsolated {
            AppDelegate.runMain()
        }
    }
}
