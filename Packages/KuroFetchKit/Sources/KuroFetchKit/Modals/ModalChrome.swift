import Shelfwake
import SwiftUI

#if canImport(AppKit) && !targetEnvironment(macCatalyst)
import AppKit
#elseif canImport(UIKit)
import UIKit
#endif

enum KuroClipboard {
    static func copy(_ text: String) {
        #if canImport(AppKit) && !targetEnvironment(macCatalyst)
        NSPasteboard.general.clearContents()
        NSPasteboard.general.setString(text, forType: .string)
        #elseif canImport(UIKit)
        UIPasteboard.general.string = text
        #endif
    }
}

struct KuroSheetContainer<BodyContent: View, FooterContent: View>: View {
    @Environment(\.kuroTheme) private var theme
    let title: String
    let closeDisabled: Bool
    let maxWidth: CGFloat
    let contentSized: Bool
    let onClose: () -> Void
    @ViewBuilder let content: () -> BodyContent
    @ViewBuilder let footer: () -> FooterContent

    init(
        title: String,
        closeDisabled: Bool = false,
        maxWidth: CGFloat = 560,
        contentSized: Bool = false,
        onClose: @escaping () -> Void,
        @ViewBuilder content: @escaping () -> BodyContent,
        @ViewBuilder footer: @escaping () -> FooterContent = { EmptyView() }
    ) {
        self.title = title
        self.closeDisabled = closeDisabled
        self.maxWidth = maxWidth
        self.contentSized = contentSized
        self.onClose = onClose
        self.content = content
        self.footer = footer
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            HStack(spacing: ShelfwakeSpacing.sm) {
                Text(title)
                    .font(.system(size: 16, weight: .semibold))
                    .foregroundStyle(theme.foreground)
                Spacer(minLength: ShelfwakeSpacing.xs)
                Button {
                    onClose()
                } label: {
                    Image(systemName: "xmark")
                        .font(.system(size: 12, weight: .semibold))
                        .foregroundStyle(theme.foreground)
                        .frame(width: 26, height: 26)
                        .background(theme.muted, in: Circle())
                        .overlay(Circle().stroke(theme.border, lineWidth: 1))
                }
                .buttonStyle(.plain)
                .disabled(closeDisabled)
                .keyboardShortcut(.escape, modifiers: [])
                .accessibilityLabel("Close \(title)")
            }
            .padding(.horizontal, ShelfwakeSpacing.lg)
            .padding(.vertical, ShelfwakeSpacing.sm)

            Divider().overlay(theme.border)

            if contentSized {
                ViewThatFits(in: .vertical) {
                    bodyStack
                    ScrollView { bodyStack }
                        .scrollIndicators(.visible)
                        .frame(maxHeight: 540)
                }
            } else {
                ScrollView {
                    bodyStack
                }
                .scrollIndicators(.visible)
                .frame(maxHeight: 572)
                .overlay(alignment: .bottom) {
                    LinearGradient(
                        colors: [theme.cardSurface.opacity(0), theme.cardSurface],
                        startPoint: .top,
                        endPoint: .bottom
                    )
                    .frame(height: 24)
                    .allowsHitTesting(false)
                }
            }

            if FooterContent.self != EmptyView.self {
                Divider().overlay(theme.border)
                HStack(spacing: ShelfwakeSpacing.xs) {
                    Spacer()
                    footer()
                }
                .padding(.horizontal, ShelfwakeSpacing.lg)
                .padding(.vertical, ShelfwakeSpacing.sm)
            }
        }
        .frame(minWidth: 320, idealWidth: maxWidth, maxWidth: maxWidth)
        .background(theme.cardSurface)
        .foregroundStyle(theme.foreground)
    }

    private var bodyStack: some View {
        VStack(alignment: .leading, spacing: ShelfwakeSpacing.md) {
            content()
        }
        .padding(.horizontal, ShelfwakeSpacing.lg)
        .padding(.top, ShelfwakeSpacing.md)
        .padding(.bottom, contentSized ? ShelfwakeSpacing.lg : 28)
        .frame(maxWidth: .infinity, alignment: .leading)
    }
}

private struct KuroActionButtonStyle: ButtonStyle {
    let disabled: Bool

    func makeBody(configuration: Configuration) -> some View {
        configuration.label
            .opacity(!disabled && configuration.isPressed ? 0.85 : 1.0)
    }
}

