// Buttons and controls drawn in the app's own look (tokens.components.*), not system styling.
import AppKit
import RedStringUI
import SwiftUI

// MARK: buttons (§1.5)

enum ButtonKind { case normal, primary, accent }

struct Palettes {
    static let normal = ButtonPalette(Th.tokens, "normal")
    static let primary = ButtonPalette(Th.tokens, "primary")
    static let accent = ButtonPalette(Th.tokens, "accent")
    static func of(_ k: ButtonKind) -> ButtonPalette { k == .primary ? primary : k == .accent ? accent : normal }
}

/// The app's button: rest / hover / pressed / disabled colours from tokens.
struct RButtonStyle: ButtonStyle {
    var kind: ButtonKind = .normal
    var padding = EdgeInsets(top: 6, leading: 12, bottom: 7, trailing: 12)
    var fontSize: CGFloat = 14
    var fill = false

    func makeBody(configuration: Configuration) -> some View {
        RButtonBody(configuration: configuration, kind: kind, padding: padding, fontSize: fontSize, fill: fill)
    }
}

struct RButtonBody: View {
    let configuration: ButtonStyleConfiguration
    let kind: ButtonKind
    let padding: EdgeInsets
    let fontSize: CGFloat
    let fill: Bool
    @Environment(\.isEnabled) var enabled
    @State var hover = false

    var body: some View {
        let pal = Palettes.of(kind)
        let s = !enabled ? pal.disabled : configuration.isPressed ? pal.pressed : hover ? pal.hover : pal.rest
        return configuration.label
            .font(Fonts.ui(fontSize))
            .foregroundColor(Color(s.fg))
            .lineLimit(1)
            .winLine(fontSize)
            .padding(padding)
            .padding(1) // the 1px border, outside the padding as in WinUI
            .frame(maxWidth: fill ? .infinity : nil)
            .background(RoundedRectangle(cornerRadius: 4).fill(Color(s.bg)))
            .overlay(RoundedRectangle(cornerRadius: 4).strokeBorder(Color(s.border), lineWidth: 1))
            .contentShape(Rectangle())
            .onHover { hover = $0 }
    }
}

/// Act(title, action, primary, icon).
struct Act: View {
    var title: String
    var icon: Icon? = nil
    var primary = false
    var fill = false
    var fontSize: CGFloat = 14
    var padding = EdgeInsets(top: 6, leading: 12, bottom: 7, trailing: 12)
    var action: () -> Void

    init(_ title: String, icon: Icon? = nil, primary: Bool = false, fill: Bool = false, fontSize: CGFloat = 14,
         padding: EdgeInsets = EdgeInsets(top: 6, leading: 12, bottom: 7, trailing: 12), action: @escaping () -> Void) {
        self.title = title; self.icon = icon; self.primary = primary; self.fill = fill
        self.fontSize = fontSize; self.padding = padding; self.action = action
    }

    var body: some View {
        Button(action: action) {
            if let icon {
                HStack(spacing: 8) {
                    Image(systemName: icon.name).font(.system(size: 13))
                    Text(verbatim: title)
                }
            } else {
                Text(verbatim: title)
            }
        }
        .buttonStyle(RButtonStyle(kind: primary ? .primary : .normal, padding: padding, fontSize: fontSize, fill: fill))
        .accessibilityLabel(title)
    }
}

/// Small chip-like buttons (copilot prompts, Discover "Try", possible names).
func SmallAct(_ title: String, icon: Icon? = nil, padding: EdgeInsets = EdgeInsets(top: 3, leading: 9, bottom: 4, trailing: 9),
              action: @escaping () -> Void) -> Act {
    Act(title, icon: icon, fontSize: 12.5, padding: padding, action: action)
}

/// IconButton(glyph, name, action): glyph 13, padding [8, 7, 8, 7]; tooltip and name = name.
struct IconButton: View {
    var icon: Icon
    var name: String
    var action: () -> Void
    init(_ icon: Icon, _ name: String, action: @escaping () -> Void) { self.icon = icon; self.name = name; self.action = action }
    var body: some View {
        Button(action: action) { Image(systemName: icon.name).font(.system(size: 13)).frame(minWidth: 13, minHeight: 13) }
            .buttonStyle(RButtonStyle(padding: EdgeInsets(top: 7, leading: 8, bottom: 7, trailing: 8)))
            .help(name)
            .accessibilityLabel(name)
    }
}

/// Tile colours. Given colours: pressed = rest and the border is used in every state.
struct TileColors {
    var rest: Color = Th.surface
    var hover: Color = Th.raised
    var border: Color? = nil

