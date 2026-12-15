// Apple's on-device translation, for Rust. The blocking calls must not be made from the main thread.
import AppKit
import SwiftUI
import Translation

/// Written before the semaphore is signalled and read after it.
private final class Box<T>: @unchecked Sendable { var value: T? }

private func wait<T: Sendable>(_ work: @escaping @Sendable () async -> T) -> T? {
    let box = Box<T>(), done = DispatchSemaphore(value: 0)
    Task.detached {
        box.value = await work()
        done.signal()
    }
    // needs the main thread's queue to be running, as it is in an app
    return done.wait(timeout: .now() + 120) == .success ? box.value : nil
}

private func language(_ code: UnsafePointer<CChar>) -> Locale.Language { .init(identifier: String(cString: code)) }

/// 0: installed, 1: can be downloaded, 2: not supported.
@_cdecl("transcriber_translation_status")
public func translationStatus(_ from: UnsafePointer<CChar>, _ to: UnsafePointer<CChar>) -> Int32 {
    let (from, to) = (language(from), language(to))
    return wait { () -> Int32 in
        switch await LanguageAvailability().status(from: from, to: to) {
        case .installed: 0
        case .supported: 1
        default: 2
        }
    } ?? 2
}

/// Takes a JSON array of texts; returns {"texts": [...]} or {"error": "..."}, to be freed with `transcriber_free`.
@_cdecl("transcriber_translate")
public func translate(
    _ from: UnsafePointer<CChar>, _ to: UnsafePointer<CChar>, _ json: UnsafePointer<CChar>
) -> UnsafeMutablePointer<CChar>? {
    let (from, to) = (language(from), language(to))
    let texts = (try? JSONDecoder().decode([String].self, from: Data(String(cString: json).utf8))) ?? []
    let out: String? = wait {
        do {
            let session = TranslationSession(installedSource: from, target: to)
            let requests = texts.enumerated().map {
                TranslationSession.Request(sourceText: $1, clientIdentifier: String($0))
            }
            var translated = [String](repeating: "", count: texts.count)
            for r in try await session.translations(from: requests) {
                if let i = r.clientIdentifier.flatMap(Int.init), translated.indices.contains(i) { translated[i] = r.targetText }
            }
            return String(decoding: try JSONEncoder().encode(["texts": translated]), as: UTF8.self)
        } catch {
            let message = try? JSONEncoder().encode(["error": error.localizedDescription])
            return message.map { String(decoding: $0, as: UTF8.self) } ?? "{\"error\":\"\"}"
        }
    }
    return strdup(out ?? "{\"error\":\"macOS didn't answer\"}")
}

@_cdecl("transcriber_free")
public func freeText(_ text: UnsafeMutablePointer<CChar>?) { free(text) }

private struct Downloader: View {
    let from: Locale.Language, to: Locale.Language
    let done: @MainActor () -> Void
    var body: some View {
        Color.clear.frame(width: 420, height: 260).translationTask(source: from, target: to) { session in
            try? await session.prepareTranslation() // macOS asks, and shows the progress
            await done()
        }
    }
}

@MainActor private var downloadWindow: NSWindow?

/// Has macOS offer to download the languages. From the main thread.
@_cdecl("transcriber_download_languages")
public func downloadLanguages(_ from: UnsafePointer<CChar>, _ to: UnsafePointer<CChar>) {
    let (from, to) = (language(from), language(to))
    MainActor.assumeIsolated {
        let view = Downloader(from: from, to: to) {
            downloadWindow?.close()
            downloadWindow = nil
        }
        let window = NSWindow(contentViewController: NSHostingController(rootView: view))
        window.title = "Transcriber"
        window.styleMask = [.titled, .closable]
        window.isReleasedWhenClosed = false
        window.center()
        window.makeKeyAndOrderFront(nil)
        downloadWindow = window
    }
}
