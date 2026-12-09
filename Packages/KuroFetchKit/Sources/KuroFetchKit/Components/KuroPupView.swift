import ImageIO
import os
import SwiftUI

#if canImport(AppKit) && !targetEnvironment(macCatalyst)
import AppKit
#elseif canImport(UIKit)
import UIKit
#endif

public enum KuroMood: String, CaseIterable, Sendable {
    case happy, resting, puzzled, sorry
}

public enum KuroAssets {
    private static let imageCache = OSAllocatedUnfairLock(initialState: [String: CGImage]())

    public static func imageURL(name: String, subdirectory: String) -> URL? {
        Bundle.module.url(forResource: name, withExtension: "webp", subdirectory: subdirectory)
            ?? Bundle.module.url(forResource: name, withExtension: "webp")
    }

    public static func loadCGImage(name: String, subdirectory: String) -> CGImage? {
        let cacheKey = "\(subdirectory)/\(name)"
        if let cached = imageCache.withLock({ $0[cacheKey] }) {
            return cached
        }
        guard let url = imageURL(name: name, subdirectory: subdirectory),
              let source = CGImageSourceCreateWithURL(url as CFURL, nil),
              let cgImage = CGImageSourceCreateImageAtIndex(source, 0, nil) else {
            return nil
        }
        imageCache.withLock { $0[cacheKey] = cgImage }
        return cgImage
    }

    public static func makeImage(cgImage: CGImage, pointSize: CGFloat) -> Image {
        #if canImport(AppKit) && !targetEnvironment(macCatalyst)
        let nsImg = NSImage(cgImage: cgImage, size: NSSize(width: pointSize, height: pointSize))
        return Image(nsImage: nsImg)
        #elseif canImport(UIKit)
        let uiImg = UIImage(cgImage: cgImage)
        return Image(uiImage: uiImg)
        #else
        return Image(decorative: cgImage, scale: 2.0)
        #endif
    }

    public static var expectedMascotNames: [String] {
        [
            "pup-happy-128", "pup-happy-256",
            "pup-happy-look-128", "pup-happy-look-256",
            "pup-happy-blink-half-128", "pup-happy-blink-half-256",
            "pup-happy-blink-128", "pup-happy-blink-256",
            "pup-resting-128", "pup-resting-256",
            "pup-resting-peek-half-128", "pup-resting-peek-half-256",
            "pup-resting-peek-128", "pup-resting-peek-256",
            "pup-puzzled-128", "pup-puzzled-256",
            "pup-puzzled-blink-half-128", "pup-puzzled-blink-half-256",
            "pup-puzzled-blink-128", "pup-puzzled-blink-256",
            "pup-sorry-128", "pup-sorry-256",
            "pup-sorry-blink-half-128", "pup-sorry-blink-half-256",
            "pup-sorry-blink-128", "pup-sorry-blink-256",
        ]
    }
}

@MainActor
@Observable
public final class PupVisibilityCoordinator {
    private var activeStack: [UUID] = []
    public var hasActivePagePup: Bool { !activeStack.isEmpty }

    public init() {}

    public func isTop(_ id: UUID) -> Bool {
        activeStack.last == id
    }

    public func acquire(_ id: UUID) {
        if !activeStack.contains(id) {
            activeStack.append(id)
        }
    }

    public func release(_ id: UUID) {
        activeStack.removeAll { $0 == id }
    }
}

public struct KuroFetchLogoView: View {
    public let size: CGFloat

    public init(size: CGFloat = 24) {
        self.size = size
    }

    public var body: some View {
        let name = size > 32 ? "logo-round-128" : "logo-round-64"
        if let cg = KuroAssets.loadCGImage(name: name, subdirectory: "brand") {
            KuroAssets.makeImage(cgImage: cg, pointSize: size)
                .resizable()
                .interpolation(.high)
                .frame(width: size, height: size)
                .clipShape(Circle())
                .accessibilityHidden(true)
        }
    }
}

public struct KuroPupView: View {
    @Environment(\.accessibilityReduceMotion) private var reduceMotion
    @Environment(PupVisibilityCoordinator.self) private var coordinator
    public let mood: KuroMood
    public let width: CGFloat
    @State private var figureID = UUID()
    @State private var hopOffset: CGFloat = 0

    public init(mood: KuroMood, width: CGFloat = 44) {
        self.mood = mood
        self.width = width
    }

    private var suffix: String { width > 96 ? "256" : "128" }