    static let plain = TileColors()
    static let selectedSoft = TileColors(rest: Th.selectedBg, hover: Th.selectedHover, border: Th.selectedBorder)
    static let selectedCard = TileColors(rest: Th.selectedBg, hover: Th.selectedBg, border: Th.yarn)
    static let openHit = TileColors(rest: Th.selectedBg, hover: Th.raised, border: Th.selectedBorder)
}

struct TileStyle: ButtonStyle {
    var colors = TileColors.plain
    var padding = EdgeInsets(top: 12, leading: 14, bottom: 12, trailing: 14)
    func makeBody(configuration: Configuration) -> some View { TileBody(configuration: configuration, colors: colors, padding: padding) }
}

struct TileBody: View {
    let configuration: ButtonStyleConfiguration
    let colors: TileColors
    let padding: EdgeInsets
    @Environment(\.isEnabled) var enabled
    @State var hover = false
    var body: some View {
        let bg = configuration.isPressed ? colors.rest : hover ? colors.hover : colors.rest
        let border = colors.border ?? (hover && !configuration.isPressed ? Th.tileHoverBorder : Th.edge)
        return configuration.label
            .foregroundColor(hover ? Th.white : Th.ink)
            .frame(maxWidth: .infinity, alignment: .leading)
            .padding(padding)
            .padding(1) // the 1px border, outside the padding as in WinUI
            .background(RoundedRectangle(cornerRadius: 6).fill(bg))
            .overlay(RoundedRectangle(cornerRadius: 6).strokeBorder(border, lineWidth: 1))
            .contentShape(Rectangle())
            .onHover { hover = $0 }
            .opacity(enabled ? 1 : 0.6)
    }
}

/// Tile(content, name, action, colours).
struct Tile<Content: View>: View {
    var name: String
    var colors = TileColors.plain
    var padding = EdgeInsets(top: 12, leading: 14, bottom: 12, trailing: 14)
    var action: () -> Void
    @ViewBuilder var content: () -> Content
    init(_ name: String, colors: TileColors = .plain, padding: EdgeInsets = EdgeInsets(top: 12, leading: 14, bottom: 12, trailing: 14),
         action: @escaping () -> Void, @ViewBuilder content: @escaping () -> Content) {
        self.name = name; self.colors = colors; self.padding = padding; self.action = action; self.content = content
    }
    var body: some View {
        Button(action: action) { content().frame(maxWidth: .infinity, alignment: .leading) }
            .buttonStyle(TileStyle(colors: colors, padding: padding))
            .accessibilityLabel(name)
    }
}

// MARK: header above a control (WinUI Header)

struct Header<Content: View>: View {
    var text: String?
    @ViewBuilder var content: () -> Content
    init(_ text: String?, @ViewBuilder _ content: @escaping () -> Content) { self.text = text; self.content = content }
    var body: some View {
        VStack(alignment: .leading, spacing: 8) {
            if let text { Txt(text, 14, Th.c("components.textBox.header.color")) }
            content()
        }
    }
}

// MARK: toggle switch (WinUI ToggleSwitch)

enum StateText { case onOff, none, custom(String, String) }

struct RToggle: View {
    var header: String?
    var isOn: Bool
    var stateText: StateText = .onOff
    var accessibleName: String?
    var onChange: (Bool) -> Void
    @State var hover = false

    init(_ header: String?, isOn: Bool, stateText: StateText = .onOff, accessibleName: String? = nil, onChange: @escaping (Bool) -> Void) {
        self.header = header; self.isOn = isOn; self.stateText = stateText; self.accessibleName = accessibleName; self.onChange = onChange
    }

    var label: String? {
        switch stateText {
        case .onOff: return isOn ? str("common.on") : str("common.off")
        case .none: return nil
        case .custom(let on, let off): return isOn ? on : off
        }
    }

