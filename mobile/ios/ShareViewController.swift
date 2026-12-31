import SwiftUI
import UniformTypeIdentifiers

final class ShareViewController: UIViewController {
    override func viewDidLoad() {
        super.viewDidLoad()
        guard let context = extensionContext else { return }
        let host = UIHostingController(rootView: ShareView(context: context))
        addChild(host)
        host.view.frame = view.bounds
        host.view.autoresizingMask = [.flexibleWidth, .flexibleHeight]
        view.addSubview(host.view)
        host.didMove(toParent: self)
    }
}

struct ShareView: View {
    let context: NSExtensionContext
    @State private var token = UUID().uuidString
    @State private var payload: Payload?
    @State private var thumbnail: UIImage?
    @State private var collections: [String] = []
    @State private var selected = ""
    @State private var note = ""
    @State private var failure: String?
    @State private var saving = false

    var body: some View {
        NavigationStack {
            ScrollView {
                VStack(alignment: .leading, spacing: 20) {
                    if let payload {
                        VStack(alignment: .leading, spacing: 12) {
                            switch payload {
                            case .image:
                                if let thumbnail {
                                    Image(uiImage: thumbnail).resizable().scaledToFit()
                                        .frame(maxHeight: 180).clipShape(.rect(cornerRadius: 14))
                                }
                                Label("Photo", systemImage: "photo").font(.headline)
                            case .link(let url):
                                Label(URL(string: url)?.host ?? "Link", systemImage: "link").font(.headline)
                                Text(url).lineLimit(3).foregroundStyle(.secondary)
                            }
                            Divider()
                            Picker("Collection", selection: $selected) {
                                ForEach(collections, id: \.self) { name in Text(collectionTitle(name)).tag(name) }
                            }.pickerStyle(.menu).labelsHidden().accessibilityLabel("Collection")
                            TextField("Add a note", text: $note, axis: .vertical).lineLimit(2...6)
                        }
                        .padding(20)
                        .frame(maxWidth: .infinity, alignment: .leading)
                        .background(Color.panel, in: .rect(cornerRadius: 22))
                        .disabled(saving)
                        Text("Saves stay on this device. Desktop delivery is unavailable.").font(.footnote)
                        Button {
                            saving = true
                            failure = nil
                            Task {
                                do {
                                    try await inbox.save(payload, token: token, collection: selected, note: note)
                                    context.completeRequest(returningItems: nil)
                                } catch {
                                    saving = false
                                    failure = "Couldn’t save. Check available storage and try again."
                                }
                            }
                        } label: {
                            Text(saving ? "Saving…" : "Save to Stash").font(.headline)
                                .frame(maxWidth: .infinity).padding(.vertical, 7)
                        }
                        .buttonStyle(.borderedProminent).buttonBorderShape(.capsule)
                        .tint(Color(red: 0.97, green: 0.36, blue: 0.275)).foregroundStyle(.black)
                        .disabled(saving)
                    } else if failure == nil {
                        ProgressView("Loading preview…")
                    }
                    if let failure {
                        Status(state: "failed")
                        Text(failure)
                    }
                }.padding(20)
            }
            .background(Color.canvas)
            .navigationTitle("Save to Stash")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) {
                    Button("Cancel") { context.cancelRequest(withError: CocoaError(.userCancelled)) }
                        .disabled(saving)
                }
            }
            .tint(Color.accent)
            .task { await load() }
        }
    }

    private func load() async {
        let items = context.inputItems.compactMap { $0 as? NSExtensionItem }.flatMap { $0.attachments ?? [] }
        guard items.count == 1, let provider = items.first else {
            failure = "Share one link or photo at a time."
            return
        }
        do {
            collections = try await inbox.collections()
            guard let first = collections.first else { throw InboxError.unavailable }
            selected = first
            if provider.hasItemConformingToTypeIdentifier(UTType.image.identifier) {
                let original: Data = try await withCheckedThrowingContinuation { continuation in
                    provider.loadFileRepresentation(forTypeIdentifier: UTType.image.identifier) { file, error in
                        guard let file else {
                            continuation.resume(throwing: error ?? InboxError.invalid)
                            return
                        }
                        do {
                            let size = try file.resourceValues(forKeys: [.fileSizeKey]).fileSize
                            guard let size, size <= 12 * 1024 * 1024 else {
                                continuation.resume(returning: Data())
                                return
                            }
                            continuation.resume(returning: try Data(contentsOf: file, options: .mappedIfSafe))
                        } catch { continuation.resume(throwing: error) }
                    }
                }
                guard !original.isEmpty, original.count <= 12 * 1024 * 1024 else {
                    failure = "Choose an image up to 12 MB."
                    return
                }
                thumbnail = try preview(original, pixels: 480)
                payload = .image(original)
            } else {
                let item = try await provider.loadItem(forTypeIdentifier: UTType.url.identifier)
                guard let url = item as? URL, let cleaned = cleanLink(url) else {
                    failure = "Choose a public HTTP or HTTPS link without credentials."
                    return
                }
                payload = .link(cleaned)
            }
        } catch { failure = "Couldn’t load this share or open your inbox. Try sharing again." }
    }
}
