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

    private static let unconditionalSecretSuffixes = [
        "token", "secret", "password", "passwd", "signature", "credential", "credentials",
        "bearer", "jwt", "apikey", "sessionid", "privatekey", "accesskey", "authorization",
        "googleaccessid", "secretkey", "authkey", "authcode", "accesscode", "signingkey",
        "subscriptionkey", "clientkey", "masterkey", "sharedkey", "encryptionkey",
    ]
    private static let boundedSecretSuffixes = [
        "st", "sp", "se", "sr", "sv", "spr", "sid", "pat", "exp", "key", "code",
        "auth", "sig", "sas", "cookie", "policy", "expires", "expiry", "pwd",
        "session", "session_id", "api_key", "key-pair-id",
    ]
    private static let secretParamPrefixes = [
        "x-amz-", "x-goog-", "x-ms-", "aws", "gh_", "oauth_", "auth_", "cf-",
    ]
    private static let secretValuePrefixes = [
        "ghp_", "github_pat_", "xoxb-", "xoxp-", "sk-", "AIza", "AKIA",
    ]
    private static let obsidianOpenKeys: Set<String> = [
        "vault", "file", "path", "block", "heading",
    ]

    private static func hexNibble(_ byte: UInt8) -> UInt8? {
        switch byte {
        case UInt8(ascii: "0")...UInt8(ascii: "9"): return byte - UInt8(ascii: "0")
        case UInt8(ascii: "a")...UInt8(ascii: "f"): return byte - UInt8(ascii: "a") + 10
        case UInt8(ascii: "A")...UInt8(ascii: "F"): return byte - UInt8(ascii: "A") + 10
        default: return nil
        }
    }

    private static func percentDecoded(_ raw: String) -> String {
        let utf8 = Array(raw.utf8); var out: [UInt8] = []; out.reserveCapacity(utf8.count); var i = 0
        while i < utf8.count {
            if utf8[i] == UInt8(ascii: "%"), i + 2 < utf8.count,
               let hi = hexNibble(utf8[i + 1]), let lo = hexNibble(utf8[i + 2]) {
                out.append((hi << 4) | lo); i += 3
            } else { out.append(utf8[i]); i += 1 }
        }
        return String(decoding: out, as: UTF8.self)
    }

    private static func isForbiddenScalar(_ s: Unicode.Scalar) -> Bool {
        CharacterSet.controlCharacters.contains(s) || (0x202A...0x202E).contains(s.value) || (0x2066...0x2069).contains(s.value)
    }

    private static func splitFirstScalar(_ v: Substring.UnicodeScalarView, by sep: Unicode.Scalar) -> (Substring.UnicodeScalarView, Substring.UnicodeScalarView)? {
        guard let i = v.firstIndex(of: sep) else { return nil }; return (v[..<i], v[v.index(after: i)...])
    }

    private static func splitScalars(_ v: Substring.UnicodeScalarView, omittingEmpty: Bool = false, where isSep: (Unicode.Scalar) -> Bool) -> [Substring.UnicodeScalarView] {
        var out: [Substring.UnicodeScalarView] = []; var s = v.startIndex, c = s
        while c < v.endIndex {
            if isSep(v[c]) { if !omittingEmpty || s < c { out.append(v[s..<c]) }; c = v.index(after: c); s = c }
            else { c = v.index(after: c) }
        }
        if !omittingEmpty || s < c { out.append(v[s..<c]) }; return out
    }

    private static func trimScalars(_ v: Substring.UnicodeScalarView, leadingOnly: Bool = false) -> Substring.UnicodeScalarView {
        let s = v.drop(while: { CharacterSet.whitespacesAndNewlines.contains($0) }); if leadingOnly { return s }
        var e = s.endIndex
        while e > s.startIndex {
            let p = s.index(before: e); if CharacterSet.whitespacesAndNewlines.contains(s[p]) { e = p } else { break }
        }
        return s[..<e]
    }

    private static func asciiLower(_ s: Unicode.Scalar) -> Unicode.Scalar {
        (65...90).contains(s.value) ? Unicode.Scalar(s.value + 32)! : s
    }

    private static func hasScalarPrefix(_ v: Substring.UnicodeScalarView, _ p: String, ci: Bool = false) -> Bool {
        var i = v.startIndex
        for ch in p.unicodeScalars {
            guard i < v.endIndex, (ci ? asciiLower(v[i]) : v[i]) == ch else { return false }
            i = v.index(after: i)
        }
        return true
    }

    private static func hasScalarSuffix(_ v: Substring.UnicodeScalarView, _ s: String, bounded: Bool) -> Bool {
        let suf = Array(s.unicodeScalars)
        guard v.count >= suf.count else { return false }
        var c = v.endIndex
        for ch in suf.reversed() {
            c = v.index(before: c)
            if asciiLower(v[c]) != ch { return false }
        }
        if !bounded || c == v.startIndex { return true }
        let prev = v[v.index(before: c)]
        return prev == "_" || prev == "-" || prev == "."
    }

    private static func containsASCIILower(_ v: Substring.UnicodeScalarView, _ needle: String) -> Bool {
        let n = Array(needle.unicodeScalars)
        var i = v.startIndex
        while i < v.endIndex {
            var c = i, k = 0
            while k < n.count, c < v.endIndex, asciiLower(v[c]) == n[k] { c = v.index(after: c); k += 1 }
            if k == n.count { return true }
            i = v.index(after: i)
        }
        return false
    }

    private static func isURLSafeASCII(_ s: Unicode.Scalar, allowHash: Bool) -> Bool {
        let v = s.value
        if (0x41...0x5A).contains(v) || (0x61...0x7A).contains(v) || (0x30...0x39).contains(v) { return true }
        if v == 0x23 { return allowHash }
        return "!$&'()*+,-./:;=?@_~".unicodeScalars.contains(s)
    }

    private static func encodeURLScalars(_ v: Substring.UnicodeScalarView, encodeHash: Bool = false) -> String {
        var out = ""
        var i = v.startIndex
        while i < v.endIndex {
            let s = v[i]
            if s == "%" {
                let n1 = v.index(after: i)
                let n2 = n1 < v.endIndex ? v.index(after: n1) : v.endIndex
                if n2 < v.endIndex, v[n1].isASCII, v[n2].isASCII,
                   hexNibble(UInt8(v[n1].value)) != nil, hexNibble(UInt8(v[n2].value)) != nil {
                    out += "%" + String(v[n1]) + String(v[n2])
                    i = v.index(after: n2); continue
                }
            }
            if isURLSafeASCII(s, allowHash: !encodeHash) {
                out.unicodeScalars.append(s)
            } else {
                for b in String(s).utf8 { out += String(format: "%%%02X", b) }
            }
            i = v.index(after: i)
        }
        return out
    }

    private static func isSecretQuerySubpair(_ pair: Substring.UnicodeScalarView) -> Bool {
        let (rawKey, rawVal) = splitFirstScalar(pair, by: "=") ?? (pair, "".unicodeScalars[...])
        let decodedKey = percentDecoded(String(rawKey))
        let keyScalars = trimScalars(decodedKey.unicodeScalars[...])
        for seg in splitScalars(keyScalars, omittingEmpty: true, where: { $0 == "[" || $0 == "]" }) {
            if unconditionalSecretSuffixes.contains(where: { hasScalarSuffix(seg, $0, bounded: false) }) { return true }
            if boundedSecretSuffixes.contains(where: { hasScalarSuffix(seg, $0, bounded: true) }) { return true }
            if secretParamPrefixes.contains(where: { hasScalarPrefix(seg, $0, ci: true) }) { return true }
        }
        if secretParamPrefixes.contains(where: { hasScalarPrefix(keyScalars, $0, ci: true) }) { return true }
        let decodedVal = percentDecoded(String(rawVal))
        let trimmedVal = trimScalars(decodedVal.unicodeScalars[...], leadingOnly: true)
        if secretValuePrefixes.contains(where: { hasScalarPrefix(trimmedVal, $0) }) { return true }
        return hasScalarPrefix(trimmedVal, "eyJ") && trimmedVal.filter({ $0 == "." }).count == 2
    }

    private static func isSecretQueryPair(_ pair: Substring.UnicodeScalarView) -> Bool {
        splitScalars(pair, omittingEmpty: true) { $0 == ";" }.contains(where: isSecretQuerySubpair)
    }

    public static func sanitizeExternalURL(_ raw: String) -> URL? {
        guard !raw.isEmpty, raw.utf8.count <= 2048 else { return nil }
        for scalar in raw.unicodeScalars where isForbiddenScalar(scalar) { return nil }
        let trimmed = trimScalars(raw.unicodeScalars[...])
        guard !trimmed.isEmpty else { return nil }
        if hasScalarPrefix(trimmed, "mailto:", ci: true) {
            let cutIdx = trimmed.firstIndex(where: { $0 == "?" || $0 == "#" }) ?? trimmed.endIndex
            let body = trimScalars(trimmed[..<cutIdx].dropFirst(7))
            return body.isEmpty ? nil : URL(string: "mailto:" + encodeURLScalars(body, encodeHash: true))
        }
        if hasScalarPrefix(trimmed, "obsidian://open?", ci: true) {
            let query = trimmed.dropFirst(16)
            guard !query.isEmpty else { return nil }
            var hasVault = false
            for pair in splitScalars(query, omittingEmpty: false, where: { $0 == "&" }) {
                guard let (key, val) = splitFirstScalar(pair, by: "="),
                      obsidianOpenKeys.contains(String(key)), !val.contains("#") else { return nil }
                if String(key) == "vault" {
                    let decodedVault = percentDecoded(String(val))
                    guard !trimScalars(decodedVault.unicodeScalars[...]).isEmpty else { return nil }
                    hasVault = true
                }
            }
            return hasVault ? URL(string: "obsidian://open?" + encodeURLScalars(query, encodeHash: true)) : nil
        }
        let schemeLen = hasScalarPrefix(trimmed, "https://", ci: true) ? 8 : (hasScalarPrefix(trimmed, "http://", ci: true) ? 7 : 0)
        guard schemeLen > 0 else { return nil }
        let afterScheme = trimmed.dropFirst(schemeLen)
        let authEnd = afterScheme.firstIndex(where: { $0 == "/" || $0 == "?" || $0 == "#" }) ?? afterScheme.endIndex
        let decodedAuth = percentDecoded(String(afterScheme[..<authEnd]))
        let authScalars = decodedAuth.unicodeScalars
        guard !authScalars.isEmpty, authScalars.first != ":", !authScalars.contains(where: {
            $0 == "@" || $0 == "\\" || $0 == "/" || $0 == "?" || $0 == "#" || CharacterSet.whitespacesAndNewlines.contains($0) || isForbiddenScalar($0)
        }) else { return nil }
        let (base, fragment) = splitFirstScalar(trimmed, by: "#").map { ($0.0, Optional($0.1)) } ?? (trimmed, nil)
        if let fragment {
            let decodedFrag = percentDecoded(String(fragment)).unicodeScalars[...]
            if ["access_token=", "id_token=", "token=", "code=", "secret="].contains(where: { containsASCIILower(decodedFrag, $0) }) { return nil }
        }
        let (path, query) = splitFirstScalar(base, by: "?") ?? (base, "".unicodeScalars[...])
        let kept = splitScalars(query, omittingEmpty: true) { $0 == "&" }.filter { !isSecretQueryPair($0) }
        var sanitized = String(trimmed[..<authEnd]) + encodeURLScalars(path[authEnd...])
        if !kept.isEmpty { sanitized += "?" + kept.map { encodeURLScalars($0, encodeHash: true) }.joined(separator: "&") }
        if let fragment { sanitized += "#" + encodeURLScalars(fragment, encodeHash: true) }
        guard let url = URL(string: sanitized),
              url.user == nil, url.password == nil, !(url.host ?? "").isEmpty else { return nil }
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
                    if let safe = sanitizeExternalURL(parsed.rawURL) { flushPlain(); tokens.append(.link(label: parsed.label, url: safe)) }
                    else { plainBuffer.append(parsed.label) }
                    idx = parsed.after; continue
                }
            }
            if rest.hasPrefix("`"), let parsed = parseDelimited(rest, marker: "`", allowEmpty: false, unescape: false) {
                flushPlain(); tokens.append(.code(parsed.content)); idx = parsed.after; continue
            }
            if rest.hasPrefix("**"), let parsed = parseDelimited(rest, marker: "**", allowEmpty: false, unescape: true) {
                flushPlain(); tokens.append(.strong(parsed.content)); idx = parsed.after; continue
            }
            if rest.hasPrefix("~~"), let parsed = parseDelimited(rest, marker: "~~", allowEmpty: false, unescape: true) {
                flushPlain(); tokens.append(.strike(parsed.content)); idx = parsed.after; continue
            }
            if rest.hasPrefix("*"), !rest.hasPrefix("**"), let parsed = parseSingleAsterisk(rest) {
                flushPlain(); tokens.append(.emphasis(parsed.content)); idx = parsed.after; continue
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

    public init(_ markdown: String, strikethrough: Bool = false, fontSize: CGFloat = 13, onOpenURL: ((URL) -> Void)? = nil) {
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
                guard let onOpenURL else { return .systemAction }
                onOpenURL(url)
                return .handled
            })
    }
}

public typealias InlineMarkdownParser = KuroMarkdownParser

