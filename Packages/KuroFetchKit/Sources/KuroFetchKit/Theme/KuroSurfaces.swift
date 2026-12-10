import Shelfwake

/// Kuro's surface catalog: the two Shelfwake surfaces plus two curated local ones.
/// Linen and Cedar meet the same WCAG floors as Shelfwake (see FoundationTests).
public enum KuroSurface: String, CaseIterable, Sendable, Hashable {
    case slate
    case oceanic
    case linen
    case cedar

    public var displayName: String {
        switch self {
        case .slate: "Slate"
        case .oceanic: "Oceanic"
        case .linen: "Linen"
        case .cedar: "Cedar"
        }
    }

    /// Closest Shelfwake surface, for consumers that only understand Shelfwake.
    public var shelfwakeFallback: ShelfwakeSurface {
        switch self {
        case .slate, .cedar: .slate
        case .oceanic, .linen: .oceanic
        }
    }

    public init(shelfwake: ShelfwakeSurface) {
        switch shelfwake {
        case .slate: self = .slate
        case .oceanic: self = .oceanic
        }
    }

    /// Parses a stored surface id. Unknown or missing values fall back to `.slate`.
    public static func from(_ raw: String?) -> KuroSurface {
        guard let raw else { return .slate }
        let key = raw.trimmingCharacters(in: .whitespacesAndNewlines).lowercased()
        return KuroSurface(rawValue: key) ?? .slate
    }

    public func values(dark: Bool, highContrast: Bool) -> ShelfwakeModeValues {
        switch self {
        case .slate, .oceanic:
            return ShelfwakePalette.palette(for: shelfwakeFallback).values(dark: dark, highContrast: highContrast)
        case .linen:
            switch (dark, highContrast) {
            case (false, false): return KuroCuratedPalettes.linenLight
            case (true, false): return KuroCuratedPalettes.linenDark
            case (false, true): return KuroCuratedPalettes.linenLightHC
            case (true, true): return KuroCuratedPalettes.linenDarkHC
            }
        case .cedar:
            switch (dark, highContrast) {
            case (false, false): return KuroCuratedPalettes.cedarLight
            case (true, false): return KuroCuratedPalettes.cedarDark
            case (false, true): return KuroCuratedPalettes.cedarLightHC
            case (true, true): return KuroCuratedPalettes.cedarDarkHC
            }
        }
    }
}

/// Linen: warm archival paper with espresso ink (light), walnut with bone ink (dark).
/// Cedar: Pacific Northwest sage-stone with slate-forest ink (light), evergreen slate with mist ink (dark).
/// Values are sRGB 0...1, generated from validated hex sources.
enum KuroCuratedPalettes {
    static let linenLight = ShelfwakeModeValues(
        background: (0.972549, 0.956863, 0.925490),
        panel: (0.937255, 0.909804, 0.858824),
        surface: (0.992157, 0.980392, 0.956863),
        muted: (0.925490, 0.894118, 0.831373),
        elevated: (0.964706, 0.941176, 0.894118),
        foreground: (0.164706, 0.125490, 0.094118),
        mutedForeground: (0.356863, 0.294118, 0.231373),
        border: (0.839216, 0.796078, 0.721569),
        input: (0.470588, 0.407843, 0.337255),
        primary: (0.113725, 0.360784, 0.337255),
        primaryHover: (0.082353, 0.270588, 0.247059),
        primaryForeground: (0.992157, 0.980392, 0.956863),
        accent: (0.247059, 0.321569, 0.498039),
        accentForeground: (0.992157, 0.980392, 0.956863),
        ring: (0.133333, 0.403922, 0.372549),
        success: (0.227451, 0.396078, 0.172549),
        successForeground: (0.984314, 0.992157, 0.964706),
        warning: (0.525490, 0.337255, 0.000000),
        warningForeground: (1.000000, 0.980392, 0.941176),
        danger: (0.627451, 0.188235, 0.164706),
        dangerForeground: (1.000000, 0.972549, 0.964706),
        ai: (0.352941, 0.243137, 0.611765),
        aiForeground: (0.988235, 0.980392, 1.000000)
    )

