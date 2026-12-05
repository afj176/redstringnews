// The reader that calls the model: transcribing recordings with the loaded model when its
// projector hears audio (the `Speech` part of windows/RedString/Readers.cs). Pictures and
// scanned pages are read by the system's text recognition (MacReaders), not the model.
import Foundation

public enum ModelReaders {
    /// Transcribes a recording with `models` and the model file `model()` returns. `convert`
    /// turns the file into 16 kHz mono 16-bit PCM (MacReaders.pcm16k on a Mac).
    public static func speech(_ models: Models, model: @escaping @Sendable () -> String,
                              convert: @escaping @Sendable (String) async throws -> [UInt8])
        -> @Sendable (String, @escaping @Sendable (String) -> Void) async throws -> String {
        { path, progress in
            let file = model()
            if !Models.fileExists(file) {
                throw NewsroomError.invalidOperation("Transcribing needs a model. Choose one on the Models page.")
            }
            if models.projector.isEmpty {
                throw NewsroomError.invalidOperation("Transcribing needs a model that hears audio, with its projector. Choose one on the Models page; recordings can be brought in again afterwards.")
            }
            progress("Converting the recording")
            let pcm = try await convert(path)
            try await models.ready(file, progress: progress)
            return try await Transcription.transcribe(pcm, progress: progress) { type, bytes in
                try await models.describe(type, bytes)
            }
        }
    }

    #if os(macOS) && canImport(Vision) && canImport(PDFKit) && canImport(AVFoundation)
    /// The readers for `Imports.bring` on a Mac: Vision for pictures and scanned pages, and
    /// the local model for speech.
    public static func readers(_ models: Models, model: @escaping @Sendable () -> String) -> Readers {
        var r = MacReaders.readers(prepare: nil, describe: nil)
        r.speech = speech(models, model: model, convert: { try await MacReaders.pcm16k($0) })
        return r
    }
    #endif
}