struct KuroPrimaryActionButton: View {
    @Environment(\.kuroTheme) private var theme
    let title: String
    let tint: Color?
    let disabled: Bool
    let action: () -> Void

    init(_ title: String, tint: Color? = nil, disabled: Bool = false, action: @escaping () -> Void) {
        self.title = title
        self.tint = tint
        self.disabled = disabled
        self.action = action
    }

    var body: some View {
        let fill = disabled ? theme.muted : (tint ?? theme.primary)
        let labelColor = disabled ? theme.mutedForeground : theme.primaryForeground
        return Button(action: action) {
            Text(title)
                .font(.system(size: 12.5, weight: .semibold))
                .foregroundStyle(labelColor)
                .padding(.horizontal, 13)
                .padding(.vertical, 6.5)
                .background(fill, in: RoundedRectangle(cornerRadius: ShelfwakeRadius.sm, style: .continuous))
                .overlay(
                    RoundedRectangle(cornerRadius: ShelfwakeRadius.sm, style: .continuous)
                        .stroke(disabled ? theme.input : .clear, lineWidth: 1)
                )
        }
        .buttonStyle(KuroActionButtonStyle(disabled: disabled))
        .disabled(disabled)
    }
}

struct KuroSecondaryActionButton: View {
    @Environment(\.kuroTheme) private var theme
    let title: String
    let disabled: Bool
    let action: () -> Void

    init(_ title: String, disabled: Bool = false, action: @escaping () -> Void) {
        self.title = title
        self.disabled = disabled
        self.action = action
    }

    var body: some View {
        Button(action: action) {
            Text(title)
                .font(.system(size: 12, weight: .medium))
                .foregroundStyle(disabled ? theme.mutedForeground : theme.foreground)
                .padding(.horizontal, 11)
                .padding(.vertical, 5.5)
                .background(
                    disabled ? theme.muted : theme.elevated,
                    in: RoundedRectangle(cornerRadius: ShelfwakeRadius.sm, style: .continuous)
                )
                .overlay(
                    RoundedRectangle(cornerRadius: ShelfwakeRadius.sm, style: .continuous)
                        .stroke(disabled ? theme.input : theme.border, lineWidth: 1)
                )
        }
        .buttonStyle(KuroActionButtonStyle(disabled: disabled))
        .disabled(disabled)
    }
}

struct KuroSegmentedBar<Option: Hashable>: View {
    @Environment(\.kuroTheme) private var theme
    let options: [(value: Option, label: String)]
    let selected: Option
    let onSelect: (Option) -> Void

    var body: some View {
        HStack(spacing: 4) {
            ForEach(options, id: \.value) { item in
                let isSelected = selected == item.value
                Button {
                    onSelect(item.value)
                } label: {
                    Text(item.label)
                        .font(.system(size: 12, weight: isSelected ? .semibold : .medium))
                        .padding(.horizontal, 12)
                        .padding(.vertical, 5)
                        .background(
                            isSelected ? theme.primarySoft : Color.clear,
                            in: RoundedRectangle(cornerRadius: ShelfwakeRadius.sm, style: .continuous)
                        )
                        .foregroundStyle(isSelected ? theme.primary : theme.mutedForeground)
                        .overlay(
                            RoundedRectangle(cornerRadius: ShelfwakeRadius.sm, style: .continuous)
                                .stroke(isSelected ? theme.primaryTintBorder : .clear, lineWidth: 1)
                        )
                }
                .buttonStyle(.plain)
                .accessibilityAddTraits(isSelected ? .isSelected : [])
            }
        }
        .padding(3)
        .background(theme.muted, in: RoundedRectangle(cornerRadius: ShelfwakeRadius.md, style: .continuous))
        .overlay(
            RoundedRectangle(cornerRadius: ShelfwakeRadius.md, style: .continuous)
                .stroke(theme.border, lineWidth: 1)
        )
    }
}

extension View {
    func kuroModalInput(_ theme: KuroTheme, fontSize: CGFloat = 13) -> some View {
        self
            .textFieldStyle(.plain)
            .font(.system(size: fontSize))
            .foregroundStyle(theme.foreground)
            .padding(.horizontal, 10)
            .padding(.vertical, 7)
            .background(theme.background, in: RoundedRectangle(cornerRadius: ShelfwakeRadius.sm, style: .continuous))
            .overlay(
                RoundedRectangle(cornerRadius: ShelfwakeRadius.sm, style: .continuous)
                    .stroke(theme.border, lineWidth: 1)
            )
    }
}
