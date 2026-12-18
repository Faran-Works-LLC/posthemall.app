import SwiftUI

struct AccountsPanel: View {
    @ObservedObject var store: Store
    let brandID: UUID
    @State var platform: Platform?
    @State private var pageID = ""
    @State private var companyPage = true
    @State private var useBrowser = false
    @State private var token = ""
    @State private var clientID = ""
    @State private var manualClientID = ""
    @State private var refreshToken = ""
    @State private var errorText = ""
    @State private var signIn = SignIn()
    @State private var task: Task<Void, Never>?
    @State private var confirmDisconnect = false

    var body: some View {
        VStack(alignment: .leading, spacing: 20) {
            HStack {
                if platform != nil {
                    Button { reset(to: nil) } label: { Image(systemName: "chevron.left").frame(width: 24, height: 24) }
                        .help("All accounts")
                }
                VStack(alignment: .leading, spacing: 3) {
                    Text(store.brand.name).font(.system(size: 13, weight: .medium)).foregroundStyle(Color.greenInk).lineLimit(1)
                    Text(platform?.rawValue ?? "Manage channels").font(.system(size: 23, weight: .bold))
                }
                Spacer()
                Button("Done") { close() }.buttonStyle(ActionStyle(compact: true)).keyboardShortcut(.cancelAction)
            }
            if let platform {
                setup(platform)
            } else {
                VStack(spacing: 10) {
                    ForEach(Platform.allCases) { p in
                        Button { reset(to: p) } label: {
                            HStack(spacing: 13) {
                                Logo(platform: p, size: 32)
                                VStack(alignment: .leading, spacing: 4) {
                                    Text(p.rawValue).font(.system(size: 14, weight: .semibold))
                                    Text(store.profiles[p]?.name ?? p.kind).foregroundStyle(Color.quiet).lineLimit(1)
                                }
                                Spacer()
                                Text(store.profiles[p] == nil ? "Connect" : "Manage").foregroundStyle(Color.greenInk).fontWeight(.medium)
                                Image(systemName: "chevron.right").font(.caption).foregroundStyle(Color.quiet)
                            }.padding(15).overlay(RoundedRectangle(cornerRadius: 12).stroke(Color.border)).contentShape(Rectangle())
                        }
                    }
                }
            }
            Label("Tokens are stored in this Mac’s Keychain.", systemImage: "lock.fill")
                .font(.system(size: 12)).foregroundStyle(Color.quiet)
        }
        .padding(26).frame(width: 475).background(Color.white)
        .interactiveDismissDisabled().onDisappear { stop() }
        .alert("Disconnect \(platform?.rawValue ?? "account")?", isPresented: $confirmDisconnect) {
            Button("Cancel", role: .cancel) {}
            Button("Disconnect", role: .destructive) {
                guard let platform else { return }
                do {
                    try store.connect(platform, brandID: brandID, credential: nil, profile: nil)
                    reset(to: nil)
                } catch { errorText = error.localizedDescription }
            }
        } message: { Text("This removes the token from Keychain. You can also revoke access on the platform.") }
    }

