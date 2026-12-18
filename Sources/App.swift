import SwiftUI

struct Workspace: View {
    @ObservedObject var store: Store

    var body: some View {
        VStack(spacing: 0) {
            HStack(spacing: 10) {
                AppMark()
                Text("Post Them all").font(.system(size: 20, weight: .bold)).tracking(-0.6)
                Spacer()
                Button { store.panel = .brands } label: {
                    Label("Edit brands", systemImage: "square.and.pencil")
                }.buttonStyle(ActionStyle(compact: true))
                Button { store.panel = .accounts(nil) } label: {
                    Label("Manage channels", systemImage: "person.2")
                }.buttonStyle(ActionStyle(primary: true, compact: true)).keyboardShortcut(",", modifiers: .command)
            }.padding(.leading, 94).padding(.trailing, 30).frame(height: 72)
                .background(WindowDragArea())
            BrandBar(store: store)
            Divider()
            GeometryReader { geo in
                HStack(spacing: 0) {
                    Composer(store: store).id(store.brand.id).frame(width: geo.size.width * 0.56)
                    Divider()
                    PreviewPane(store: store)
                }
            }
        }
        .frame(minWidth: 980, minHeight: 690)
        .background(Color.white).foregroundStyle(Color.ink)
        .buttonStyle(.plain).tint(Color.brand)
        .sheet(item: $store.panel) { panel in
            Group {
                switch panel {
                case .brands: BrandsPanel(store: store, names: store.brands.map(\.name))
                case .accounts(let p): AccountsPanel(store: store, brandID: store.brand.id, platform: p)
                case .image: ImagePanel(store: store)
                case .results: ResultsPanel(store: store)
                }
            }.foregroundStyle(Color.ink).buttonStyle(.plain).tint(Color.brand).preferredColorScheme(.light)
        }
        .alert("Brand settings recovered", isPresented: Binding(get: { store.recoveryNotice != nil }, set: { _ in store.recoveryNotice = nil })) {
            Button("OK") {}
        } message: { Text(store.recoveryNotice ?? "") }
        .alert("Couldn’t add image", isPresented: Binding(get: { store.warning != nil }, set: { _ in store.warning = nil })) {
            Button("OK") {}
        } message: { Text(store.warning ?? "") }
        .preferredColorScheme(.light)
    }
}

struct WindowDragArea: NSViewRepresentable {
    final class DragView: NSView {
        override func mouseDown(with event: NSEvent) { window?.performDrag(with: event) }
    }
    func makeNSView(context: Context) -> NSView { DragView() }
    func updateNSView(_ view: NSView, context: Context) {}
}

#if !TESTING
@main
struct PostThemAllApp: App {
    @StateObject private var store = Store()
    var body: some Scene {
        Window("Post Them all", id: "main") {
            Workspace(store: store).ignoresSafeArea(.container, edges: .top)
        }
        .windowStyle(.hiddenTitleBar)
        .windowResizability(.contentMinSize)
        .defaultSize(width: 1100, height: 785)
    }
}
#endif