    var body: some View {
        Header(header) {
            Button { onChange(!isOn) } label: {
                HStack(spacing: 12) {
                    ZStack(alignment: isOn ? .trailing : .leading) {
                        Capsule().fill(isOn ? Th.c("components.toggle.on.track") : Th.c("components.toggle.off.track"))
                        Capsule().strokeBorder(isOn ? Th.c("components.toggle.on.trackBorder") : Th.c("components.toggle.off.trackBorder"), lineWidth: 1)
                        Circle().fill(isOn ? Th.c("components.toggle.on.knob") : Th.c("components.toggle.off.knob"))
                            .frame(width: hover ? 14 : 12, height: hover ? 14 : 12)
                            .padding(.horizontal, hover ? 3 : 4)
                    }
                    .frame(width: 40, height: 20)
                    if let label { Txt(label, 14) }
                }
                // WinUI's ToggleSwitch is 32 tall and keeps the 12 after the track without state text.
                .padding(.vertical, 6)
                .padding(.trailing, label == nil ? 12 : 0)
                .contentShape(Rectangle())
            }
            .buttonStyle(.plain)
            .onHover { hover = $0 }
            .accessibilityLabel(accessibleName ?? header ?? "")
            .accessibilityValue(isOn ? str("common.on") : str("common.off"))
        }
    }
}

// MARK: check box and radio

struct CheckBox: View {
    var label: String?
    var isOn: Bool
    var accessibleName: String?
    var onChange: (Bool) -> Void
    init(_ label: String?, isOn: Bool, accessibleName: String? = nil, onChange: @escaping (Bool) -> Void) {
        self.label = label; self.isOn = isOn; self.accessibleName = accessibleName; self.onChange = onChange
    }
    var body: some View {
        Button { onChange(!isOn) } label: {
            HStack(alignment: .top, spacing: 8) {
                ZStack {
                    RoundedRectangle(cornerRadius: 4).fill(isOn ? Th.c("components.checkBox.checked.bg") : Th.clear)
                    if !isOn { RoundedRectangle(cornerRadius: 4).strokeBorder(Th.c("components.checkBox.unchecked.border"), lineWidth: 1) }
                    if isOn { Image(systemName: "checkmark").font(.system(size: 11, weight: .bold)).foregroundColor(Th.c("components.checkBox.checked.glyph")) }
                }
                .frame(width: 20, height: 20)
                if let label { Txt(label, 14).padding(.top, 1) }
            }
            // WinUI CheckBox: at least 32 tall, box centred on the first line.
            .padding(.vertical, 6)
            .frame(minHeight: 32)
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .accessibilityLabel(accessibleName ?? label ?? "")
        .accessibilityValue(isOn ? str("common.on") : str("common.off"))
    }
}

struct Radio: View {
    var label: String
    var isOn: Bool
    var action: () -> Void
    var body: some View {
        Button(action: action) {
            HStack(spacing: 8) {
                ZStack {
                    Circle().strokeBorder(isOn ? Th.c("components.radio.dot") : Th.c("components.radio.ringOff"), lineWidth: isOn ? 5 : 1)
                }
                .frame(width: 20, height: 20)
                Txt(label, 14)
            }
            .padding(.vertical, 6)
            .frame(minHeight: 32)
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .accessibilityAddTraits(isOn ? .isSelected : [])
    }
}

// MARK: progress

struct ProgressBar: View {
    var value: Double // 0...1
    var track: Color? = Th.edge
    var height: CGFloat = 3
    var paused = false
    var accessibleName: String = ""
    var body: some View {
        GeometryReader { g in
            ZStack(alignment: .leading) {
                if let track {
                    RoundedRectangle(cornerRadius: height / 2).fill(track)
                } else {
                    Rectangle().fill(Th.c("color.winuiDefaultsUsed.controlStrongStroke")).frame(height: 1)
                }
                RoundedRectangle(cornerRadius: height / 2)
                    .fill(paused ? Th.c("components.progressBar.pausedFill") : Th.c("components.progressBar.fill"))
                    .frame(width: max(0, min(1, value)) * g.size.width)
            }
        }
        .frame(height: height)
        .accessibilityLabel(accessibleName)
        .accessibilityValue("\(Int(value * 100))")
    }
}

/// Indeterminate progress ring in the accent colour.
struct Ring: View {
    var size: CGFloat = 14
    @State var spin = false
    var body: some View {
        Circle()
            .trim(from: 0, to: 0.7)
            .stroke(Th.c("components.progressRing.color"), style: StrokeStyle(lineWidth: max(1.5, size / 8), lineCap: .round))
            .frame(width: size, height: size)
            .rotationEffect(.degrees(spin ? 360 : 0))
            .animation(.linear(duration: 1).repeatForever(autoreverses: false), value: spin)
            .onAppear { spin = true }
    }
}

// MARK: text boxes

struct Field: View {
    var header: String? = nil
    @Binding var text: String
    var placeholder: String = ""
    var secure = false
    var multiline: CGFloat? = nil
    var maxHeight: CGFloat? = nil
    var minWidth: CGFloat? = nil
    var accessibleName: String? = nil
    var foreground: Color? = nil
    var onSubmit: (() -> Void)? = nil
    var onFocusLost: (() -> Void)? = nil
    var autofocus = false
    @FocusState private var focused: Bool
    @State private var hover = false