    @ViewBuilder func setup(_ p: Platform) -> some View {
        if let profile = store.profiles[p] {
            HStack {
                Logo(platform: p)
                Text(profile.name).fontWeight(.medium).lineLimit(1)
                Spacer()
                Button("Disconnect") { confirmDisconnect = true }.foregroundStyle(Color.red).disabled(task != nil)
            }.padding(12).background(Color.wash, in: RoundedRectangle(cornerRadius: 10))
        }
        if p == .linkedin {
            Picker("Publish as", selection: $companyPage) {
                Text("Company Page").tag(true)
                Text("Personal profile").tag(false)
            }.pickerStyle(.segmented).labelsHidden().disabled(task != nil)
                .onChange(of: companyPage) { useBrowser = false; errorText = ""; token = "" }
        }
        if p == .x || (p == .linkedin && !companyPage) {
            Picker("Method", selection: $useBrowser) {
                Text("Access token").tag(false)
                Text("Browser sign-in").tag(true)
            }.labelsHidden().pickerStyle(.segmented).disabled(task != nil)
                .onChange(of: useBrowser) { errorText = "" }
        }
        VStack(alignment: .leading, spacing: 9) {
            if p == .linkedin && companyPage {
                Text("Use a Page admin token with rw_organization_admin and w_organization_social. Enter the numeric organization ID for this brand.")
                    .fixedSize(horizontal: false, vertical: true).textSelection(.enabled)
                TextField("Organization ID", text: $pageID)
                    .textFieldStyle(.plain).padding(11).overlay(RoundedRectangle(cornerRadius: 9).stroke(Color.border))
                    .disabled(task != nil)
            } else if useBrowser {
                Text(p == .x ? "Enable OAuth 2.0 for a public native app. Add this exact callback URL in the X developer console." : "LinkedIn must enable native PKCE for your app. Enable Share on LinkedIn and OpenID Connect. For standard apps, use an access token.")
                    .fixedSize(horizontal: false, vertical: true)
                if p == .x {
                    Text(SignIn.redirect).textSelection(.enabled).font(.system(size: 12, design: .monospaced))
                }
            } else {
                Text(p.tokenHelp).fixedSize(horizontal: false, vertical: true).textSelection(.enabled)
            }
            Link(destination: useBrowser && p == .linkedin ? URL(string: "https://www.linkedin.com/developers/apps")! : p.developerURL) {
                Label("Open developer tools", systemImage: "arrow.up.right.square").foregroundStyle(Color.greenInk)
            }
        }.foregroundStyle(Color.quiet).lineSpacing(3)
        VStack(alignment: .leading, spacing: 8) {
            Text(useBrowser ? "Client ID" : p == .facebook ? "Page access token" : "User access token").fontWeight(.semibold)
            Group {
                if useBrowser { TextField("OAuth 2.0 client ID", text: $clientID) }
                else { SecureField("Paste access token", text: $token) }
            }
            .textFieldStyle(.plain).padding(12).overlay(RoundedRectangle(cornerRadius: 9).stroke(Color.border))
            .disabled(task != nil)
        }
        if p == .x && !useBrowser {
            VStack(alignment: .leading, spacing: 8) {
                Text("Automatic renewal (optional)").fontWeight(.semibold)
                Text("Enter both values from the same public OAuth 2.0 app to renew this account when its access token expires.")
                    .foregroundStyle(Color.quiet).fixedSize(horizontal: false, vertical: true)
                TextField("OAuth 2.0 client ID", text: $manualClientID)
                    .accessibilityLabel("X client ID")
                    .padding(10).overlay(RoundedRectangle(cornerRadius: 9).stroke(Color.border))
                SecureField("Refresh token", text: $refreshToken)
                    .accessibilityLabel("X refresh token")
                    .padding(10).overlay(RoundedRectangle(cornerRadius: 9).stroke(Color.border))
            }.textFieldStyle(.plain).disabled(task != nil)
        }
        if !errorText.isEmpty { Text(errorText).foregroundStyle(Color.rust).fixedSize(horizontal: false, vertical: true) }
        HStack {
            if task != nil {
                ProgressView().controlSize(.small)
                Text(useBrowser ? "Waiting for sign-in…" : "Verifying…")
                Spacer()
                Button("Cancel") { stop() }.buttonStyle(ActionStyle(compact: true))
            } else {
                Spacer()
                Button(useBrowser ? "Continue in browser" : "Verify and save") { start(p) }
                    .buttonStyle(ActionStyle(primary: true, compact: true))
                    .disabled((useBrowser ? clientID : token).trimmingCharacters(in: .whitespacesAndNewlines).isEmpty)
            }
        }
    }

    func start(_ p: Platform) {
        errorText = ""
        task = Task { @MainActor in
            do {
                var auth: Credential
                if useBrowser {
                    auth = try await signIn.authorize(p, clientID: clientID.trimmingCharacters(in: .whitespacesAndNewlines))
                } else if p == .x {
                    auth = try Credential.manualX(token: token, clientID: manualClientID, refresh: refreshToken)
                } else {
                    auth = Credential(token: token.trimmingCharacters(in: .whitespacesAndNewlines))
                }
                try Task.checkCancellation()
                let organization = (p == .linkedin && companyPage) ? pageID.trimmingCharacters(in: .whitespacesAndNewlines) : nil
                let profile: Profile
                if p == .x {
                    (auth, profile) = try await Client().checkedX(auth)
                } else {
                    profile = try await Client().verify(p, auth, organization: organization)
                }
                try Task.checkCancellation()
                try store.connect(p, brandID: brandID, credential: auth, profile: profile)
                reset(to: nil)
            } catch {
                guard !Task.isCancelled else { return }
                errorText = error.localizedDescription
                task = nil
            }
        }
    }

    func stop() {
        task?.cancel()
        signIn.cancel()
        task = nil
    }
    func reset(to next: Platform?) {
        stop()
        token = ""; clientID = ""; manualClientID = ""; refreshToken = ""; errorText = ""; useBrowser = false
        pageID = ""; companyPage = store.profiles[.linkedin]?.organization ?? (store.profiles[.linkedin] == nil)
        platform = next
    }
    func close() { reset(to: nil); store.panel = nil }
}