    static let linenDark = ShelfwakeModeValues(
        background: (0.094118, 0.082353, 0.070588),
        panel: (0.070588, 0.062745, 0.050980),
        surface: (0.133333, 0.113725, 0.094118),
        muted: (0.172549, 0.149020, 0.121569),
        elevated: (0.164706, 0.141176, 0.117647),
        foreground: (0.937255, 0.901961, 0.847059),
        mutedForeground: (0.721569, 0.670588, 0.596078),
        border: (0.270588, 0.231373, 0.188235),
        input: (0.560784, 0.509804, 0.439216),
        primary: (0.498039, 0.796078, 0.741176),
        primaryHover: (0.639216, 0.862745, 0.811765),
        primaryForeground: (0.058824, 0.101961, 0.090196),
        accent: (0.678431, 0.741176, 0.886275),
        accentForeground: (0.078431, 0.086275, 0.109804),
        ring: (0.576471, 0.839216, 0.788235),
        success: (0.623529, 0.831373, 0.541176),
        successForeground: (0.066667, 0.098039, 0.047059),
        warning: (0.933333, 0.752941, 0.415686),
        warningForeground: (0.109804, 0.074510, 0.000000),
        danger: (1.000000, 0.682353, 0.639216),
        dangerForeground: (0.141176, 0.031373, 0.023529),
        ai: (0.803922, 0.737255, 1.000000),
        aiForeground: (0.082353, 0.047059, 0.180392)
    )

    static let linenLightHC = ShelfwakeModeValues(
        background: (0.980392, 0.968627, 0.945098),
        panel: (0.925490, 0.894118, 0.835294),
        surface: (1.000000, 1.000000, 1.000000),
        muted: (0.925490, 0.894118, 0.831373),
        elevated: (0.968627, 0.949020, 0.909804),
        foreground: (0.086275, 0.058824, 0.039216),
        mutedForeground: (0.239216, 0.188235, 0.141176),
        border: (0.431373, 0.372549, 0.298039),
        input: (0.352941, 0.294118, 0.231373),
        primary: (0.058824, 0.270588, 0.250980),
        primaryHover: (0.039216, 0.200000, 0.184314),
        primaryForeground: (1.000000, 1.000000, 1.000000),
        accent: (0.172549, 0.235294, 0.388235),
        accentForeground: (1.000000, 1.000000, 1.000000),
        ring: (0.058824, 0.270588, 0.250980),
        success: (0.152941, 0.301961, 0.109804),
        successForeground: (1.000000, 1.000000, 1.000000),
        warning: (0.400000, 0.250980, 0.000000),
        warningForeground: (1.000000, 1.000000, 1.000000),
        danger: (0.494118, 0.121569, 0.101961),
        dangerForeground: (1.000000, 1.000000, 1.000000),
        ai: (0.262745, 0.168627, 0.501961),
        aiForeground: (1.000000, 1.000000, 1.000000)
    )

    static let linenDarkHC = ShelfwakeModeValues(
        background: (0.054902, 0.047059, 0.039216),
        panel: (0.031373, 0.027451, 0.023529),
        surface: (0.098039, 0.082353, 0.070588),
        muted: (0.141176, 0.121569, 0.098039),
        elevated: (0.129412, 0.109804, 0.090196),
        foreground: (0.984314, 0.960784, 0.925490),
        mutedForeground: (0.839216, 0.796078, 0.729412),
        border: (0.541176, 0.486275, 0.411765),
        input: (0.643137, 0.592157, 0.517647),
        primary: (0.619608, 0.890196, 0.835294),
        primaryHover: (0.752941, 0.933333, 0.894118),
        primaryForeground: (0.023529, 0.050980, 0.043137),
        accent: (0.764706, 0.823529, 0.949020),
        accentForeground: (0.031373, 0.039216, 0.062745),
        ring: (0.698039, 0.925490, 0.878431),
        success: (0.725490, 0.909804, 0.643137),
        successForeground: (0.031373, 0.054902, 0.019608),
        warning: (1.000000, 0.831373, 0.525490),
        warningForeground: (0.062745, 0.039216, 0.000000),
        danger: (1.000000, 0.776471, 0.741176),
        dangerForeground: (0.101961, 0.015686, 0.011765),
        ai: (0.870588, 0.823529, 1.000000),
        aiForeground: (0.047059, 0.023529, 0.125490)
    )

    static let cedarLight = ShelfwakeModeValues(
        background: (0.933333, 0.949020, 0.929412),
        panel: (0.886275, 0.909804, 0.882353),
        surface: (0.980392, 0.988235, 0.976471),
        muted: (0.882353, 0.909804, 0.878431),
        elevated: (0.952941, 0.964706, 0.949020),
        foreground: (0.101961, 0.168627, 0.152941),
        mutedForeground: (0.274510, 0.341176, 0.309804),
        border: (0.764706, 0.807843, 0.776471),
        input: (0.364706, 0.435294, 0.403922),
        primary: (0.172549, 0.368627, 0.282353),
        primaryHover: (0.129412, 0.282353, 0.211765),
        primaryForeground: (0.968627, 0.984314, 0.972549),
        accent: (0.200000, 0.352941, 0.447059),
        accentForeground: (0.968627, 0.984314, 0.988235),
        ring: (0.215686, 0.447059, 0.349020),
        success: (0.176471, 0.396078, 0.200000),
        successForeground: (0.968627, 0.988235, 0.964706),
        warning: (0.505882, 0.313725, 0.043137),
        warningForeground: (1.000000, 0.980392, 0.949020),
        danger: (0.611765, 0.184314, 0.164706),
        dangerForeground: (1.000000, 0.972549, 0.968627),
        ai: (0.321569, 0.254902, 0.603922),
        aiForeground: (0.984314, 0.980392, 1.000000)
    )

