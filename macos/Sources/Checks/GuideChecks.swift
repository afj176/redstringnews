// checks.md 3j: know your desk, and the sample that keeps nothing (guide.md), offline.
// windows/Checks/Program.cs `GuideChecks()`.
import Foundation
import NewsroomKit

func guideChecks() throws {
    let folder = tempPath("rsn-guide-\(DotnetText.guidN())")
    defer { remove(folder) }
    let desk = try Desk(folder)
    defer { desk.close() }

    // 65.1
    let welcomed = try desk.welcome()
    let again = try desk.welcome()
    let go = ["models", "beat", "wire", "sources", "memory", "collections", "safekeeping", "packs", "cases"]
    let counted = Guide.groups.count == 5 && Guide.items.count == 21 && Guide.tips.count == 5
        && Set(Guide.items.map(\.id)).count == 21
    let filled = Guide.items.allSatisfy { item in
        Guide.groups.contains { $0.id == item.group } && go.contains(item.go) && !item.title.isEmpty && !item.how.isEmpty
    }
    let first = try desk.nextStep()?.id
    let nothing = try desk.catchUp()
    try desk.addOwnTopic("Port dredging")
    let caught = try desk.catchUp()
    let once = try desk.did("model")
    let twice = try desk.did("model")
    let unknown = try desk.did("nothing")
    let second = try desk.nextStep()?.id
    try desk.did("refresh")
    let part = try desk.proficiency()
    let partly = part.count == 5 && part[0].count == 2 && !part[0].complete && part[0].items.count == 4
    try desk.did("investigate")
    try desk.did("beat")
    let tip = try desk.takeTip("board")
    let tipAgain = try desk.takeTip("board")
    try desk.setTips(false)
    let off = try desk.takeTip("packs")
    try desk.setTips(true)
    let on = try desk.takeTip("packs")
    let nope = try desk.takeTip("nope")
    let ticked = try desk.done().joined(separator: ",")
    let all = try desk.proficiency()
    let last = try desk.nextStep()
    let stepsOk = first == "model" && nothing == 0 && caught == 1 && once && !twice && !unknown && second == "beat" && partly
    let doneOk = ticked == "topic,model,refresh,investigate,beat" && all.count == 5 && all[0].complete && !all[1].complete && last == nil
    let tipsOk = tip?.title == "The board can fill the screen" && tipAgain == nil && off == nil && on?.id == "packs" && nope == nil
    try check(welcomed && !again && counted && filled && stepsOk && doneOk && tipsOk,
              "A new newsroom is welcomed once, and what it has done is ticked")

    // 65.2
    let sample = try Sample.load(desk)
    let links = try desk.allLinks(sample)
    for l in links { try desk.judgeLink(l.id, "accepted") }
    guard let firstLink = links.first else { throw CheckFailed(name: "Nothing done in the sample is learned or kept") }
    let named = try desk.namePattern(firstLink.id, "Water shape")
    let material = try desk.topicMaterial()
    let held = try desk.kept()
    let later = try desk.welcome()
    let learned = try desk.learnedPatterns().count
    let namedCount = try desk.namedPatterns().count
    let suggested = try desk.suggestedTopics().count
    try Sample.remove(desk)
    let after = try desk.kept()
    let stillSample = try desk.isSample(sample)
    let casesLeft = try desk.cases().count
    let taughtNothing = links.count == 13 && named.isEmpty && learned == 0 && namedCount == 0
        && material.cases.isEmpty && material.headlines.isEmpty && suggested == 0
    let heldOk = held.sources == 4 && held.facts == 8 && held.passages > 0 && held.parties > 0 && !later
    let goneOk = after.sources == 0 && after.passages == 0 && after.facts == 0 && after.parties == 0 && casesLeft == 0 && !stillSample
    try check(taughtNothing && heldOk && goneOk, "Nothing done in the sample is learned or kept")
}
