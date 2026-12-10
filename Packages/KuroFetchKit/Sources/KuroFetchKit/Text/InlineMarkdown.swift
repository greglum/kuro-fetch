import Foundation
import SwiftUI

public enum InlineToken: Hashable, Sendable {
    case text(String)
    case strong(String)
    case emphasis(String)
    case code(String)
    case strike(String)
    case link(label: String, url: URL)
}

public enum KuroMarkdownParser {
    private static let asciiPunctuation: Set<Character> = Set("!\"#$%&'()*+,-./:;<=>?@[\\]^_`{|}~")

    private static func escapedPunctuation(in slice: Substring, at index: String.Index) -> (Character, String.Index)? {
        guard slice[index] == "\\" else { return nil }
        let next = slice.index(after: index)
        guard next < slice.endIndex, asciiPunctuation.contains(slice[next]) else { return nil }
        return (slice[next], slice.index(after: next))
    }

    public static func isSafeExternalUrl(_ raw: String) -> Bool {
        sanitizeExternalURL(raw) != nil
    }

    public static func sanitizeExternalURL(_ raw: String) -> URL? {
        guard !raw.isEmpty else { return nil }
        for scalar in raw.unicodeScalars where CharacterSet.controlCharacters.contains(scalar) {
            return nil
        }
        let trimmed = raw.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty else { return nil }
        let lower = trimmed.lowercased()
        let allowed = lower.hasPrefix("https://")
            || lower.hasPrefix("http://")
            || lower.hasPrefix("mailto:")
            || lower.hasPrefix("obsidian://open?")
        guard allowed, let url = URL(string: trimmed) else {
            return nil
        }
        if lower.hasPrefix("http://") || lower.hasPrefix("https://") {
            guard !(url.host ?? "").isEmpty else { return nil }
        }
        if lower.hasPrefix("mailto:"), trimmed.count <= "mailto:".count {
            return nil
        }
        if lower.hasPrefix("obsidian://open?"), trimmed.count <= "obsidian://open?".count {
            return nil
        }
        return url
    }

    public static func tokenize(_ input: String) -> [InlineToken] {
        var tokens: [InlineToken] = []
        var idx = input.startIndex
        var plainBuffer = ""

        func flushPlain() {
            if !plainBuffer.isEmpty {
                tokens.append(.text(plainBuffer))
                plainBuffer = ""
            }
        }

        while idx < input.endIndex {
            let rest = input[idx...]

            if let (escaped, after) = escapedPunctuation(in: rest, at: idx) {
                plainBuffer.append(escaped)
                idx = after
                continue
            }

            if rest.hasPrefix("[") {
                if let parsed = parseLink(rest) {
                    if let safe = sanitizeExternalURL(parsed.rawURL) {
                        flushPlain()
                        tokens.append(.link(label: parsed.label, url: safe))
                    } else {
                        plainBuffer.append(parsed.label)
                    }
                    idx = parsed.after
                    continue
                }
            }

            if rest.hasPrefix("`"),
               let parsed = parseDelimited(rest, marker: "`", allowEmpty: false, unescape: false) {
                flushPlain()
                tokens.append(.code(parsed.content))
                idx = parsed.after
                continue
            }

            if rest.hasPrefix("**"),
               let parsed = parseDelimited(rest, marker: "**", allowEmpty: false, unescape: true) {
                flushPlain()
                tokens.append(.strong(parsed.content))
                idx = parsed.after
                continue
            }

            if rest.hasPrefix("~~"),
               let parsed = parseDelimited(rest, marker: "~~", allowEmpty: false, unescape: true) {
                flushPlain()
                tokens.append(.strike(parsed.content))
                idx = parsed.after
                continue
            }

            if rest.hasPrefix("*"),
               !rest.hasPrefix("**"),
               let parsed = parseSingleAsterisk(rest) {
                flushPlain()
                tokens.append(.emphasis(parsed.content))
                idx = parsed.after
                continue
            }

            plainBuffer.append(input[idx])
            idx = input.index(after: idx)
        }

        flushPlain()
        return tokens
    }

    public static func plainText(from markdown: String) -> String {
        tokenize(markdown).map { token in
            switch token {
            case .text(let s), .strong(let s), .emphasis(let s), .code(let s), .strike(let s):
                return s
            case .link(let label, _):
                return label
            }
        }.joined()
    }

    public static func renderAttributed(
        _ markdown: String,
        theme: KuroTheme,
        strikethroughAll: Bool = false,
        fontSize: CGFloat = 13
    ) -> AttributedString {
        var result = AttributedString()
        for token in tokenize(markdown) {
            var part: AttributedString
            switch token {
            case .text(let s):
                part = AttributedString(s)
            case .strong(let s):
                part = AttributedString(s)
                part.font = .system(size: fontSize, weight: .semibold)
            case .emphasis(let s):
                part = AttributedString(s)
                part.font = .system(size: fontSize).italic()
            case .code(let s):
                part = AttributedString("\u{00A0}\(s)\u{00A0}")
                part.font = .system(size: max(11, fontSize - 1), design: .monospaced)
                part.backgroundColor = theme.muted
            case .strike(let s):
                part = AttributedString(s)
                part.strikethroughStyle = .single
                part.foregroundColor = theme.mutedForeground
            case .link(let label, let url):
                part = AttributedString(label)
                part.link = url
                part.foregroundColor = theme.primary
                part.underlineStyle = .single
            }
            if strikethroughAll {
                part.strikethroughStyle = .single
                part.foregroundColor = theme.mutedForeground
            }
            result.append(part)
        }
        return result
    }