    static let cedarDark = ShelfwakeModeValues(
        background: (0.062745, 0.098039, 0.086275),
        panel: (0.043137, 0.074510, 0.062745),
        surface: (0.090196, 0.137255, 0.121569),
        muted: (0.121569, 0.180392, 0.160784),
        elevated: (0.113725, 0.168627, 0.149020),
        foreground: (0.901961, 0.933333, 0.917647),
        mutedForeground: (0.647059, 0.713725, 0.686275),
        border: (0.200000, 0.274510, 0.247059),
        input: (0.490196, 0.572549, 0.537255),
        primary: (0.560784, 0.811765, 0.674510),
        primaryHover: (0.690196, 0.878431, 0.768627),
        primaryForeground: (0.039216, 0.101961, 0.070588),
        accent: (0.623529, 0.768627, 0.862745),
        accentForeground: (0.043137, 0.086275, 0.113725),
        ring: (0.627451, 0.854902, 0.733333),
        success: (0.635294, 0.850980, 0.603922),
        successForeground: (0.050980, 0.101961, 0.043137),
        warning: (0.913725, 0.756863, 0.435294),
        warningForeground: (0.105882, 0.074510, 0.000000),
        danger: (1.000000, 0.674510, 0.643137),
        dangerForeground: (0.137255, 0.031373, 0.027451),
        ai: (0.788235, 0.733333, 0.968627),
        aiForeground: (0.082353, 0.050980, 0.172549)
    )

    static let cedarLightHC = ShelfwakeModeValues(
        background: (0.952941, 0.964706, 0.949020),
        panel: (0.886275, 0.913725, 0.886275),
        surface: (1.000000, 1.000000, 1.000000),
        muted: (0.882353, 0.909804, 0.878431),
        elevated: (0.960784, 0.972549, 0.956863),
        foreground: (0.043137, 0.090196, 0.078431),
        mutedForeground: (0.172549, 0.231373, 0.211765),
        border: (0.337255, 0.411765, 0.372549),
        input: (0.262745, 0.341176, 0.313725),
        primary: (0.101961, 0.262745, 0.196078),
        primaryHover: (0.066667, 0.196078, 0.164706),
        primaryForeground: (1.000000, 1.000000, 1.000000),
        accent: (0.121569, 0.258824, 0.341176),
        accentForeground: (1.000000, 1.000000, 1.000000),
        ring: (0.101961, 0.262745, 0.196078),
        success: (0.105882, 0.290196, 0.129412),
        successForeground: (1.000000, 1.000000, 1.000000),
        warning: (0.388235, 0.235294, 0.000000),
        warningForeground: (1.000000, 1.000000, 1.000000),
        danger: (0.478431, 0.113725, 0.098039),
        dangerForeground: (1.000000, 1.000000, 1.000000),
        ai: (0.235294, 0.168627, 0.501961),
        aiForeground: (1.000000, 1.000000, 1.000000)
    )

    static let cedarDarkHC = ShelfwakeModeValues(
        background: (0.031373, 0.054902, 0.047059),
        panel: (0.015686, 0.035294, 0.027451),
        surface: (0.058824, 0.098039, 0.082353),
        muted: (0.090196, 0.141176, 0.121569),
        elevated: (0.078431, 0.125490, 0.105882),
        foreground: (0.956863, 0.980392, 0.968627),
        mutedForeground: (0.776471, 0.839216, 0.811765),
        border: (0.454902, 0.537255, 0.498039),
        input: (0.576471, 0.658824, 0.623529),
        primary: (0.662745, 0.901961, 0.768627),
        primaryHover: (0.776471, 0.941176, 0.847059),
        primaryForeground: (0.015686, 0.062745, 0.039216),
        accent: (0.721569, 0.847059, 0.925490),
        accentForeground: (0.019608, 0.047059, 0.066667),
        ring: (0.721569, 0.925490, 0.815686),
        success: (0.721569, 0.925490, 0.686275),
        successForeground: (0.023529, 0.062745, 0.039216),
        warning: (1.000000, 0.835294, 0.521569),
        warningForeground: (0.058824, 0.035294, 0.000000),
        danger: (1.000000, 0.768627, 0.741176),
        dangerForeground: (0.098039, 0.015686, 0.015686),
        ai: (0.862745, 0.823529, 1.000000),
        aiForeground: (0.043137, 0.023529, 0.125490)
    )
}
