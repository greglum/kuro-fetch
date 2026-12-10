import SwiftUI
import Shelfwake

public enum KuroContrastMath {
    private static func linearize(_ c: Double) -> Double {
        let clamped = min(max(c, 0), 1)
        return clamped <= 0.03928 ? clamped / 12.92 : pow((clamped + 0.055) / 1.055, 2.4)
    }

    public static func relativeLuminance(of rgb: ShelfwakeRGB) -> Double {
        0.2126 * linearize(rgb.red) + 0.7152 * linearize(rgb.green) + 0.0722 * linearize(rgb.blue)
    }

    public static func contrastRatio(_ a: ShelfwakeRGB, _ b: ShelfwakeRGB) -> Double {
        let la = relativeLuminance(of: a)
        let lb = relativeLuminance(of: b)
        let bright = max(la, lb)
        let dark = min(la, lb)
        return (bright + 0.05) / (dark + 0.05)
    }

    public static func blend(_ fg: ShelfwakeRGB, alpha: Double, over bg: ShelfwakeRGB) -> ShelfwakeRGB {
        let a = min(max(alpha, 0), 1)
        return (
            red: fg.red * a + bg.red * (1 - a),
            green: fg.green * a + bg.green * (1 - a),
            blue: fg.blue * a + bg.blue * (1 - a)
        )
    }

    public static func color(_ rgb: ShelfwakeRGB, opacity: Double = 1.0) -> Color {
        Color(.sRGB, red: rgb.red, green: rgb.green, blue: rgb.blue, opacity: opacity)
    }
}

public struct KuroTheme: Sendable {
    public let surface: KuroSurface
    public let colorScheme: ColorScheme
    public let contrast: ColorSchemeContrast
    public let density: String
    public let values: ShelfwakeModeValues

    public var isDark: Bool { colorScheme == .dark }
    public var isHighContrast: Bool { contrast == .increased }
    public var isCompact: Bool { density == "compact" }

    public init(
        kuroSurface: KuroSurface,
        colorScheme: ColorScheme,
        contrast: ColorSchemeContrast = .standard,
        density: String = "comfortable"
    ) {
        self.surface = kuroSurface
        self.colorScheme = colorScheme
        self.contrast = contrast
        self.density = density
        self.values = kuroSurface.values(
            dark: colorScheme == .dark,
            highContrast: contrast == .increased
        )
    }

    /// Shelfwake-only entry point, kept until callers move to `init(kuroSurface:)`.
    public init(
        surface: ShelfwakeSurface,
        colorScheme: ColorScheme,
        contrast: ColorSchemeContrast = .standard,
        density: String = "comfortable"
    ) {
        self.init(
            kuroSurface: KuroSurface(shelfwake: surface),
            colorScheme: colorScheme,
            contrast: contrast,
            density: density
        )
    }

    public var background: Color { KuroContrastMath.color(values.background) }
    public var panel: Color { KuroContrastMath.color(values.panel) }
    public var cardSurface: Color { KuroContrastMath.color(values.surface) }
    public var muted: Color { KuroContrastMath.color(values.muted) }
    public var elevated: Color { KuroContrastMath.color(values.elevated) }
    public var foreground: Color { KuroContrastMath.color(values.foreground) }
    public var mutedForeground: Color { KuroContrastMath.color(values.mutedForeground) }
    public var border: Color { KuroContrastMath.color(values.border) }
    public var input: Color { KuroContrastMath.color(values.input) }

    public var primary: Color { KuroContrastMath.color(values.primary) }
    public var primaryHover: Color { KuroContrastMath.color(values.primaryHover) }
    public var primaryForeground: Color { KuroContrastMath.color(values.primaryForeground) }
    public var accent: Color { KuroContrastMath.color(values.accent) }
    public var accentForeground: Color { KuroContrastMath.color(values.accentForeground) }
    public var ring: Color { KuroContrastMath.color(values.ring) }

