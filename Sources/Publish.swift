import Foundation

extension Client {
    func verify(_ network: Platform, _ credential: Credential, organization: String? = nil) async throws -> Profile {
        let token = credential.token
        guard !token.isEmpty, token.allSatisfy({ $0.isASCII && !$0.isWhitespace && !$0.isNewline }) else {
            throw Problem("Paste only the access token, without spaces or the Bearer prefix.")
        }
        switch network {
        case .x:
            let info = try await request("https://api.x.com/2/users/me", token: token)
            let user = info["data"] as? JSON ?? [:]
            return try Profile(id: required(user), name: required(user, "name"), handle: required(user, "username"))
        case .facebook:
            let page = try await request("\(Self.facebook)/me?fields=id,name,category", token: token)
            guard page["category"] != nil else { throw Problem("Use a Facebook Page token.") }
            return try Profile(id: required(page), name: required(page, "name"))
        case .instagram:
            let user = try await request("\(Self.instagram)/me?fields=user_id,username", token: token)
            let name = try required(user, "username")
            return try Profile(id: required(user, "user_id"), name: name, handle: name)
        case .linkedin:
            if let organization {
                guard !organization.isEmpty, organization.allSatisfy({ $0.isASCII && $0.isNumber }) else {
                    throw Problem("Enter the numeric LinkedIn organization ID.")
                }
                let page = try await request("https://api.linkedin.com/rest/organizations/\(organization)", token: token, linkedin: true)
                guard try required(page) == organization else { throw Problem("The LinkedIn Page ID did not match.") }
                return try Profile(id: organization, name: required(page, "localizedName"), organization: true)
            }
            let user = try await request("https://api.linkedin.com/v2/userinfo", token: token)
            return try Profile(id: required(user, "sub"), name: required(user, "name"))
        }
    }

    // Only final post creation can leave a public post behind. Uploads, verification
    // and status calls can fail normally without making a retry unsafe.
    private func createPost(_ endpoint: String, token: String, json: JSON? = nil,
                            form: [String: String]? = nil, photo: Photo? = nil,
                            linkedin: Bool = false, nested: Bool = false) async throws -> String {
        do {
            let response = try await request(endpoint, token: token, json: json, form: form,
                                             photo: photo, linkedin: linkedin)
            let object = nested ? response["data"] as? JSON ?? [:] : response
            for key in ["post_id", "id"] {
                if let value = object[key] as? String, !value.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty {
                    return value
                }
                if let value = object[key] as? NSNumber, CFGetTypeID(value) != CFBooleanGetTypeID() {
                    return value.stringValue
                }
            }
            throw UnconfirmedDelivery()
        } catch let rejection as RequestRejected {
            throw rejection
        } catch {
            throw UnconfirmedDelivery()
        }
    }

    func publish(_ draft: Draft, to network: Platform, profile: Profile, token: String) async throws -> String {
        guard !draft.empty else { throw Problem("Write a post or add an image.") }
        if let issue = draft.issue(for: network) { throw Problem(issue) }
        switch network {
        case .x:
            var body: JSON = [:]
            if !draft.text.isEmpty { body["text"] = draft.text }
            if let photo = draft.photo {
                let media = try await request("https://api.x.com/2/media/upload", token: token,
                                              json: ["media": photo.data.base64EncodedString(), "media_category": "tweet_image"])
                body["media"] = ["media_ids": [try required(media["data"] as? JSON ?? [:])]]
            }
            return try await createPost("https://api.x.com/2/tweets", token: token, json: body, nested: true)
        case .facebook:
            let base = "\(Self.facebook)/\(profile.id)"
            if let image = draft.photo {
                return try await createPost("\(base)/photos", token: token, form: ["caption": draft.text], photo: image)
            }
            return try await createPost("\(base)/feed", token: token, form: ["message": draft.text])
        case .instagram:
            guard let url = draft.photo?.remote else { throw Problem("Add an image URL.") }
            let base = "\(Self.instagram)/\(profile.id)"
            let container = try required(await request("\(base)/media", token: token,
                                                      form: ["image_url": url.absoluteString, "caption": draft.text]))
            // Fast path for ready images, then one status check per minute.
            let started = ContinuousClock.now
            for minute in 0...5 {
                if minute > 0 {
                    let next = started.advanced(by: .seconds(60 * minute))
                    if next < ContinuousClock.now { continue }
                    try await waitUntil(next)
                    if ContinuousClock.now > started.advanced(by: .seconds(301)) { break }
                }
                try Task.checkCancellation()
                let status = try await request("\(Self.instagram)/\(container)?fields=status_code", token: token)
                switch status["status_code"] as? String {
                case "FINISHED":
                    return try await createPost("\(base)/media_publish", token: token, form: ["creation_id": container])
                case "IN_PROGRESS": continue
                case "PUBLISHED": throw UnconfirmedDelivery()
                case "EXPIRED": throw Problem("Instagram’s image container expired. Retry to prepare a new image.")
                case "ERROR": throw Problem("Instagram could not process the JPEG. Check that its URL is public.")
                default: throw Problem("Instagram returned an unexpected processing status. No post was sent.")
                }
            }
            throw Problem("Instagram was still processing the image after five minutes. No publish request was sent.")
        case .linkedin:
            if profile.organization == true {
                return try await postToPage(draft, owner: "urn:li:organization:\(profile.id)", token: token)
            }
            return try await postToLinkedIn(draft, author: "urn:li:person:\(profile.id)", token: token)
        }
    }

