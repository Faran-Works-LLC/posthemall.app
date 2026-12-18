import SwiftUI

struct PreviewPane: View {
    @ObservedObject var store: Store
    var body: some View {
        VStack(spacing: 0) {
            HStack {
                Text("Preview").font(.system(size: 20, weight: .bold))
                Spacer()
                HStack(spacing: 3) {
                    ForEach(Platform.allCases) { p in
                        Button { store.preview = p } label: {
                            Logo(platform: p, size: 19)
                                .frame(width: 38, height: 32)
                                .background(store.preview == p ? Color.white : Color.clear, in: RoundedRectangle(cornerRadius: 8))
                                .shadow(color: .black.opacity(store.preview == p ? 0.09 : 0), radius: 2, y: 1)
                                .opacity(store.preview == p ? 1 : 0.52)
                                .contentShape(Rectangle())
                        }
                        .help("Preview on \(p.rawValue)")
                        .accessibilityLabel("Preview on \(p.rawValue)")
                    }
                }.padding(4).background(Color(hex: 0xE2EBE6), in: RoundedRectangle(cornerRadius: 11))
            }.padding(.horizontal, 32).padding(.top, 31)
            GeometryReader { geo in
                ScrollView {
                    VStack(spacing: 19) {
                        PostCard(platform: store.preview, profile: store.profiles[store.preview], draft: store.draft)
                        Text("\(store.preview.rawValue) preview").font(.system(size: 12, weight: .medium)).foregroundStyle(Color.quiet)
                    }
                    .padding(.horizontal, 32).padding(.top, 25).padding(.bottom, 52)
                    .frame(maxWidth: .infinity, minHeight: geo.size.height)
                }
            }
        }
        .background {
            Canvas { context, size in
                var dots = Path()
                for x in stride(from: CGFloat(8), to: size.width, by: 18) {
                    for y in stride(from: CGFloat(6), to: size.height, by: 18) {
                        dots.addEllipse(in: CGRect(x: x, y: y, width: 1.5, height: 1.5))
                    }
                }
                context.fill(dots, with: .color(Color(hex: 0xDCE7E0)))
            }.mask(LinearGradient(colors: [.clear, .black, .black], startPoint: .top, endPoint: .bottom))
                .background(Color(hex: 0xF1F6F3))
        }
    }
}

private struct PostCard: View {
    var platform: Platform
    var profile: Profile?
    var draft: Draft
    var actions: [String] {
        switch platform {
        case .x: ["bubble.left","arrow.2.squarepath","heart","chart.bar","bookmark","square.and.arrow.up"]
        case .instagram: ["heart","bubble.right","paperplane","bookmark"]
        case .linkedin: ["hand.thumbsup","bubble.left","arrow.2.squarepath","paperplane"]
        case .facebook: ["hand.thumbsup","bubble.left","arrowshape.turn.up.right"]
        }
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            HStack(spacing: 10) {
                ZStack {
                    Circle().fill(Color(hex: 0xE5EDE9))
                    if let profile {
                        Text(String(profile.name.prefix(1)).uppercased()).font(.system(size: 16, weight: .semibold)).foregroundStyle(Color.greenInk)
                    } else {
                        Image(systemName: "person.fill").font(.system(size: 18)).foregroundStyle(Color(hex: 0x92A79E))
                    }
                }.frame(width: 39, height: 39)
                VStack(alignment: .leading, spacing: 2) {
                    Text(profile?.name ?? (platform == .facebook ? "Your Page" : "Your name"))
                        .font(.system(size: 14, weight: .semibold)).lineLimit(1)
                    HStack(spacing: 4) {
                        if platform == .x || platform == .instagram {
                            Text("@\(profile?.handle ?? "username") · now").lineLimit(1)
                        } else {
                            Text("Just now ·")
                            Image(systemName: "globe").font(.system(size: 11))
                        }
                    }.font(.system(size: 12)).foregroundStyle(Color.quiet)
                }
                Spacer()
                Image(systemName: "ellipsis").foregroundStyle(Color.quiet)
            }.padding(20)
            if draft.empty {
                VStack(spacing: 9) {
                    AirMail().padding(.bottom, 6)
                    Text("Your post will appear here").font(.system(size: 16, weight: .semibold))
                    Text("Start writing or add an image.").foregroundStyle(Color.quiet).font(.system(size: 13))
                }.frame(maxWidth: .infinity).padding(.top, 11).padding(.bottom, 38)
            } else {
                if platform != .instagram { caption }
                if let photo = draft.photo, let image = NSImage(data: photo.data) {
                    Image(nsImage: image).resizable().scaledToFit().frame(maxWidth: .infinity)
                        .clipShape(RoundedRectangle(cornerRadius: platform == .x ? 12 : 0))
                        .padding(.horizontal, platform == .x ? 18 : 0).padding(.bottom, 14)
                } else if platform == .instagram {
                    Label("Image required", systemImage: "photo").foregroundStyle(Color.quiet)
                        .frame(maxWidth: .infinity, minHeight: 155).background(Color(hex: 0xF4F7F5)).padding(.bottom, 12)
                }
            }
            Divider().padding(.horizontal, 18)
            HStack {
                ForEach(actions, id: \.self) { icon in
                    if actions.first != icon { Spacer() }
                    Image(systemName: icon).font(.system(size: 15))
                }
            }.foregroundStyle(Color.quiet).padding(.horizontal, 24).padding(.vertical, 17).accessibilityHidden(true)
            if platform == .instagram && !draft.empty { caption }
        }
        .background(.white, in: RoundedRectangle(cornerRadius: 19))
        .overlay(RoundedRectangle(cornerRadius: 19).stroke(Color.border, lineWidth: 0.8))
        .shadow(color: Color.ink.opacity(0.06), radius: 14, y: 7)
        .shadow(color: Color.ink.opacity(0.035), radius: 2, y: 1)
    }

    @ViewBuilder var caption: some View {
        if !draft.text.isEmpty {
            Text(draft.text).font(.system(size: 15)).lineSpacing(4)
                .fixedSize(horizontal: false, vertical: true)
                .padding(.horizontal, 20).padding(.bottom, 18).textSelection(.enabled)
        }
    }
}