    var body: some View {
        Header(header) {
            ZStack(alignment: .topLeading) {
                if text.isEmpty {
                    Text(verbatim: placeholder).font(Fonts.ui(14)).foregroundColor(Th.c("components.textBox.placeholder"))
                        .lineLimit(multiline == nil ? 1 : nil)
                        .padding(.leading, multiline == nil ? 0 : 5)
                        .allowsHitTesting(false)
                }
                editor
            }
            .padding(EdgeInsets(top: 5, leading: 10, bottom: 6, trailing: 6))
            .frame(minWidth: minWidth, minHeight: max(32, multiline ?? 0), maxHeight: maxHeight, alignment: .topLeading)
            .background(RoundedRectangle(cornerRadius: 4).fill(focused ? Th.c("components.textBox.focused.bg")
                                                               : hover ? Th.c("components.textBox.hover.bg") : Th.c("components.textBox.rest.bg")))
            .overlay(RoundedRectangle(cornerRadius: 4).strokeBorder(Th.c("components.textBox.rest.border"), lineWidth: 1))
            .overlay(alignment: .bottom) {
                if focused { Rectangle().fill(Th.accent).frame(height: 2).padding(.horizontal, 1) }
            }
            .clipShape(RoundedRectangle(cornerRadius: 4))
            .onHover { hover = $0 }
            .onChange(of: focused) { _, now in if !now { onFocusLost?() } }
            .onAppear { if autofocus { DispatchQueue.main.async { focused = true } } }
        }
    }

    @ViewBuilder var editor: some View {
        let fg = foreground ?? Th.c("components.textBox.rest.fg")
        if let m = multiline {
            TextEditor(text: $text)
                .font(Fonts.ui(14))
                .foregroundColor(fg)
                .scrollContentBackground(.hidden)
                .background(Color.clear)
                .frame(minHeight: max(0, m - 11))
                .focused($focused)
                .accessibilityLabel(accessibleName ?? header ?? placeholder)
        } else if secure {
            SecureField("", text: $text)
                .textFieldStyle(.plain).font(Fonts.ui(14)).foregroundColor(fg)
                .focused($focused)
                .onSubmit { onSubmit?() }
                .accessibilityLabel(accessibleName ?? header ?? placeholder)
        } else {
            TextField("", text: $text)
                .textFieldStyle(.plain).font(Fonts.ui(14)).foregroundColor(fg)
                .focused($focused)
                .onSubmit { onSubmit?() }
                .accessibilityLabel(accessibleName ?? header ?? placeholder)
        }
    }
}

/// AutoSuggestBox with a magnifier query button on the right.
struct SearchBox: View {
    @Binding var text: String
    var placeholder: String
    var accessibleName: String
    var onSubmit: () -> Void
    var body: some View {
        HStack(spacing: 0) {
            Field(text: $text, placeholder: placeholder, accessibleName: accessibleName, onSubmit: onSubmit)
                .overlay(alignment: .trailing) {
                    Button(action: onSubmit) { Image(systemName: Icon.search.name).font(.system(size: 13)).foregroundColor(Th.ink) }
                        .buttonStyle(.plain)
                        .padding(.trailing, 10)
                        .accessibilityLabel(accessibleName)
                }
        }
    }
}

// MARK: combo box (drop-down list drawn by the app)

struct Combo: View {
    var header: String? = nil
    var items: [String]
    var selected: Int
    var minWidth: CGFloat = 0
    var maxWidth: CGFloat? = nil
    var fill = false
    var accessibleName: String
    var tooltip: String? = nil
    /// Shown in the placeholder colour while nothing is chosen (WinUI PlaceholderText).
    var placeholder: String? = nil
    /// The border colour when it is not the usual one (amber: not the recommended setting, ui.md 11.3).
    var border: Color? = nil
    var onSelect: (Int) -> Void
    @State private var open = false
    @State private var hover = false
    @Environment(\.isEnabled) var enabled

