import SwiftUI
import UniformTypeIdentifiers

struct Composer: View {
    @ObservedObject var store: Store
    @FocusState private var editing: Bool

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            Text("Create post").font(.system(size: 29, weight: .bold)).tracking(-0.7)
            HStack {
                Text("Post to \(store.brand.name)").font(.system(size: 14, weight: .semibold)).lineLimit(1).help(store.brand.name)
                Spacer()
                Button(store.selected.count == 4 ? "Deselect all" : "Select all") {
                    store.selected = store.selected.count == 4 ? [] : Set(Platform.allCases)
                }.font(.system(size: 13, weight: .medium)).foregroundStyle(Color.greenInk)
            }.padding(.top, 27).padding(.bottom, 12)
            HStack(spacing: 10) {
                ForEach(Platform.allCases) { p in
                    destination(p)
                }
            }
            editor.padding(.top, 22)
            HStack(spacing: 12) {
                status.frame(maxWidth: .infinity, alignment: .leading)
                Button { store.publish() } label: {
                    HStack(spacing: 8) {
                        Image(systemName: "paperplane.fill")
                        Text("Publish now")
                    }
                }.buttonStyle(ActionStyle(primary: true)).disabled(!store.ready)
                .help("Check all selected accounts, then publish immediately")
            }.frame(minHeight: 47).padding(.top, 22)
        }.padding(.horizontal, 36).padding(.vertical, 32)
    }

    @ViewBuilder var status: some View {
        if let first = store.missing.first {
            Button { store.panel = .accounts(store.missing.count == 1 ? first : nil) } label: {
                HStack(spacing: 5) {
                    Image(systemName: "person.crop.circle.badge.plus")
                    Text(store.missing.count == 1 ? "Connect \(first.rawValue)" : "Connect \(store.missing.count) channels")
                    Image(systemName: "chevron.right").font(.system(size: 10, weight: .bold))
                }.foregroundStyle(Color.greenInk).font(.system(size: 13, weight: .semibold))
            }
        } else if let issue = store.issue {
            Text(issue).foregroundStyle(Color.rust).font(.system(size: 13)).fixedSize(horizontal: false, vertical: true)
        } else {
            Text(store.selected.isEmpty ? "Select a platform to publish" : "\(store.brand.name) · \(store.selected.count) \(store.selected.count == 1 ? "channel" : "channels")").lineLimit(1)
                .foregroundStyle(Color.quiet).font(.system(size: 13))
        }
    }

    func destination(_ p: Platform) -> some View {
        let on = store.selected.contains(p)
        return Button { store.toggle(p) } label: {
            VStack(alignment: .leading, spacing: 12) {
                HStack {
                    Logo(platform: p, size: 27)
                    Spacer()
                    Image(systemName: on ? "checkmark.circle.fill" : "circle")
                        .font(.system(size: 16)).foregroundStyle(on ? Color.brand : Color(hex: 0xCBD4CF))
                }
                Text(p.rawValue).font(.system(size: 13, weight: .semibold)).lineLimit(1)
                if let profile = store.profiles[p] {
                    Text(profile.handle.map { "@" + $0 } ?? profile.name).lineLimit(1)
                        .font(.system(size: 11)).foregroundStyle(Color.quiet).padding(.top, -9)
                } else {
                    Text("Not connected").lineLimit(1).font(.system(size: 11)).foregroundStyle(Color.quiet).padding(.top, -9)
                }
            }
            .padding(12).frame(maxWidth: .infinity, alignment: .topLeading)
            .frame(height: 100)
            .background(on ? Color.wash : .white, in: RoundedRectangle(cornerRadius: 13))
            .overlay(RoundedRectangle(cornerRadius: 13).stroke(on ? Color.brand : .border, lineWidth: on ? 1.5 : 1))
            .contentShape(Rectangle())
        }.help(store.profiles[p]?.name ?? "Select \(p.rawValue) · Not connected")
            .accessibilityLabel(p.rawValue).accessibilityValue(on ? "Selected" : "Unselected")
    }

    var editor: some View {
        VStack(alignment: .leading, spacing: 0) {
            ZStack(alignment: .topLeading) {
                if store.draft.text.isEmpty {
                    Text("What’s on your mind?").font(.system(size: 17)).foregroundStyle(Color(hex: 0x8B9791))
                        .padding(.leading, 5).allowsHitTesting(false)
                }
                TextEditor(text: $store.draft.text).font(.system(size: 17)).lineSpacing(4)
                    .scrollContentBackground(.hidden).focused($editing)
                    .accessibilityLabel("Post text")
            }.padding(.horizontal, 13).padding(.vertical, 18)
            if let photo = store.draft.photo, let image = NSImage(data: photo.data) {
                HStack(spacing: 10) {
                    Image(nsImage: image).resizable().scaledToFill().frame(width: 48, height: 48).clipShape(RoundedRectangle(cornerRadius: 7))
                    VStack(alignment: .leading, spacing: 4) {
                        Text(photo.name).lineLimit(1).truncationMode(.middle)
                        Text(photo.remote == nil ? "Local file" : "Image URL").foregroundStyle(Color.quiet).font(.caption)
                    }
                    Spacer()
                    Button { store.draft.photo = nil } label: { Image(systemName: "xmark.circle.fill").foregroundStyle(Color.quiet) }.help("Remove image")
                }.padding(9).background(Color(hex: 0xF4F7F5), in: RoundedRectangle(cornerRadius: 10)).padding([.horizontal,.bottom], 14)
            }
            Divider()
            HStack(spacing: 18) {
                Button(action: chooseFile) { Label("Add image", systemImage: "photo") }.help("Choose a JPEG or PNG, up to 5 MB")
                Button { store.panel = .image } label: { Label("Image URL", systemImage: "link") }
                    .help("Use a direct HTTPS image link for all platforms")
                Spacer()
                if let p = store.shortest {
                    let count = p.count(store.draft.text)
                    Text("\(count) / \(p.limit)").monospacedDigit().foregroundStyle(count > p.limit ? Color.red : Color.quiet)
                        .help("\(p.rawValue) character limit")
                } else {
                    Text("\(store.draft.text.count) characters").monospacedDigit().foregroundStyle(Color.quiet)
                }
            }.font(.system(size: 13, weight: .medium)).foregroundStyle(Color.greenInk)
                .padding(.horizontal, 18).frame(height: 52)
        }
        .background(Color.white, in: RoundedRectangle(cornerRadius: 15))
        .overlay(RoundedRectangle(cornerRadius: 15).stroke(editing ? Color.brand.opacity(0.8) : Color(hex: 0xD4DDD8), lineWidth: 1.2))
    }

    private func chooseFile() {
        let panel = NSOpenPanel()
        panel.allowedContentTypes = [.jpeg, .png]
        panel.allowsMultipleSelection = false
        guard panel.runModal() == .OK, let url = panel.url else { return }
        do {
            let file = try FileHandle(forReadingFrom: url)
            defer { try? file.close() }
            let bytes = try file.read(upToCount: Photo.maxBytes + 1) ?? Data()
            store.draft.photo = try Photo(data: bytes, name: url.lastPathComponent)
        } catch { store.warning = error.localizedDescription }
    }
}