    private func postToPage(_ draft: Draft, owner: String, token: String) async throws -> String {
        let base = "https://api.linkedin.com/rest"
        let reserved = CharacterSet(charactersIn: "\\|{}@[]()<>#*_~")
        let text = draft.text.unicodeScalars.map { (reserved.contains($0) ? "\\" : "") + String($0) }.joined()
        var body: JSON = ["author": owner, "commentary": text, "visibility": "PUBLIC",
                          "distribution": ["feedDistribution": "MAIN_FEED"], "lifecycleState": "PUBLISHED"]
        if let photo = draft.photo {
            let registration = try await request("\(base)/images?action=initializeUpload", token: token,
                                                 json: ["initializeUploadRequest": ["owner": owner]], linkedin: true)
            let value = registration["value"] as? JSON ?? [:]
            let image = try required(value, "image")
            let endpoint = try required(value, "uploadUrl")
            guard let url = URL(string: endpoint), ["www.linkedin.com", "api.linkedin.com"].contains(url.host),
                  url.user == nil, url.password == nil, url.port == nil, image.hasPrefix("urn:li:image:") else {
                throw Problem("LinkedIn did not return a supported Page image upload URL.")
            }
            _ = try await request(endpoint, token: token, photo: photo, upload: true)
            let encoded = image.addingPercentEncoding(withAllowedCharacters: .alphanumerics)!
            for attempt in 0...6 {
                let status = try await request("\(base)/images/\(encoded)", token: token, linkedin: true)
                if status["status"] as? String == "AVAILABLE" { break }
                guard attempt < 6, status["status"] as? String != "PROCESSING_FAILED" else {
                    throw Problem("LinkedIn could not prepare the Page image. No post was sent.")
                }
                try await Task.sleep(for: .seconds(3))
            }
            body["content"] = ["media": ["id": image]]
        }
        return try await createPost("\(base)/posts", token: token, json: body, linkedin: true)
    }

    private func postToLinkedIn(_ draft: Draft, author: String, token: String) async throws -> String {
        var share: JSON = ["shareCommentary": ["text": draft.text], "shareMediaCategory": "NONE"]
        if let photo = draft.photo {
            let registration: JSON = [
                "owner": author, "recipes": ["urn:li:digitalmediaRecipe:feedshare-image"],
                "serviceRelationships": [["relationshipType": "OWNER", "identifier": "urn:li:userGeneratedContent"]]
            ]
            let response = try await request("https://api.linkedin.com/v2/assets?action=registerUpload", token: token,
                                             json: ["registerUploadRequest": registration], linkedin: true)
            let value = response["value"] as? JSON ?? [:]
            let mechanism = value["uploadMechanism"] as? JSON
            let upload = mechanism?["com.linkedin.digitalmedia.uploading.MediaUploadHttpRequest"] as? JSON
            let asset = try required(value, "asset")
            guard let endpoint = upload?["uploadUrl"] as? String, let url = URL(string: endpoint),
                  url.host == "api.linkedin.com", url.user == nil, url.password == nil, url.port == nil else {
                throw Problem("LinkedIn did not return a supported image upload URL.")
            }
            _ = try await request(endpoint, token: token, photo: photo, upload: true)
            share["shareMediaCategory"] = "IMAGE"
            share["media"] = [["status": "READY", "media": asset]]
        }
        let body: JSON = ["author": author, "lifecycleState": "PUBLISHED",
                          "specificContent": ["com.linkedin.ugc.ShareContent": share],
                          "visibility": ["com.linkedin.ugc.MemberNetworkVisibility": "PUBLIC"]]
        return try await createPost("https://api.linkedin.com/v2/ugcPosts", token: token, json: body, linkedin: true)
    }
}

struct Delivery: Sendable {
    let channel: Channel
    var network: Platform { channel.platform }
    let profile: Profile
    let credential: Credential
}
