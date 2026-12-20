import SwiftUI

/// Colours from the mockups.
enum Palette {
    static let ground = Color(red: 0.965, green: 0.969, blue: 0.957)  // #F6F7F4
    static let ink = Color(red: 0.078, green: 0.086, blue: 0.102)  // #14161A
    static let teal = Color(red: 0.055, green: 0.420, blue: 0.369)  // #0E6B5E
    static let tealTint = Color(red: 0.890, green: 0.945, blue: 0.933)
    static let amberTint = Color(red: 0.996, green: 0.953, blue: 0.886)  // #FEF3E2
    static let amber = Color(red: 0.573, green: 0.251, blue: 0.055)  // #92400E
    static let red = Color(red: 0.706, green: 0.137, blue: 0.094)  // #B42318
}

struct PrimaryButton: ButtonStyle {
    var color = Palette.teal
    func makeBody(configuration: Configuration) -> some View {
        configuration.label
            .font(.headline)
            .frame(maxWidth: .infinity, minHeight: 50)
            .foregroundStyle(.white)
            .background(color.opacity(configuration.isPressed ? 0.8 : 1), in: RoundedRectangle(cornerRadius: 14))
    }
}

struct Card<Content: View>: View {
    @ViewBuilder var content: Content
    var body: some View {
        VStack(alignment: .leading, spacing: 10) { content }
            .padding(16)
            .frame(maxWidth: .infinity, alignment: .leading)
            .background(.white, in: RoundedRectangle(cornerRadius: 16))
            .overlay(RoundedRectangle(cornerRadius: 16).stroke(Color.black.opacity(0.06)))
    }
}

/// Shows `model.error` as an alert anywhere.
struct ErrorAlert: ViewModifier {
    @EnvironmentObject var model: AppModel
    func body(content: Content) -> some View {
        content.alert(
            "Lanroll", isPresented: Binding(get: { model.error != nil }, set: { if !$0 { model.error = nil } })
        ) {
            Button("OK", role: .cancel) {}
        } message: {
            Text(model.error ?? "")
        }
    }
}

extension View {
    func lanrollErrors() -> some View { modifier(ErrorAlert()) }
}

extension Date {
    var short: String { formatted(date: .abbreviated, time: .shortened) }
}

func date(_ seconds: Int64) -> Date { Date(timeIntervalSince1970: TimeInterval(seconds)) }
