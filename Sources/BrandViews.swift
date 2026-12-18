import SwiftUI

struct BrandBadge: View {
    let index: Int
    let name: String
    private var color: Color { [Color.greenInk, Color(hex: 0x6350AD), Color(hex: 0xB75420), Color(hex: 0x2263A9)][index] }
    private var initials: String {
        let words = name.split(whereSeparator: \.isWhitespace)
        return words.count > 1 ? words.prefix(2).compactMap(\.first).map(String.init).joined().uppercased() : String(name.uppercased().prefix(2))
    }

    var body: some View {
        Text(initials).font(.system(size: 12, weight: .bold)).foregroundStyle(color)
            .frame(width: 32, height: 32).background(color.opacity(0.12), in: RoundedRectangle(cornerRadius: 9))
    }
}

struct BrandBar: View {
    @ObservedObject var store: Store
    var body: some View {
        HStack(spacing: 10) {
            ForEach(Array(store.brands.enumerated()), id: \.element.id) { index, brand in
                let active = index == store.activeIndex
                Button {
                    store.switchBrand(to: index)
                } label: {
                    HStack(spacing: 10) {
                        BrandBadge(index: index, name: brand.name)
                        VStack(alignment: .leading, spacing: 3) {
                            Text(brand.name).font(.system(size: 14, weight: .semibold)).lineLimit(1)
                            Text("\(brand.profiles.count) of 4 connected").font(.system(size: 12)).foregroundStyle(Color.quiet)
                        }
                        Spacer(minLength: 0)
                        if active { Image(systemName: "checkmark.circle.fill").font(.system(size: 16)).foregroundStyle(Color.brand) }
                    }
                    .padding(.horizontal, 14).frame(maxWidth: .infinity, minHeight: 59)
                    .background(active ? Color.wash : Color.white, in: RoundedRectangle(cornerRadius: 12))
                    .overlay(RoundedRectangle(cornerRadius: 12).stroke(active ? Color.brand : .border, lineWidth: active ? 1.5 : 1))
                    .contentShape(Rectangle())
                }
                .help("Switch to \(brand.name)")
                .accessibilityAddTraits(active ? .isSelected : [])
                .disabled(store.publishing)
            }
        }.padding(.horizontal, 30).padding(.bottom, 17)
    }
}

struct BrandsPanel: View {
    @ObservedObject var store: Store
    @State var names: [String]
    @State private var message = ""

    var body: some View {
        VStack(alignment: .leading, spacing: 18) {
            Text("Edit brands").font(.system(size: 23, weight: .bold))
            Text("Each brand has its own channels. Renaming a brand keeps its accounts and draft together.")
                .foregroundStyle(Color.quiet).fixedSize(horizontal: false, vertical: true)
            ForEach(store.brands.indices, id: \.self) { index in
                HStack(spacing: 12) {
                    BrandBadge(index: index, name: names[index])
                    TextField("Brand name", text: $names[index])
                        .textFieldStyle(.plain).padding(11)
                        .overlay(RoundedRectangle(cornerRadius: 9).stroke(Color.border))
                        .accessibilityLabel("Name of brand \(index + 1)")
                    ForEach(Platform.allCases) { p in
                        let profile = store.brands[index].profiles[p]
                        Logo(platform: p, size: 21).opacity(profile == nil ? 0.24 : 1)
                            .help("\(p.rawValue) · \(profile?.name ?? "Not connected")")
                    }
                }
            }
            if !message.isEmpty { Text(message).foregroundStyle(Color.rust) }
            HStack {
                Spacer()
                Button("Cancel") { store.panel = nil }.buttonStyle(ActionStyle(compact: true)).keyboardShortcut(.cancelAction)
                Button("Save brands") {
                    do {
                        try store.rename(names)
                        store.panel = nil
                    } catch { message = error.localizedDescription }
                }.buttonStyle(ActionStyle(primary: true, compact: true)).keyboardShortcut(.defaultAction)
            }
        }.padding(26).frame(width: 535).background(Color.white)
    }
}