    var body: some View {
        Header(header) {
            Button { open.toggle() } label: {
                HStack(spacing: 8) {
                    // Hugs the chosen item (at least minWidth wide); fills only when asked.
                    Text(verbatim: selected >= 0 && selected < items.count ? items[selected] : placeholder ?? "")
                        .font(Fonts.ui(14)).lineLimit(1).winLine(14)
                        .foregroundColor(selected >= 0 && selected < items.count || placeholder == nil
                                         ? (enabled ? Th.c("components.comboBox.rest.fg") : Th.c("components.button.normal.disabled.fg"))
                                         : Th.c("components.textBox.placeholder"))
                        .frame(minWidth: max(0, minWidth - 22 - 18), maxWidth: fill ? .infinity : maxWidth.map { max(0, $0 - 40) },
                               alignment: .leading)
                    Image(systemName: Icon.chevronDown.name).font(.system(size: 10))
                }
                .foregroundColor(enabled ? Th.c("components.comboBox.rest.fg") : Th.c("components.button.normal.disabled.fg"))
                .padding(EdgeInsets(top: 5, leading: 11, bottom: 6, trailing: 11))
                .frame(minHeight: 32, alignment: .leading)
                .background(RoundedRectangle(cornerRadius: 4).fill(!enabled ? Th.c("components.button.normal.disabled.bg")
                                                                   : hover ? Th.c("components.comboBox.hover.bg") : Th.c("components.comboBox.rest.bg")))
                .overlay(RoundedRectangle(cornerRadius: 4).strokeBorder(border ?? Th.c("components.comboBox.rest.border"), lineWidth: 1))
                .contentShape(Rectangle())
            }
            .buttonStyle(.plain)
            .onHover { hover = $0 }
            .help(tooltip ?? "")
            .accessibilityLabel(accessibleName)
            .accessibilityValue(selected >= 0 && selected < items.count ? items[selected] : "")
            .popover(isPresented: $open, arrowEdge: .bottom) {
                FlyoutList(items: items.enumerated().map { i, s in FlyoutItem(title: s, checked: i == selected) { onSelect(i) } }) { open = false }
            }
        }
    }
}

struct FlyoutItem: Identifiable {
    let id = UUID()
    var title: String
    var icon: Icon? = nil
    var checked = false
    var separator = false
    var bold = false
    var action: () -> Void = {}
    static var divider: FlyoutItem { FlyoutItem(title: "", separator: true) }
}

/// A menu / drop-down list in the app's own colours (menuFlyout tokens).
struct FlyoutList: View {
    var items: [FlyoutItem]
    var dismiss: () -> Void
    var body: some View {
        ScrollView(.vertical) {
            VStack(alignment: .leading, spacing: 0) {
                ForEach(items) { item in
                    if item.separator {
                        Rectangle().fill(Th.c("components.menuFlyout.separator")).frame(height: 1).padding(.vertical, 4)
                    } else {
                        FlyoutRow(item: item) { dismiss(); item.action() }
                    }
                }
            }
            .padding(4)
        }
        .frame(minWidth: 160, maxHeight: 420)
        .background(Th.c("components.menuFlyout.bg"))
    }
}

struct FlyoutRow: View {
    var item: FlyoutItem
    var action: () -> Void
    @State var hover = false
    var body: some View {
        Button(action: action) {
            HStack(spacing: 10) {
                if let icon = item.icon { Image(systemName: icon.name).font(.system(size: 14)).frame(width: 16) }
                Text(verbatim: item.title).font(Fonts.ui(14, item.bold ? .semibold : .regular)).lineLimit(1)
                Spacer(minLength: 0)
            }
            .foregroundColor(Th.ink)
            .padding(EdgeInsets(top: 8, leading: 11, bottom: 9, trailing: 11))
            .background(RoundedRectangle(cornerRadius: 4).fill(hover || item.checked ? Th.raised : Color.clear))
            .overlay(alignment: .leading) {
                if item.checked { RoundedRectangle(cornerRadius: 1.5).fill(Th.accent).frame(width: 3, height: 16) }
            }
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .onHover { hover = $0 }
    }
}

/// DropDownButton: a normal button with a small chevron that opens a flyout.
struct DropDown: View {
    var title: String
    var icon: Icon? = nil
    var items: () -> [FlyoutItem]
    var accessibleName: String? = nil
    var iconOnly = false
    @State private var open = false
    var body: some View {
        Button { open.toggle() } label: {
            HStack(spacing: 8) {
                if let icon { Image(systemName: icon.name).font(.system(size: 13)) }
                if !iconOnly {
                    Text(verbatim: title)
                    Image(systemName: Icon.chevronDown.name).font(.system(size: 8))
                }
            }
        }
        .buttonStyle(RButtonStyle(padding: iconOnly ? EdgeInsets(top: 7, leading: 8, bottom: 7, trailing: 8) : EdgeInsets(top: 6, leading: 12, bottom: 7, trailing: 12)))
        .help(iconOnly ? (accessibleName ?? title) : "")
        .accessibilityLabel(accessibleName ?? title)
        .popover(isPresented: $open, arrowEdge: .bottom) {
            FlyoutList(items: items()) { open = false }
        }
    }
}

// MARK: selector bar (tabs)

struct SelectorBar: View {
    var items: [(title: String, icon: Icon?)]
    var selected: Int
    var onSelect: (Int) -> Void
    var body: some View {
        HStack(spacing: 0) {
            ForEach(Array(items.enumerated()), id: \.offset) { i, item in
                SelectorItem(title: item.title, icon: item.icon, on: i == selected) { onSelect(i) }
            }
        }
    }
}

struct SelectorItem: View {
    var title: String
    var icon: Icon?
    var on: Bool
    var action: () -> Void
    @State var hover = false
    var body: some View {
        Button(action: action) {
            VStack(spacing: 8) {
                HStack(spacing: 8) {
                    if let icon { Image(systemName: icon.name).font(.system(size: 16)) }
                    Text(verbatim: title).font(Fonts.ui(14)).winLine(14)
                }
                .foregroundColor(Th.c("components.selectorBar.selectedText"))
                RoundedRectangle(cornerRadius: 1.5).fill(on ? Th.c("components.selectorBar.indicator.color") : Color.clear)
                    .frame(width: 16, height: 3)
            }
            .padding(EdgeInsets(top: 11, leading: 12, bottom: 2, trailing: 12))
            .background(RoundedRectangle(cornerRadius: 4).fill(hover ? Color.white.opacity(0.04) : Color.clear))
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .onHover { hover = $0 }
        .accessibilityLabel(title)
        .accessibilityAddTraits(on ? .isSelected : [])
    }
}

// MARK: expander

struct Expander<H: View, C: View>: View {
    var expanded: Bool
    var accessibleName: String = ""
    var onToggle: (Bool) -> Void
    @ViewBuilder var header: () -> H
    @ViewBuilder var content: () -> C
    @State var hover = false