    public var success: Color { KuroContrastMath.color(values.success) }
    public var successForeground: Color { KuroContrastMath.color(values.successForeground) }
    public var warning: Color { KuroContrastMath.color(values.warning) }
    public var warningForeground: Color { KuroContrastMath.color(values.warningForeground) }
    public var danger: Color { KuroContrastMath.color(values.danger) }
    public var dangerForeground: Color { KuroContrastMath.color(values.dangerForeground) }
    public var ai: Color { KuroContrastMath.color(values.ai) }
    public var aiForeground: Color { KuroContrastMath.color(values.aiForeground) }

    public var goalKelpRGB: ShelfwakeRGB {
        ShelfwakePalette.resolveRGB(
            light: (red: 0.478431, green: 0.274510, blue: 0.168627),      // #7a462b
            dark: (red: 0.901961, green: 0.662745, blue: 0.541176),       // #e6a98a
            lightHC: (red: 0.360784, green: 0.192157, blue: 0.105882),    // #5c311b
            darkHC: (red: 0.949020, green: 0.760784, blue: 0.658824),     // #f2c2a8
            isDark: isDark,
            isHighContrast: isHighContrast
        )
    }

    public var goalKelp: Color { KuroContrastMath.color(goalKelpRGB) }

    public var goalRGBPalette: [ShelfwakeRGB] {
        [values.primary, values.accent, values.success, values.warning, goalKelpRGB, values.input]
    }

    public var goalColors: [Color] {
        goalRGBPalette.map { KuroContrastMath.color($0) }
    }

    public func goalRGB(hue: Int64) -> ShelfwakeRGB {
        let palette = goalRGBPalette
        let idx = abs(Int(hue)) % palette.count
        return palette[idx]
    }

    public func goalColor(hue: Int64) -> Color {
        KuroContrastMath.color(goalRGB(hue: hue))
    }

    public var usesCardShadow: Bool {
        (surface == .oceanic || surface == .linen) && !isDark
    }

    public var primarySoft: Color {
        KuroContrastMath.color(values.primary, opacity: isDark ? 0.18 : 0.12)
    }

    public var primaryTintBorder: Color {
        KuroContrastMath.color(values.primary, opacity: isDark ? 0.38 : 0.28)
    }

    public var aiSoft: Color {
        KuroContrastMath.color(values.ai, opacity: isDark ? 0.18 : 0.11)
    }

    public var aiBorder: Color {
        KuroContrastMath.color(values.ai, opacity: isDark ? 0.42 : 0.32)
    }

    public var warningSoft: Color {
        KuroContrastMath.color(values.warning, opacity: isDark ? 0.16 : 0.11)
    }

    public var dangerSoft: Color {
        KuroContrastMath.color(values.danger, opacity: isDark ? 0.16 : 0.11)
    }

    public var successSoft: Color {
        KuroContrastMath.color(values.success, opacity: isDark ? 0.16 : 0.11)
    }

    public var gridGap: CGFloat { isCompact ? 9 : 12 }
    public var cardPadding: EdgeInsets {
        isCompact
            ? EdgeInsets(top: 9, leading: 10, bottom: 8, trailing: 10)
            : EdgeInsets(top: 13, leading: 14, bottom: 11, trailing: 14)
    }
    public var rowVerticalPadding: CGFloat { isCompact ? 2 : 4 }
    public var rowHorizontalPadding: CGFloat { isCompact ? 5 : 6 }
    public var sidebarWidth: CGFloat { 216 }
}

private struct KuroThemeKey: EnvironmentKey {
    static let defaultValue = KuroTheme(kuroSurface: .slate, colorScheme: .light, contrast: .standard, density: "comfortable")
}

public extension EnvironmentValues {
    var kuroTheme: KuroTheme {
        get { self[KuroThemeKey.self] }
        set { self[KuroThemeKey.self] = newValue }
    }
}