    private static func parseDelimited(
        _ slice: Substring,
        marker: String,
        allowEmpty: Bool,
        unescape: Bool
    ) -> (content: String, after: String.Index)? {
        let start = slice.index(slice.startIndex, offsetBy: marker.count)
        guard start < slice.endIndex else { return nil }
        if !unescape {
            guard let close = slice[start...].range(of: marker) else { return nil }
            let inner = String(slice[start..<close.lowerBound])
            if !allowEmpty && inner.isEmpty { return nil }
            if inner.contains("\n") { return nil }
            return (inner, close.upperBound)
        }
        var content = ""
        var cur = start
        while cur < slice.endIndex {
            if slice[cur] == "\n" { return nil }
            if slice[cur...].hasPrefix(marker) {
                if !allowEmpty && content.isEmpty { return nil }
                return (content, slice.index(cur, offsetBy: marker.count))
            }
            if let (escaped, after) = escapedPunctuation(in: slice, at: cur) {
                content.append(escaped)
                cur = after
                continue
            }
            content.append(slice[cur])
            cur = slice.index(after: cur)
        }
        return nil
    }

    private static func parseSingleAsterisk(_ slice: Substring) -> (content: String, after: String.Index)? {
        let start = slice.index(after: slice.startIndex)
        guard start < slice.endIndex, slice[start] != " " else { return nil }
        var content = ""
        var cur = start
        while cur < slice.endIndex {
            if slice[cur] == "\n" { return nil }
            if slice[cur] == "*" {
                if !content.isEmpty, content.last != " " {
                    return (content, slice.index(after: cur))
                }
            } else if let (escaped, after) = escapedPunctuation(in: slice, at: cur) {
                content.append(escaped)
                cur = after
                continue
            }
            content.append(slice[cur])
            cur = slice.index(after: cur)
        }
        return nil
    }

    private static func parseLink(_ slice: Substring) -> (label: String, rawURL: String, after: String.Index)? {
        let labelStart = slice.index(after: slice.startIndex)
        var label = ""
        var cur = labelStart
        var closeBracket: String.Index?
        while cur < slice.endIndex {
            if slice[cur] == "\n" { return nil }
            if slice[cur] == "]" {
                closeBracket = cur
                break
            }
            if let (escaped, after) = escapedPunctuation(in: slice, at: cur) {
                label.append(escaped)
                cur = after
                continue
            }
            label.append(slice[cur])
            cur = slice.index(after: cur)
        }
        guard let closeBracket else { return nil }
        let afterBracket = slice.index(after: closeBracket)
        guard !label.isEmpty, afterBracket < slice.endIndex, slice[afterBracket] == "(" else {
            return nil
        }
        let urlStart = slice.index(after: afterBracket)
        var urlCur = urlStart
        var nestedOpen = false
        while urlCur < slice.endIndex {
            let ch = slice[urlCur]
            if ch.isWhitespace || ch == "\n" { return nil }
            if ch == "(" {
                if nestedOpen { return nil }
                nestedOpen = true
            } else if ch == ")" {
                if nestedOpen {
                    nestedOpen = false
                } else {
                    let rawURL = String(slice[urlStart..<urlCur])
                    guard !rawURL.isEmpty else { return nil }
                    return (label, rawURL, slice.index(after: urlCur))
                }
            }
            urlCur = slice.index(after: urlCur)
        }
        return nil
    }
}

public struct KuroInlineMarkdownText: View {
    @Environment(\.kuroTheme) private var theme
    public let markdown: String
    public let strikethrough: Bool
    public let fontSize: CGFloat
    public let onOpenURL: ((URL) -> Void)?

    public init(
        _ markdown: String,
        strikethrough: Bool = false,
        fontSize: CGFloat = 13,
        onOpenURL: ((URL) -> Void)? = nil
    ) {
        self.markdown = markdown
        self.strikethrough = strikethrough
        self.fontSize = fontSize
        self.onOpenURL = onOpenURL
    }

    public var body: some View {
        Text(KuroMarkdownParser.renderAttributed(markdown, theme: theme, strikethroughAll: strikethrough, fontSize: fontSize))
            .font(.system(size: fontSize))
            .foregroundStyle(strikethrough ? theme.mutedForeground : theme.foreground)
            .tint(theme.primary)
            .fixedSize(horizontal: false, vertical: true)
            .environment(\.openURL, OpenURLAction { url in
                if let onOpenURL {
                    onOpenURL(url)
                    return .handled
                }
                return .systemAction
            })
    }
}

public typealias InlineMarkdownParser = KuroMarkdownParser

