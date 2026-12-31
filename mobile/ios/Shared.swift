import ImageIO
import SwiftUI

let inbox = Inbox(
    folder: FileManager.default.containerURL(forSecurityApplicationGroupIdentifier: "group.app.stash.capture"),
    schema: Bundle.main.url(forResource: "inbox", withExtension: "sql")
)

func collectionTitle(_ name: String) -> String {
    name.isEmpty ? "Inbox" : name
}

struct Status: View {
    let state: String

    var body: some View {
        switch state {
        case "queued": Label("Queued", systemImage: "clock")
        case "delivered": Label("Delivered", systemImage: "checkmark.circle")
        default: Label("Failed", systemImage: "exclamationmark.triangle")
        }
    }
}

extension Color {
    static let canvas = Color(uiColor: UIColor { traits in
        traits.userInterfaceStyle == .dark
            ? UIColor(red: 0.09, green: 0.08, blue: 0.09, alpha: 1)
            : UIColor(red: 1, green: 0.96, blue: 0.925, alpha: 1)
    })
    static let panel = Color(uiColor: UIColor { traits in
        traits.userInterfaceStyle == .dark ? .secondarySystemBackground : .white
    })
    static let accent = Color(uiColor: UIColor { traits in
        traits.userInterfaceStyle == .dark
            ? UIColor(red: 1, green: 0.855, blue: 0.52, alpha: 1)
            : UIColor(red: 0.22, green: 0.114, blue: 0.176, alpha: 1)
    })
}

func preview(_ original: Data, pixels: Int) throws -> UIImage {
    let options: [CFString: Any] = [
        kCGImageSourceCreateThumbnailFromImageAlways: true,
        kCGImageSourceCreateThumbnailWithTransform: true,
        kCGImageSourceThumbnailMaxPixelSize: pixels
    ]
    guard let source = CGImageSourceCreateWithData(original as CFData, nil),
          let image = CGImageSourceCreateThumbnailAtIndex(source, 0, options as CFDictionary)
    else { throw InboxError.invalid }
    return UIImage(cgImage: image)
}
