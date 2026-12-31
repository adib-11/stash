import SwiftUI

@main
struct Stash: App {
    var body: some Scene {
        WindowGroup { InboxView() }
    }
}

struct InboxView: View {
    @Environment(\.scenePhase) private var phase
    @State private var entries: [Entry] = []
    @State private var name = ""
    @State private var creating = false
    @State private var message = ""

    var body: some View {
        NavigationStack {
            List {
                Section {
                    Text("Share a link or photo to Stash from another app. Saves stay on this device. Desktop delivery is unavailable.")
                    if !message.isEmpty { Text(message).bold() }
                    Button("New local collection", systemImage: "folder.badge.plus") {
                        name = ""
                        creating = true
                    }
                }.listRowBackground(Color.panel)
                Section("Recent saves") {
                    if entries.isEmpty { Text("No saves yet") }
                    ForEach(entries) { entry in
                        VStack(alignment: .leading, spacing: 6) {
                            if entry.isImage {
                                NavigationLink(destination: PhotoPreview(id: entry.id)) {
                                    Label("Photo", systemImage: "photo").bold()
                                }
                            } else {
                                Text(entry.title).bold().lineLimit(3).textSelection(.enabled)
                            }
                            if !entry.note.isEmpty { Text(entry.note) }
                            Text(collectionTitle(entry.collection)).foregroundStyle(.secondary)
                            Status(state: entry.state).font(.subheadline.bold())
                            if !entry.reason.isEmpty { Text(entry.reason.capitalized) }
                        }.padding(.vertical, 6)
                    }
                }.listRowBackground(Color.panel)
            }
            .scrollContentBackground(.hidden)
            .background(Color.canvas)
            .navigationTitle("Stash")
            .tint(Color.accent)
            .refreshable { await reload() }
            .task(id: phase) { if phase == .active { await reload() } }
            .alert("New local collection", isPresented: $creating) {
                TextField("Name", text: $name)
                Button("Cancel", role: .cancel) {}
                Button("Create") {
                    let title = name.trimmingCharacters(in: .whitespacesAndNewlines)
                    Task {
                        do {
                            try await inbox.addCollection(title)
                            message = "Available in the share menu · " + title
                        } catch { message = "Couldn’t create collection." }
                    }
                }
            }
        }
    }

    private func reload() async {
        do {
            entries = try await inbox.entries()
            message = ""
        } catch { message = "Couldn’t open your inbox. Pull down to retry." }
    }
}

private struct PhotoPreview: View {
    let id: String
    @State private var image: UIImage?
    @State private var failed = false

    var body: some View {
        Group {
            if let image {
                Image(uiImage: image).resizable().scaledToFit().accessibilityLabel("Saved photo")
            } else if failed {
                Label("Couldn’t load photo", systemImage: "exclamationmark.triangle")
            } else {
                ProgressView("Loading photo…")
            }
        }
        .navigationTitle("Photo")
        .task {
            do {
                let data = try await inbox.original(id)
                image = try preview(data, pixels: 1600)
            } catch { failed = true }
        }
    }
}
