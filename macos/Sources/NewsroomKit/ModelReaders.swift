// The reader that calls the models: transcribing recordings with the speech model on audio.cpp
// when there is one, else with the loaded model when its projector hears audio (the `Speech` part
// of windows/RedString/Readers.cs, data.md 14.5). Pictures and scanned pages are read by the
// system's text recognition (MacReaders), not the model.
import Foundation

public enum ModelReaders {
    /// Transcribes a recording. `model()` is the investigation model file, `setting()` the
    /// `speech` setting (models.md 2.7 Choose). `convert` turns the file into 16 kHz mono 16-bit
    /// PCM (MacReaders.pcm16k on a Mac). The speech server is stopped as soon as the recording is
    /// written out, so its memory comes back at once.
    public static func speech(_ models: Models, hearing: Hearing, model: @escaping @Sendable () -> String,
                              setting: @escaping @Sendable () -> String,
                              convert: @escaping @Sendable (String) async throws -> [UInt8])
        -> @Sendable (String, @escaping @Sendable (String) -> Void) async throws -> String {
        { path, progress in
            let file = model()
            let chosen = setting()
            let hears = Models.fileExists(file) && !models.projector.isEmpty
            let (route, speech) = Speech.choose(chosen, Models.speechModels(), runtimeAvailable: AudioRuntimes.current != nil, hearing: hears)
            if route == "none" {
                if chosen == "off" {
                    throw NewsroomError.invalidOperation("Recordings are turned off. Choose a speech model under Recordings on the Models page.")
                }
                if !Models.fileExists(file) {
                    throw NewsroomError.invalidOperation("Transcribing needs a model. Choose one on the Models page.")
                }
                throw NewsroomError.invalidOperation("Transcribing needs a model that hears audio, with its projector. Choose one on the Models page; recordings can be brought in again afterwards.")
            }
            if route == "audio.cpp" && !Models.fileExists(speech) {
                throw NewsroomError.invalidOperation("The speech model for recordings is missing. Choose another under Recordings on the Models page.")
            }
            do {
                progress("Converting the recording")
                let pcm = try await convert(path)
                if route == "audio.cpp" {
                    try await hearing.ready(speech, progress: progress)
                } else {
                    try await models.ready(file, progress: progress)
                }
                let text = try await Transcription.transcribe(pcm, progress: progress) { type, bytes in
                    if route == "audio.cpp" { return try await hearing.transcribe(bytes) }
                    return try await models.describe(type, bytes)
                }
                if route == "audio.cpp" { hearing.stop() }
                return text
            } catch {
                if route == "audio.cpp" { hearing.stop() }
                throw error
            }
        }
    }

    #if os(macOS) && canImport(Vision) && canImport(PDFKit) && canImport(AVFoundation)
    /// The readers for `Imports.bring` on a Mac: Vision for pictures and scanned pages, and
    /// audio.cpp or the local model for speech.
    public static func readers(_ models: Models, hearing: Hearing, model: @escaping @Sendable () -> String,
                               setting: @escaping @Sendable () -> String) -> Readers {
        var r = MacReaders.readers(prepare: nil, describe: nil)
        r.speech = speech(models, hearing: hearing, model: model, setting: setting, convert: { try await MacReaders.pcm16k($0) })
        return r
    }
    #endif
}