    var body: some View {
        VStack(spacing: 0) {
            Button { onToggle(!expanded) } label: {
                HStack {
                    header().frame(maxWidth: .infinity, alignment: .leading)
                    Image(systemName: expanded ? Icon.chevronUp.name : Icon.chevronDown.name)
                        .font(.system(size: 12)).foregroundColor(Th.ink).frame(width: 32, height: 32)
                }
                .padding(.leading, 16)
                .padding(.vertical, 8)
                .frame(minHeight: 48)
                .background(hover ? Th.raised : Th.c("components.expander.headerBg"))
                .contentShape(Rectangle())
            }
            .buttonStyle(.plain)
            .onHover { hover = $0 }
            .accessibilityLabel(accessibleName)
            if expanded {
                Rectangle().fill(Th.c("components.expander.contentBorder")).frame(height: 1)
                content()
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .padding(16)
                    .background(Th.c("components.expander.contentBg"))
            }
        }
        .clipShape(RoundedRectangle(cornerRadius: 4))
        .overlay(RoundedRectangle(cornerRadius: 4).strokeBorder(Th.c("components.expander.headerBorder"), lineWidth: 1))
    }
}

// MARK: toggle button (party fact filters)

struct ToggleButton: View {
    var title: String
    var on: Bool
    var action: () -> Void
    @State var hover = false
    var body: some View {
        if on {
            Button(action: action) { Text(verbatim: title) }
                .buttonStyle(OnToggleStyle())
                .accessibilityAddTraits(.isSelected)
        } else {
            Act(title, action: action)
        }
    }
}

struct OnToggleStyle: ButtonStyle {
    func makeBody(configuration: Configuration) -> some View { OnToggleBody(configuration: configuration) }
}

struct OnToggleBody: View {
    let configuration: ButtonStyleConfiguration
    @State var hover = false
    var body: some View {
        configuration.label
            .font(Fonts.ui(14))
            .foregroundColor(Th.c("components.toggleButton.on.fg"))
            .padding(EdgeInsets(top: 6, leading: 12, bottom: 7, trailing: 12))
            .background(RoundedRectangle(cornerRadius: 4).fill(hover ? Th.c("components.toggleButton.on.hover") : Th.c("components.toggleButton.on.bg")))
            .contentShape(Rectangle())
            .onHover { hover = $0 }
    }
}