    public var body: some View {
        let isTop = coordinator.isTop(figureID)
        ZStack(alignment: .bottomTrailing) {
            if let head = KuroAssets.loadCGImage(name: "pup-\(mood.rawValue)-\(suffix)", subdirectory: "mascot") {
                KuroAssets.makeImage(cgImage: head, pointSize: width)
                    .resizable()
                    .interpolation(.high)
                    .frame(width: width, height: width)
                    .offset(y: reduceMotion ? 0 : hopOffset)
            }
            if mood != .sorry {
                KuroTennisBallView(size: max(10, width * 0.22), leftAligned: mood == .puzzled)
                    .offset(x: mood == .puzzled ? -width * 0.72 : 0)
            }
        }
        .frame(width: width, height: width)
        .opacity(isTop ? 1 : 0)
        .accessibilityHidden(true)
        .onAppear {
            coordinator.acquire(figureID)
            if !reduceMotion && mood == .happy {
                withAnimation(.easeInOut(duration: 1.6).repeatForever(autoreverses: true)) {
                    hopOffset = -2.5
                }
            }
        }
        .onDisappear {
            coordinator.release(figureID)
        }
    }
}

public struct KuroSidebarPeekView: View {
    @Environment(\.accessibilityReduceMotion) private var reduceMotion
    @Environment(PupVisibilityCoordinator.self) private var coordinator
    public let availableSize: CGSize?

    public init(availableSize: CGSize? = nil) {
        self.availableSize = availableSize
    }

    private var fitsViewport: Bool {
        guard let size = availableSize else { return true }
        return size.width > 760 && size.height > 640
    }

    public var body: some View {
        let visible = !coordinator.hasActivePagePup && fitsViewport
        ZStack(alignment: .bottomTrailing) {
            if visible, let head = KuroAssets.loadCGImage(name: "pup-happy-128", subdirectory: "mascot") {
                KuroAssets.makeImage(cgImage: head, pointSize: 92)
                    .resizable()
                    .interpolation(.high)
                    .frame(width: 92, height: 92)
                    .rotationEffect(.degrees(-5))
                    .offset(y: 30)
                    .transition(.move(edge: .bottom).combined(with: .opacity))
            }
        }
        .frame(height: visible ? 58 : 0, alignment: .bottomTrailing)
        .clipped()
        .animation(reduceMotion ? nil : .easeOut(duration: 0.42), value: visible)
        .accessibilityHidden(true)
    }
}

private struct KuroTennisBallView: View {
    let size: CGFloat
    let leftAligned: Bool

    var body: some View {
        Canvas { ctx, canvasSize in
            let rect = CGRect(origin: .zero, size: canvasSize).insetBy(dx: 1, dy: 1)
            let gradient = Gradient(colors: [
                Color(.sRGB, red: 0.91, green: 0.97, blue: 0.42),
                Color(.sRGB, red: 0.78, green: 0.90, blue: 0.24),
                Color(.sRGB, red: 0.52, green: 0.67, blue: 0.14),
            ])
            ctx.fill(
                Path(ellipseIn: rect),
                with: .radialGradient(
                    gradient,
                    center: CGPoint(x: rect.minX + rect.width * 0.36, y: rect.minY + rect.height * 0.32),
                    startRadius: 0,
                    endRadius: rect.width * 0.72
                )
            )
            var leftSeam = Path()
            leftSeam.move(to: CGPoint(x: rect.minX + rect.width * 0.22, y: rect.minY + rect.height * 0.24))
            leftSeam.addQuadCurve(
                to: CGPoint(x: rect.minX + rect.width * 0.22, y: rect.minY + rect.height * 0.76),
                control: CGPoint(x: rect.minX + rect.width * 0.44, y: rect.midY)
            )
            var rightSeam = Path()
            rightSeam.move(to: CGPoint(x: rect.minX + rect.width * 0.78, y: rect.minY + rect.height * 0.24))
            rightSeam.addQuadCurve(
                to: CGPoint(x: rect.minX + rect.width * 0.78, y: rect.minY + rect.height * 0.76),
                control: CGPoint(x: rect.minX + rect.width * 0.56, y: rect.midY)
            )
            let seamColor = Color(.sRGB, red: 0.98, green: 0.98, blue: 0.92)
            ctx.stroke(leftSeam, with: .color(seamColor), style: StrokeStyle(lineWidth: max(1, size * 0.08), lineCap: .round))
            ctx.stroke(rightSeam, with: .color(seamColor), style: StrokeStyle(lineWidth: max(1, size * 0.08), lineCap: .round))
        }
        .frame(width: size, height: size)
    }
}