struct ImagePanel: View {
    @ObservedObject var store: Store
    @State private var input = ""
    @State private var errorText = ""
    @State private var task: Task<Void, Never>?
    var body: some View {
        VStack(alignment: .leading, spacing: 17) {
            Text("Add image URL").font(.system(size: 22, weight: .bold))
            Text("Use a direct public HTTPS link, up to 5 MB. Instagram fetches the JPEG from this URL. Other platforms receive a copy of the image.")
                .fixedSize(horizontal: false, vertical: true).foregroundStyle(Color.quiet).lineSpacing(3)
            TextField("https://example.com/photo.jpg", text: $input)
                .textFieldStyle(.plain).padding(12).overlay(RoundedRectangle(cornerRadius: 9).stroke(Color.border))
                .disabled(task != nil)
            if !errorText.isEmpty { Text(errorText).foregroundStyle(Color.rust).fixedSize(horizontal: false, vertical: true) }
            HStack {
                if task != nil { ProgressView().controlSize(.small) }
                Spacer()
                Button("Cancel") { task?.cancel(); store.panel = nil }.keyboardShortcut(.cancelAction)
                    .buttonStyle(ActionStyle(compact: true))
                Button("Add image") {
                    task = Task {
                        do {
                            let photo = try await HTTP.fetchImage(input)
                            try Task.checkCancellation()
                            store.draft.photo = photo
                            store.panel = nil
                        } catch {
                            errorText = error.localizedDescription
                            task = nil
                        }
                    }
                }.buttonStyle(ActionStyle(primary: true, compact: true)).disabled(input.isEmpty || task != nil)
            }
        }.padding(26).frame(width: 455).background(.white).interactiveDismissDisabled()
    }
}

struct ResultsPanel: View {
    @ObservedObject var store: Store
    @State private var review: Platform?

    private var title: String {
        if store.checking { return "Checking accounts…" }
        if store.publishing { return "Publishing…" }
        if store.checkError != nil { return "Account check failed" }
        if !store.uncertain.isEmpty { return "Check delivery" }
        return store.complete ? "Post published" : "Publishing results"
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 16) {
            Text(store.brand.name).fontWeight(.semibold).foregroundStyle(Color.greenInk).lineLimit(1)
            Text(title).font(.system(size: 23, weight: .bold))
            if let error = store.checkError {
                Text(error).foregroundStyle(Color.rust).fixedSize(horizontal: false, vertical: true)
            }
            ScrollView {
                VStack(alignment: .leading, spacing: 16) {
                    ForEach(Platform.allCases) { p in
                        if let outcome = store.outcomes[p] { row(p, outcome) }
                    }
                }
            }.frame(maxHeight: 245)
            if !store.publishing && !store.uncertain.isEmpty {
                Text("Check the account on each platform marked uncertain. Retry skips these accounts unless you confirm the post is missing.")
                    .fixedSize(horizontal: false, vertical: true).foregroundStyle(Color.quiet)
            }
            HStack {
                Spacer()
                if !store.publishing {
                    Button(store.complete ? "Done" : "Back to draft") { store.finish() }
                        .buttonStyle(ActionStyle(primary: store.complete, compact: true))
                    if !store.failures.isEmpty {
                        Button(store.checkError == nil ? "Retry failed" : "Check & retry") {
                            store.publish(retrying: true)
                        }.buttonStyle(ActionStyle(primary: true, compact: true))
                    }
                }
            }
        }.frame(width: 430).padding(25).background(.white).interactiveDismissDisabled()
        .alert("Did the post appear on \(review?.rawValue ?? "this platform")?",
               isPresented: Binding(get: { review != nil }, set: { if !$0 { review = nil } }),
               presenting: review) { platform in
            Button("I found the post") { store.resolve(platform, found: true) }
            Button("I checked and it’s missing") { store.resolve(platform, found: false) }
            Button("Cancel", role: .cancel) {}
        } message: { platform in
            Text("Check \(store.profiles[platform]?.name ?? store.brand.name) first. A delayed post could appear twice if you retry. Confirming a missing post enables retry without sending anything yet.")
        }
    }

    private func row(_ p: Platform, _ outcome: Outcome) -> some View {
        HStack(alignment: .top, spacing: 12) {
            Logo(platform: p)
            VStack(alignment: .leading, spacing: 4) {
                Text("\(p.rawValue) · \(store.profiles[p]?.name ?? store.brand.name)").fontWeight(.semibold)
                switch outcome {
                case .checking: Text("Checking credentials…").foregroundStyle(Color.quiet)
                case .sending:
                    Text(p == .instagram ? "Processing image · May take up to 5 minutes" : "Publishing…")
                        .foregroundStyle(Color.quiet)
                case .sent(let id): Text("Published · \(id)").foregroundStyle(Color.greenInk).textSelection(.enabled)
                case .confirmed: Text("Published · Confirmed by you").foregroundStyle(Color.greenInk)
                case .unknown: Text("Delivery uncertain · Retry paused").foregroundStyle(Color.rust)
                case .held: Text("Skipped · Check this account before selecting it again in the draft.").foregroundStyle(Color.quiet)
                case .failed(let message): Text(message).foregroundStyle(Color.rust).textSelection(.enabled)
                }
            }
            Spacer()
            if outcome == .sending || outcome == .checking {
                ProgressView().controlSize(.small)
            } else if outcome == .held {
                Image(systemName: "pause.circle").foregroundStyle(Color.quiet)
            } else if outcome.isUnknown {
                Button("Review") { review = p }.buttonStyle(ActionStyle(compact: true)).disabled(store.publishing)
            } else {
                Image(systemName: outcome.wasSent ? "checkmark.circle.fill" : "exclamationmark.circle.fill")
                    .foregroundStyle(outcome.wasSent ? Color.brand : Color.rust)
            }
        }
    }
}
