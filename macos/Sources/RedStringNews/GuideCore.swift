// Know your desk: the core's calls (spec/guide.md; windows/Newsroom/Guide.cs). Like Core.swift
// this file imports NewsroomKit and not SwiftUI; the pages see the records below.
import Foundation
import NewsroomKit

/// One thing the app can do (Guide.Item): where it lives (`go`) and how to do it.
struct GuideItem: Identifiable, Hashable {
    var id: String
    var go: String
    var title: String
    var how: String
}

/// One item of a group, with whether it was done.
struct GuideMark: Identifiable, Hashable {
    var item: GuideItem
    var done: Bool
    var id: String { item.id }
}

/// How far one group is (Guide.Progress).
struct GuideGroup: Identifiable, Hashable {
    var id: String
    var name: String
    /// What is said when every item of the group is done.
    var doneText: String
    var marks: [GuideMark]
    var count: Int { marks.filter(\.done).count }
    var complete: Bool { count == marks.count }
}

/// A tip shown once (Guide.Tip).
struct GuideTip {
    var title: String
    var text: String
}

extension Core {
    private func guideItem(_ i: NewsroomKit.Guide.Item) -> GuideItem {
        GuideItem(id: i.id, go: i.go, title: i.title, how: i.how)
    }

    /// The first start (guide.md 1): a new newsroom is given the fictional sample, and one with
    /// work is caught up. Returns the sample's case when it was loaded. A database or file error
    /// is ignored: the app opens on the Desk.
    func firstStart() -> Int64? {
        guard let desk else { return nil }
        var sample: Int64?
        do {
            if try desk.welcome() { sample = try NewsroomKit.Sample.load(desk) }
            try desk.catchUp()
        } catch {
            CrashLog.write(NewsroomKit.errorMessage(error))
        }
        return sample
    }

    /// desk.Did(id): records that the editor did a thing. True the first time; the rail's count follows.
    @discardableResult
    func did(_ id: String) -> Bool {
        guard let desk else { return false }
        do {
            if try desk.did(id) {
                onGuideChanged?()
                return true
            }
        } catch {
            CrashLog.write(NewsroomKit.errorMessage(error))
        }
        return false
    }

    /// desk.CatchUp(): ticks what the newsroom has plainly done already.
    func catchUp() {
        guard let desk else { return }
        do {
            if try desk.catchUp() > 0 { onGuideChanged?() }
        } catch {
            CrashLog.write(NewsroomKit.errorMessage(error))
        }
    }

    /// desk.Proficiency(): every group in order, with its items and whether each was done.
    func guideGroups() -> [GuideGroup] {
        guard let desk, let all = try? desk.proficiency() else { return [] }
        return all.map { p in
            GuideGroup(id: p.group.id, name: p.group.name, doneText: p.group.done,
                       marks: p.items.map { GuideMark(item: guideItem($0.item), done: $0.done) })
        }
    }

    /// desk.NextStep(): the one next step of setting up, or nil once set up.
    func nextStep() -> GuideItem? {
        guard let desk, let step = try? desk.nextStep() else { return nil }
        return guideItem(step)
    }

    /// desk.Tips().
    func tipsOn() -> Bool {
        guard let desk, let on = try? desk.tips() else { return true }
        return on
    }

    /// desk.SetTips(on).
    func setTips(_ on: Bool) {
        guard let desk else { return }
        do { try desk.setTips(on) } catch { CrashLog.write(NewsroomKit.errorMessage(error)) }
    }

    /// desk.TakeTip(id): the tip to show now, or nil; taking it records it as shown.
    func takeTip(_ id: String) -> GuideTip? {
        guard let desk, let tip = try? desk.takeTip(id) else { return nil }
        return GuideTip(title: tip.title, text: tip.text)
    }

    /// desk.IsSample(case): the case is the fictional sample.
    func isSample(_ caseId: Int64) -> Bool {
        guard let desk, let sample = try? desk.isSample(caseId) else { return false }
        return sample
    }

    /// Whether desk.SuggestedTopics() has any.
    func hasSuggestedTopics() -> Bool {
        guard let desk, let found = try? desk.suggestedTopics() else { return false }
        return !found.isEmpty
    }
}
