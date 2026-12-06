// NewsroomKit and RedStringUI both define records with the C# names (Article, CaseFile, …).
// The interface always means RedStringUI's; these module-level aliases shadow the imported names
// so Core.swift, which imports both, stays unambiguous. Core.swift spells NewsroomKit's types
// as `NewsroomKit.Article` and so on.
import RedStringUI

typealias Article = RedStringUI.Article
typealias Claim = RedStringUI.Claim
typealias Subject = RedStringUI.Subject
typealias Draft = RedStringUI.Draft
typealias Person = RedStringUI.Person
typealias Spot = RedStringUI.Spot
typealias CaseMeta = RedStringUI.CaseMeta
typealias CaseFile = RedStringUI.CaseFile
typealias Figure = RedStringUI.Figure
typealias Feed = RedStringUI.Feed
typealias Place = RedStringUI.Place
typealias BeatTopic = RedStringUI.BeatTopic
typealias SourceRow = RedStringUI.SourceRow
typealias Run = RedStringUI.Run
typealias Exhibit = RedStringUI.Exhibit
typealias Lead = RedStringUI.Lead
typealias Hit = RedStringUI.Hit
typealias Narrow = RedStringUI.Narrow
typealias Holdings = RedStringUI.Holdings
typealias Collection = RedStringUI.Collection
typealias Kept = RedStringUI.Kept
typealias Watch = RedStringUI.Watch
typealias Snapshot = RedStringUI.Snapshot
typealias PartyRow = RedStringUI.PartyRow
typealias Fact = RedStringUI.Fact
typealias Link = RedStringUI.Link
typealias FollowUp = RedStringUI.FollowUp
typealias Brought = RedStringUI.Brought
typealias BackupContents = RedStringUI.BackupContents
typealias Chosen = RedStringUI.Chosen
typealias ExportOptions = RedStringUI.ExportOptions
typealias ExportCounts = RedStringUI.ExportCounts
typealias ExportFormat = RedStringUI.ExportFormat
typealias Picture = RedStringUI.Picture
typealias EngineState = RedStringUI.EngineState
typealias LocalModel = RedStringUI.LocalModel
typealias Gpu = RedStringUI.Gpu
typealias MachineInfo = RedStringUI.MachineInfo
typealias HardwareTile = RedStringUI.HardwareTile
typealias MeterReading = RedStringUI.MeterReading
typealias HubRepo = RedStringUI.HubRepo
typealias Weight = RedStringUI.Weight
typealias HubFiles = RedStringUI.HubFiles
typealias TrialResult = RedStringUI.TrialResult
typealias TierPick = RedStringUI.TierPick
typealias Tone = RedStringUI.Tone
typealias Texts = RedStringUI.Texts
typealias Fmt = RedStringUI.Fmt
typealias LinkFilter = RedStringUI.LinkFilter
