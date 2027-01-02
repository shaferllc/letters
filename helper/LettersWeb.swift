// Draws a message's page and says where its links are. Started by Letters, once for each page:
// LettersWeb <page.html> <folder> <width> <scale>. Prints JSON.
import AppKit
import AVFoundation
import Contacts
import CoreImage
import EventKit
import FoundationModels
import ImageIO
import JavaScriptCore
import LocalAuthentication
import MapKit
import NaturalLanguage
import PDFKit
import Speech
import Translation
import Vision
import WebKit

/// Any image as a small square of plain RGBA on white, which is all Letters will read.
func square(_ source: CGImageSource, _ size: Int, least: Int) -> Data? {
    // An .ico holds several sizes.
    var best: CGImage?
    for i in 0..<min(CGImageSourceGetCount(source), 20) {
        let options = [kCGImageSourceCreateThumbnailFromImageAlways: true, kCGImageSourceThumbnailMaxPixelSize: 512] as CFDictionary
        if let image = CGImageSourceCreateThumbnailAtIndex(source, i, options), image.width > (best?.width ?? 0) { best = image }
    }
    guard let image = best, max(image.width, image.height) >= least else { return nil }
    var bytes = Data(count: size * size * 4)
    let drawn = bytes.withUnsafeMutableBytes { (raw: UnsafeMutableRawBufferPointer) -> Bool in
        guard let space = CGColorSpace(name: CGColorSpace.sRGB),
              let context = CGContext(data: raw.baseAddress, width: size, height: size, bitsPerComponent: 8, bytesPerRow: size * 4,
                                      space: space, bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue) else { return false }
        let whole = CGRect(x: 0, y: 0, width: size, height: size)
        context.setFillColor(CGColor(red: 1, green: 1, blue: 1, alpha: 1))
        context.fill(whole)
        context.interpolationQuality = .high
        let k = Double(size) / Double(max(image.width, image.height))
        let (w, h) = (Double(image.width) * k, Double(image.height) * k)
        context.draw(image, in: CGRect(x: (Double(size) - w) / 2, y: (Double(size) - h) / 2, width: w, height: h))
        return true
    }
    return drawn ? bytes : nil
}

/// LettersWeb icon <image> <out> <size>
func shrink(_ from: String, _ to: String, _ size: Int) -> Int32 {
    guard (16...512).contains(size), let source = CGImageSourceCreateWithURL(URL(fileURLWithPath: from) as CFURL, nil),
          let bytes = square(source, size, least: 32) else { return 5 }
    return (try? bytes.write(to: URL(fileURLWithPath: to))) == nil ? 6 : 0
}

/// LettersWeb faces <folder> <size>: the photos in Contacts, and a list of whose they are.
func faces(_ folder: String, _ size: Int) -> Int32 {
    guard let store = contacts() else { return 7 }
    var out: [[String: Any]] = []
    let keys = [CNContactEmailAddressesKey, CNContactThumbnailImageDataKey] as [CNKeyDescriptor]
    try? store.enumerateContacts(with: CNContactFetchRequest(keysToFetch: keys)) { contact, stop in
        if out.count >= 2000 { stop.pointee = true }
        let emails = contact.emailAddresses.map { String($0.value).lowercased() }
        guard !emails.isEmpty, let photo = contact.thumbnailImageData,
              let source = CGImageSourceCreateWithData(photo as CFData, nil),
              let bytes = square(source, size, least: 16) else { return }
        let name = "face-\(out.count)"
        if (try? bytes.write(to: URL(fileURLWithPath: folder).appendingPathComponent(name))) != nil {
            out.append(["emails": emails, "file": name])
        }
    }
    guard let said = try? JSONSerialization.data(withJSONObject: out) else { return 8 }
    FileHandle.standardOutput.write(said)
    return 0
}

/// The Contacts on this Mac, once the person has let Letters see them.
func contacts() -> CNContactStore? {
    let store = CNContactStore()
    let wait = DispatchSemaphore(value: 0)
    var allowed = false
    store.requestAccess(for: .contacts) { yes, _ in
        allowed = yes
        wait.signal()
    }
    wait.wait()
    return allowed ? store : nil
}

let cardKeys = [CNContactIdentifierKey, CNContactGivenNameKey, CNContactFamilyNameKey, CNContactNicknameKey, CNContactOrganizationNameKey, CNContactJobTitleKey,
                CNContactEmailAddressesKey, CNContactPhoneNumbersKey, CNContactPostalAddressesKey, CNContactBirthdayKey,
                CNContactUrlAddressesKey, CNContactDatesKey] as [CNKeyDescriptor]

/// A card as Letters reads it. Each line has an id, so a change can say which one it's to.
func card(_ c: CNContact) -> [String: Any] {
    let label = { (l: String?) -> String in l.map { CNLabeledValue<NSString>.localizedString(forLabel: $0) } ?? "" }
    var out: [String: Any] = [
        "id": c.identifier, "given": c.givenName, "family": c.familyName, "nick": c.nickname, "company": c.organizationName, "title": c.jobTitle,
        "emails": c.emailAddresses.map { ["id": $0.identifier, "label": label($0.label), "value": $0.value as String] },
        "phones": c.phoneNumbers.map { ["id": $0.identifier, "label": label($0.label), "value": $0.value.stringValue] },
        "places": c.postalAddresses.map { ["id": $0.identifier, "label": label($0.label), "value": CNPostalAddressFormatter.string(from: $0.value, style: .mailingAddress),
                                             "street": $0.value.street, "city": $0.value.city, "state": $0.value.state, "zip": $0.value.postalCode, "country": $0.value.country] },
        "sites": c.urlAddresses.map { ["id": $0.identifier, "label": label($0.label), "value": $0.value as String] },
        "dates": c.dates.compactMap { d -> [String: Any]? in
            let (month, day, year) = (d.value.month, d.value.day, d.value.year)
            guard (1...12).contains(month), (1...31).contains(day) else { return nil }
            return ["label": label(d.label), "month": month, "day": day, "year": year == NSDateComponentUndefined ? 0 : year]
        },
    ]
    if let b = c.birthday, let month = b.month, let day = b.day { out["birthday"] = ["month": month, "day": day, "year": b.year ?? 0] }
    return out
}

/// LettersWeb contacts: everyone in Contacts, and the lists they're in. Only looks.
func book() -> Int32 {
    guard let store = contacts() else { return 7 }
    var all: [[String: Any]] = []
    do {
        try store.enumerateContacts(with: CNContactFetchRequest(keysToFetch: cardKeys)) { c, stop in
            if all.count >= 20_000 { stop.pointee = true }
            all.append(card(c))
        }
    } catch { return 9 }
    let lists: [[String: Any]] = ((try? store.groups(matching: nil)) ?? []).map { g in
        let some = (try? store.unifiedContacts(matching: CNContact.predicateForContactsInGroup(withIdentifier: g.identifier), keysToFetch: [CNContactEmailAddressesKey] as [CNKeyDescriptor])) ?? []
        return ["name": g.name, "emails": some.compactMap { $0.emailAddresses.first.map { String($0.value).lowercased() } }]
    }
    return tell(["cards": all, "lists": lists])
}

/// The label a word stands for, or the word itself as a label of someone's own.
func labeled(_ word: String, _ usual: String) -> String {
    switch word {
    case "": return usual
    case "home": return CNLabelHome
    case "work": return CNLabelWork
    case "school": return CNLabelSchool
    case "other": return CNLabelOther
    case "mobile": return CNLabelPhoneNumberMobile
    case "iPhone": return CNLabelPhoneNumberiPhone
    case "main": return CNLabelPhoneNumberMain
    case "homepage": return CNLabelURLAddressHomePage
    default: return word
    }
}

/// Lines as they were with what was changed. One that wasn't touched stays the same line.
func changed<T>(_ old: [CNLabeledValue<T>], _ lines: [[String: Any]], _ usual: String, _ value: ([String: Any], T?) -> T?) -> [CNLabeledValue<T>] {
    lines.compactMap { l in
        let was = old.first { $0.identifier == l["id"] as? String }
        guard let v = value(l, was?.value) else { return nil }
        guard let word = l["label"] as? String else { return was?.settingValue(v) ?? CNLabeledValue(label: usual, value: v) }
        if let was = was {
            let said = was.label.map { CNLabeledValue<NSString>.localizedString(forLabel: $0) } ?? ""
            return said == word ? was.settingValue(v) : was.settingLabel(labeled(word, usual), value: v)
        }
        return CNLabeledValue(label: labeled(word, usual), value: v)
    }
}

/// A street address with the parts that are named put in.
func placed(_ l: [String: Any], _ was: CNPostalAddress?) -> CNPostalAddress? {
    let a = (was?.mutableCopy() as? CNMutablePostalAddress) ?? CNMutablePostalAddress()
    if let v = l["street"] as? String { a.street = v }
    if let v = l["city"] as? String { a.city = v }
    if let v = l["state"] as? String { a.state = v }
    if let v = l["zip"] as? String { a.postalCode = v }
    if let v = l["country"] as? String { a.country = v }
    return (a.street + a.city + a.state + a.postalCode).isEmpty ? nil : a
}

func input() -> [String: Any]? {
    try? JSONSerialization.jsonObject(with: FileHandle.standardInput.readDataToEndOfFile()) as? [String: Any]
}

/// Everything a card file takes, and the picture, which one leaves out.
let wholeKeys = [CNContactVCardSerialization.descriptorForRequiredKeys(), CNContactImageDataKey as CNKeyDescriptor] + cardKeys

/// The groups in Contacts a card is in.
func groups(_ store: CNContactStore, _ id: String) -> [String] {
    ((try? store.groups(matching: nil)) ?? []).filter { g in
        let all = (try? store.unifiedContacts(matching: CNContact.predicateForContactsInGroup(withIdentifier: g.identifier), keysToFetch: [CNContactIdentifierKey as CNKeyDescriptor])) ?? []
        return all.contains { $0.identifier == id }
    }.map(\.identifier)
}

func join(_ store: CNContactStore, _ c: CNContact, _ groups: [String]) {
    for g in (try? store.groups(matching: CNGroup.predicateForGroups(withIdentifiers: groups))) ?? [] where !groups.isEmpty {
        let ask = CNSaveRequest()
        ask.addMember(c, to: g)
        try? store.execute(ask)
    }
}

/// What it takes to put a card back.
func copied(_ store: CNContactStore, _ c: CNContact) -> [String: Any]? {
    guard let v = try? CNContactVCardSerialization.data(with: [c]) else { return nil }
    return ["vcard": v.base64EncodedString(), "image": c.imageData?.base64EncodedString() ?? "", "groups": groups(store, c.identifier)]
}

/// LettersWeb card-file, with ids on the way in: those cards, as a card file holds them. Only looks.
func cardFile() -> Int32 {
    guard let ids = input()?["ids"] as? [String] else { return 2 }
    guard let store = contacts() else { return 7 }
    let all = ids.compactMap { try? store.unifiedContact(withIdentifier: $0, keysToFetch: [CNContactVCardSerialization.descriptorForRequiredKeys()]) }
    guard !all.isEmpty, let said = try? CNContactVCardSerialization.data(with: all) else { return 11 }
    FileHandle.standardOutput.write(said)
    return 0
}

/// LettersWeb card-read, with a card file on the way in: who's in it, and each as a file of its own.
func cardRead() -> Int32 {
    guard let all = try? CNContactVCardSerialization.contacts(with: FileHandle.standardInput.readDataToEndOfFile()), !all.isEmpty else { return 12 }
    return tell(["cards": all.prefix(2000).compactMap { c -> [String: Any]? in
        guard let v = try? CNContactVCardSerialization.data(with: [c]) else { return nil }
        return ["card": card(c), "raw": ["vcard": v.base64EncodedString(), "image": c.imageData?.base64EncodedString() ?? "", "groups": [String]()] as [String: Any]]
    }])
}

/// LettersWeb card-drop, with ids on the way in: deletes those cards, and says what it takes to put them back. One
/// that couldn't be put back isn't deleted.
func cardDrop() -> Int32 {
    guard let ids = input()?["ids"] as? [String], !ids.isEmpty else { return 2 }
    guard let store = contacts() else { return 7 }
    let ask = CNSaveRequest()
    var was: [[String: Any]] = []
    for id in ids {
        guard let c = try? store.unifiedContact(withIdentifier: id, keysToFetch: wholeKeys), let copy = copied(store, c), let m = c.mutableCopy() as? CNMutableContact else { return 11 }
        was.append(copy)
        ask.delete(m)
    }
    do { try store.execute(ask) } catch { return 9 }
    return tell(["was": was])
}

/// LettersWeb card-back, with what card-drop or card-merge said on the way in: puts those cards in, and takes out the
/// ones named, all at once.
func cardBack() -> Int32 {
    guard let said = input(), let was = said["was"] as? [[String: Any]], !was.isEmpty else { return 2 }
    guard let store = contacts() else { return 7 }
    let ask = CNSaveRequest()
    var made: [(CNMutableContact, [String])] = []
    for w in was {
        guard let v = (w["vcard"] as? String).flatMap({ Data(base64Encoded: $0) }), let c = try? CNContactVCardSerialization.contacts(with: v).first, let m = c.mutableCopy() as? CNMutableContact else { return 12 }
        if let i = (w["image"] as? String).flatMap({ Data(base64Encoded: $0) }), !i.isEmpty { m.imageData = i }
        ask.add(m, toContainerWithIdentifier: nil)
        made.append((m, w["groups"] as? [String] ?? []))
    }
    for id in said["drop"] as? [String] ?? [] {
        guard let m = (try? store.unifiedContact(withIdentifier: id, keysToFetch: cardKeys))?.mutableCopy() as? CNMutableContact else { continue }
        ask.delete(m)
    }
    do { try store.execute(ask) } catch { return 9 }
    for (c, g) in made { join(store, c, g) }
    return tell(["ids": made.map { $0.0.identifier }])
}

/// LettersWeb card-merge, with the id to keep and the ones to put into it: one card with everything on them, and what
/// it takes to have them all back.
func cardMerge() -> Int32 {
    guard let said = input(), let keep = said["keep"] as? String, let drop = said["drop"] as? [String], !drop.isEmpty, !drop.contains(keep) else { return 2 }
    guard let store = contacts() else { return 7 }
    guard let first = try? store.unifiedContact(withIdentifier: keep, keysToFetch: wholeKeys), let one = first.mutableCopy() as? CNMutableContact, let copy = copied(store, first) else { return 11 }
    var (was, others, into) = ([copy], [CNContact](), [String]())
    let ask = CNSaveRequest()
    let tail = { (n: CNPhoneNumber) -> String in String((n.stringValue.lowercased().components(separatedBy: CharacterSet(charactersIn: "x,;")).first ?? "").filter(\.isNumber).suffix(10)) }
    for id in drop {
        guard let c = try? store.unifiedContact(withIdentifier: id, keysToFetch: wholeKeys), let copy = copied(store, c), let m = c.mutableCopy() as? CNMutableContact else { return 11 }
        was.append(copy)
        others.append(c)
        into += copy["groups"] as? [String] ?? []
        ask.delete(m)
    }
    for c in others {
        if one.givenName.isEmpty && one.familyName.isEmpty { (one.givenName, one.familyName) = (c.givenName, c.familyName) }
        if one.nickname.isEmpty { one.nickname = c.nickname }
        if one.organizationName.isEmpty { one.organizationName = c.organizationName }
        if one.jobTitle.isEmpty { one.jobTitle = c.jobTitle }
        if one.birthday == nil { one.birthday = c.birthday }
        if one.imageData == nil, let i = c.imageData { one.imageData = i }
        one.emailAddresses += c.emailAddresses.filter { e in !one.emailAddresses.contains { ($0.value as String).lowercased() == (e.value as String).lowercased() } }.map { CNLabeledValue(label: $0.label, value: $0.value) }
        one.phoneNumbers += c.phoneNumbers.filter { p in !one.phoneNumbers.contains { tail($0.value) == tail(p.value) } }.map { CNLabeledValue(label: $0.label, value: $0.value) }
        one.postalAddresses += c.postalAddresses.filter { a in !one.postalAddresses.contains { $0.value == a.value } }.map { CNLabeledValue(label: $0.label, value: $0.value) }
        one.urlAddresses += c.urlAddresses.filter { u in !one.urlAddresses.contains { $0.value == u.value } }.map { CNLabeledValue(label: $0.label, value: $0.value) }
        one.dates += c.dates.filter { d in !one.dates.contains { $0.value == d.value } }.map { CNLabeledValue(label: $0.label, value: $0.value) }
    }
    ask.update(one)
    do { try store.execute(ask) } catch { return 9 }
    join(store, one, Array(Set(into)))
    return tell(["id": one.identifier, "was": was])
}

/// LettersWeb contact, with a card as JSON on the way in: adds it, or changes the one it's for. Only what's named
/// changes, and nothing is ever deleted but a line that was taken off.
func keep() -> Int32 {
    guard let said = try? JSONSerialization.jsonObject(with: FileHandle.standardInput.readDataToEndOfFile()) as? [String: Any] else { return 2 }
    guard let store = contacts() else { return 7 }
    let id = said["id"] as? String ?? ""
    let c: CNMutableContact
    if id.isEmpty { c = CNMutableContact() } else {
        guard let old = try? store.unifiedContact(withIdentifier: id, keysToFetch: cardKeys), let copy = old.mutableCopy() as? CNMutableContact else { return 11 }
        c = copy
    }
    if let v = said["given"] as? String { c.givenName = v }
    if let v = said["family"] as? String { c.familyName = v }
    if let v = said["company"] as? String { c.organizationName = v }
    if let v = said["title"] as? String { c.jobTitle = v }
    let words = { (l: [String: Any]) -> String? in (l["value"] as? String).flatMap { $0.isEmpty ? nil : $0 } }
    if let v = said["nick"] as? String { c.nickname = v }
    if let lines = said["emails"] as? [[String: Any]] { c.emailAddresses = changed(c.emailAddresses, lines, CNLabelWork) { l, _ in words(l).map { $0 as NSString } } }
    if let lines = said["sites"] as? [[String: Any]] { c.urlAddresses = changed(c.urlAddresses, lines, CNLabelURLAddressHomePage) { l, _ in words(l).map { $0 as NSString } } }
    if let lines = said["phones"] as? [[String: Any]] { c.phoneNumbers = changed(c.phoneNumbers, lines, CNLabelPhoneNumberMobile) { l, was in words(l).map { was?.stringValue == $0 ? was! : CNPhoneNumber(stringValue: $0) } } }
    if let lines = said["places"] as? [[String: Any]] { c.postalAddresses = changed(c.postalAddresses, lines, CNLabelHome, placed) }
    if let b = said["birthday"] as? [String: Any], let month = b["month"] as? Int, let day = b["day"] as? Int {
        if month == 0 { c.birthday = nil } else {
            var d = DateComponents()
            (d.month, d.day) = (month, day)
            if let y = b["year"] as? Int, y > 0 { d.year = y }
            c.birthday = d
        }
    }
    let ask = CNSaveRequest()
    if id.isEmpty { ask.add(c, toContainerWithIdentifier: nil) } else { ask.update(c) }
    do { try store.execute(ask) } catch { return 9 }
    return tell(["id": c.identifier])
}

/// The calendars on this Mac, once the person has let Letters see them.
func calendars() -> EKEventStore? {
    let store = EKEventStore()
    let wait = DispatchSemaphore(value: 0)
    var allowed = false
    let done: (Bool, Error?) -> Void = { yes, _ in
        allowed = yes
        wait.signal()
    }
    if #available(macOS 14.0, *) { store.requestFullAccessToEvents(completion: done) } else { store.requestAccess(to: .event, completion: done) }
    wait.wait()
    return allowed ? store : nil
}

func tell(_ what: Any) -> Int32 {
    guard let said = try? JSONSerialization.data(withJSONObject: what) else { return 8 }
    FileHandle.standardOutput.write(said)
    return 0
}

func shade(_ c: EKCalendar?) -> Int {
    guard let c = c?.cgColor, let s = NSColor(cgColor: c)?.usingColorSpace(.sRGB) else { return 0x3b82f6 }
    let part = { (v: CGFloat) -> Int in Int((min(max(v, 0), 1) * 255).rounded()) }
    return part(s.redComponent) << 16 | part(s.greenComponent) << 8 | part(s.blueComponent)
}

/// Whether an event is only yours: on a calendar that can be changed, with nobody else on it.
func alone(_ e: EKEvent) -> Bool {
    (e.calendar?.allowsContentModifications ?? false) && !e.hasAttendees
}

/// How often an event comes, in a word.
func every(_ e: EKEvent) -> String {
    guard let r = e.recurrenceRules?.first else { return "" }
    if r.interval != 1 { return "other" }
    switch r.frequency {
    case .daily: return "day"
    case .weekly:
        let n = r.daysOfTheWeek?.count ?? 1
        return n == 1 ? "week" : n == 5 ? "weekday" : "other"
    case .monthly: return "month"
    case .yearly: return "year"
    @unknown default: return "other"
    }
}

func rule(_ word: String) -> EKRecurrenceRule? {
    switch word {
    case "day": return EKRecurrenceRule(recurrenceWith: .daily, interval: 1, end: nil)
    case "week": return EKRecurrenceRule(recurrenceWith: .weekly, interval: 1, end: nil)
    case "weekday":
        let days: [EKWeekday] = [.monday, .tuesday, .wednesday, .thursday, .friday]
        return EKRecurrenceRule(recurrenceWith: .weekly, interval: 1, daysOfTheWeek: days.map { EKRecurrenceDayOfWeek($0) }, daysOfTheMonth: nil, monthsOfTheYear: nil, weeksOfTheYear: nil, daysOfTheYear: nil, setPositions: nil, end: nil)
    case "month": return EKRecurrenceRule(recurrenceWith: .monthly, interval: 1, end: nil)
    case "year": return EKRecurrenceRule(recurrenceWith: .yearly, interval: 1, end: nil)
    default: return nil
    }
}

/// When an event is over. One that takes whole days ends within its last day, or the day after would count too.
func last(_ from: Date, _ to: Date, _ whole: Bool) -> Date {
    whole && to > from ? to.addingTimeInterval(-1) : to
}

/// One event, and the right one when it comes more than once.
func find(_ store: EKEventStore, _ id: String, _ at: Date?) -> EKEvent? {
    if let at = at {
        let near = store.predicateForEvents(withStart: at.addingTimeInterval(-1), end: at.addingTimeInterval(1), calendars: nil)
        if let e = store.events(matching: near).first(where: { $0.eventIdentifier == id && abs($0.startDate.timeIntervalSince(at)) < 1 }) { return e }
    }
    return store.event(withIdentifier: id)
}

/// Someone on an event: what they're called, their address, and what they said.
func who(_ p: EKParticipant) -> [String: Any] {
    let said: String
    switch p.participantStatus {
    case .accepted: said = "yes"
    case .declined: said = "no"
    case .tentative: said = "maybe"
    default: said = ""
    }
    let at = p.url.absoluteString
    let address = at.lowercased().hasPrefix("mailto:") ? (String(at.dropFirst(7)).removingPercentEncoding ?? "") : ""
    return ["name": p.name ?? "", "address": address.lowercased(), "said": said, "me": p.isCurrentUser]
}

/// LettersWeb day <from> <to>: what's on the calendars between two moments. Only looks.
func day(_ from: Double, _ to: Double) -> Int32 {
    guard to > from, to - from < 100 * 86_400 else { return 2 }
    guard let store = calendars() else { return 7 }
    let between = store.predicateForEvents(withStart: Date(timeIntervalSince1970: from), end: Date(timeIntervalSince1970: to), calendars: nil)
    let all: [[String: Any]] = store.events(matching: between).prefix(1000).compactMap { e in
        let declined = e.attendees?.contains { $0.isCurrentUser && $0.participantStatus == .declined } ?? false
        if declined || e.status == .canceled { return nil }
        let words = [e.url?.absoluteString ?? "", e.location ?? "", String((e.notes ?? "").prefix(6000))].joined(separator: "\n")
        return ["title": e.title ?? "Busy", "starts": Int(e.startDate.timeIntervalSince1970), "ends": Int(e.endDate.timeIntervalSince1970),
                "whole": e.isAllDay, "free": e.availability == .free, "calendar": e.calendar?.title ?? "", "color": shade(e.calendar),
                "id": e.eventIdentifier ?? "", "place": e.location ?? "", "words": words, "alone": alone(e),
                "notes": String((e.notes ?? "").prefix(6000)), "link": e.url?.absoluteString ?? "", "every": every(e), "alert": (e.alarms?.first.map { Int(-$0.relativeOffset / 60) } ?? -1), "list": e.calendar?.calendarIdentifier ?? "",
                "people": (e.attendees ?? []).prefix(60).map { who($0) } as [[String: Any]]] as [String: Any]
    }
    return tell(all)
}

/// LettersWeb calendars: all of them, the usual one first, and which can be added to.
func places() -> Int32 {
    guard let store = calendars() else { return 7 }
    let usual = store.defaultCalendarForNewEvents?.calendarIdentifier
    let all = store.calendars(for: .event)
    let sorted = all.filter { $0.calendarIdentifier == usual } + all.filter { $0.calendarIdentifier != usual }
    return tell(sorted.map { ["id": $0.calendarIdentifier, "name": $0.title, "from": $0.source?.title ?? "", "color": shade($0), "can": $0.allowsContentModifications] as [String: Any] })
}

/// LettersWeb change, with what to do as JSON on the way in: adds, moves or deletes one event.
/// One with other people on it is left alone.
func change() -> Int32 {
    guard let said = try? JSONSerialization.jsonObject(with: FileHandle.standardInput.readDataToEndOfFile()) as? [String: Any],
          let what = said["what"] as? String else { return 2 }
    guard let store = calendars() else { return 7 }
    let moment = { (k: String) -> Date? in (said[k] as? NSNumber).map { Date(timeIntervalSince1970: $0.doubleValue) } }
    do {
        if what == "add" {
            guard let from = moment("starts"), let to = moment("ends"), to >= from, let title = said["title"] as? String else { return 2 }
            let e = EKEvent(eventStore: store)
            e.title = title
            e.startDate = from
            e.isAllDay = said["whole"] as? Bool ?? false
            e.endDate = last(from, to, e.isAllDay)
            if let p = said["place"] as? String, !p.isEmpty { e.location = p }
            if let l = said["link"] as? String, let u = URL(string: l) { e.url = u }
            if let n = said["notes"] as? String, !n.isEmpty { e.notes = n }
            let picked = (said["calendar"] as? String).flatMap { store.calendar(withIdentifier: $0) }
            guard let c = picked ?? store.defaultCalendarForNewEvents, c.allowsContentModifications else { return 10 }
            e.calendar = c
            if let a = said["alert"] as? Int, a >= 0 { e.addAlarm(EKAlarm(relativeOffset: Double(-a * 60))) }
            if let r = (said["every"] as? String).flatMap(rule) { e.addRecurrenceRule(r) }
            try store.save(e, span: .thisEvent, commit: true)
            return tell(["id": e.eventIdentifier ?? ""])
        }
        guard let id = said["id"] as? String, let e = find(store, id, moment("at")) else { return 11 }
        guard alone(e) else { return 12 }
        // Only this one, or this and every one after it.
        let span: EKSpan = said["later"] as? Bool ?? false ? .futureEvents : .thisEvent
        if what == "move" {
            guard let from = moment("starts"), let to = moment("ends"), to >= from else { return 2 }
            e.startDate = from
            e.endDate = last(from, to, e.isAllDay)
            try store.save(e, span: span, commit: true)
        } else if what == "edit" {
            guard let from = moment("starts"), let to = moment("ends"), to >= from, let title = said["title"] as? String else { return 2 }
            e.title = title
            e.isAllDay = said["whole"] as? Bool ?? false
            e.startDate = from
            e.endDate = last(from, to, e.isAllDay)
            if let p = said["place"] as? String { e.location = p.isEmpty ? nil : p }
            if let n = said["notes"] as? String { e.notes = n.isEmpty ? nil : n }
            if let c = (said["calendar"] as? String).flatMap({ store.calendar(withIdentifier: $0) }), c.calendarIdentifier != e.calendar?.calendarIdentifier {
                guard c.allowsContentModifications else { return 10 }
                e.calendar = c
            }
            if let a = said["alert"] as? Int { e.alarms = a >= 0 ? [EKAlarm(relativeOffset: Double(-a * 60))] : nil }
            if let r = said["every"] as? String { e.recurrenceRules = rule(r).map { [$0] } }
            try store.save(e, span: span, commit: true)
        } else if what == "delete" {
            try store.remove(e, span: span, commit: true)
        } else { return 2 }
        return tell(["id": id])
    } catch { return 9 }
}

/// Apple's Reminders, once the person has said yes.
func reminders() -> EKEventStore? {
    let store = EKEventStore()
    let wait = DispatchSemaphore(value: 0)
    var allowed = false
    let done: (Bool, Error?) -> Void = { yes, _ in
        allowed = yes
        wait.signal()
    }
    if #available(macOS 14.0, *) { store.requestFullAccessToReminders(completion: done) } else { store.requestAccess(to: .reminder, completion: done) }
    wait.wait()
    return allowed ? store : nil
}

/// LettersWeb reminders <from> <to>: what's due between two moments and isn't done. Only looks.
func due(_ from: Double, _ to: Double) -> Int32 {
    guard let store = reminders() else { return 7 }
    let wait = DispatchSemaphore(value: 0)
    var all: [[String: Any]] = []
    let open = store.predicateForIncompleteReminders(withDueDateStarting: Date(timeIntervalSince1970: from - 1), ending: Date(timeIntervalSince1970: to), calendars: nil)
    store.fetchReminders(matching: open) { found in
        all = (found ?? []).prefix(500).compactMap { r in
            guard let c = r.dueDateComponents, let at = Calendar.current.date(from: c) else { return nil }
            return ["id": r.calendarItemIdentifier, "title": r.title ?? "", "due": Int(at.timeIntervalSince1970), "done": false]
        }
        wait.signal()
    }
    wait.wait()
    return tell(all)
}

/// LettersWeb drive, with from, to and arrive as JSON on the way in: minutes by car, as Apple Maps reckons it.
func drive() {
    guard let said = try? JSONSerialization.jsonObject(with: FileHandle.standardInput.readDataToEndOfFile()) as? [String: Any],
          let from = said["from"] as? String, let to = said["to"] as? String, let arrive = (said["arrive"] as? NSNumber)?.doubleValue else { exit(2) }
    func place(_ words: String, near: MKMapItem?, then: @escaping (MKMapItem) -> Void) {
        let ask = MKLocalSearch.Request()
        ask.naturalLanguageQuery = words
        if let c = near?.placemark.coordinate { ask.region = MKCoordinateRegion(center: c, latitudinalMeters: 200_000, longitudinalMeters: 200_000) }
        MKLocalSearch(request: ask).start { got, _ in
            guard let found = got?.mapItems.first else { exit(9) }
            then(found)
        }
    }
    place(from, near: nil) { home in
        place(to, near: home) { there in
            let way = MKDirections.Request()
            way.source = home
            way.destination = there
            way.transportType = .automobile
            way.arrivalDate = Date(timeIntervalSince1970: arrive)
            MKDirections(request: way).calculateETA { got, _ in
                guard let t = got?.expectedTravelTime else { exit(9) }
                exit(tell(["minutes": Int((t / 60).rounded(.up))]))
            }
        }
    }
    // It answers on the main queue. Nobody waits longer than this.
    DispatchQueue.main.asyncAfter(deadline: .now() + 20) { exit(9) }
    dispatchMain()
}

/// LettersWeb map, with a city, a size and whether it's dark as JSON on the way in: a picture of where it is, as dots, with
/// a pin. Apple Maps is asked about the city and nothing else.
func map() {
    guard let said = try? JSONSerialization.jsonObject(with: FileHandle.standardInput.readDataToEndOfFile()) as? [String: Any],
          let place = said["place"] as? String, let w = (said["width"] as? NSNumber)?.doubleValue, let h = (said["height"] as? NSNumber)?.doubleValue,
          (50...1000).contains(w), (50...1000).contains(h) else { exit(2) }
    let ask = MKLocalSearch.Request()
    ask.naturalLanguageQuery = place
    ask.resultTypes = .address
    MKLocalSearch(request: ask).start { got, _ in
        guard let at = got?.mapItems.first?.placemark.coordinate else { exit(9) }
        let o = MKMapSnapshotter.Options()
        o.region = MKCoordinateRegion(center: at, latitudinalMeters: 26_000, longitudinalMeters: 26_000 * w / h)
        o.size = NSSize(width: w, height: h)
        if said["dark"] as? Bool == true { o.appearance = NSAppearance(named: .darkAqua) }
        MKMapSnapshotter(options: o).start { shot, _ in
            guard let shot else { exit(9) }
            guard let dots = dots(Int(w * 2), Int(h * 2), { c in
                c.scaleBy(x: 2, y: 2)
                shot.image.draw(in: NSRect(x: 0, y: 0, width: w, height: h))
                let p = shot.point(for: at)
                for (r, color) in [(15.0, NSColor.systemOrange.withAlphaComponent(0.28)), (7.5, NSColor.white), (5.5, NSColor.systemOrange)] {
                    color.setFill()
                    NSBezierPath(ovalIn: NSRect(x: p.x - r, y: p.y - r, width: r * 2, height: r * 2)).fill()
                }
            }) else { exit(6) }
            FileHandle.standardOutput.write(dots)
            exit(0)
        }
    }
    DispatchQueue.main.asyncAfter(deadline: .now() + 20) { exit(9) }
    dispatchMain()
}

/// Draws something and gives its dots, a row after another from the top.
func dots(_ w: Int, _ h: Int, _ draw: (CGContext) -> Void) -> Data? {
    var bytes = [UInt8](repeating: 255, count: w * h * 4)
    let done = bytes.withUnsafeMutableBytes { b -> Bool in
        guard let c = CGContext(data: b.baseAddress, width: w, height: h, bitsPerComponent: 8, bytesPerRow: w * 4, space: CGColorSpace(name: CGColorSpace.sRGB)!, bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue) else { return false }
        NSGraphicsContext.saveGraphicsState()
        NSGraphicsContext.current = NSGraphicsContext(cgContext: c, flipped: false)
        draw(c)
        NSGraphicsContext.restoreGraphicsState()
        return true
    }
    return done ? Data(bytes) : nil
}

/// LettersWeb pictures, with pictures as base64 and a width on the way in: each as its width and height, and its dots.
func pictures() -> Int32 {
    guard let said = try? JSONSerialization.jsonObject(with: FileHandle.standardInput.readDataToEndOfFile()) as? [String: Any],
          let all = said["pictures"] as? [String], let wide = (said["width"] as? NSNumber)?.intValue, (32...1400).contains(wide) else { return 2 }
    for one in all.prefix(40) {
        guard let data = Data(base64Encoded: one, options: .ignoreUnknownCharacters), let source = CGImageSourceCreateWithData(data as CFData, nil),
              let image = CGImageSourceCreateThumbnailAtIndex(source, 0, [kCGImageSourceCreateThumbnailFromImageAlways: true, kCGImageSourceCreateThumbnailWithTransform: true, kCGImageSourceThumbnailMaxPixelSize: wide] as CFDictionary),
              let dots = dots(image.width, image.height, { $0.draw(image, in: CGRect(x: 0, y: 0, width: image.width, height: image.height)) }) else { continue }
        for n in [UInt32(image.width), UInt32(image.height)] { withUnsafeBytes(of: n.littleEndian) { FileHandle.standardOutput.write(Data($0)) } }
        FileHandle.standardOutput.write(dots)
    }
    return 0
}

/// LettersWeb run, with a script and a message as JSON on the way in: what the script says to draw, as JSON. It's given
/// nothing but the message. There's no network, no files and no clock to wait on, and it's stopped after two seconds.
func run() -> Int32 {
    DispatchQueue.global().asyncAfter(deadline: .now() + 2) { exit(9) }
    guard let said = try? JSONSerialization.jsonObject(with: FileHandle.standardInput.readDataToEndOfFile()) as? [String: Any],
          let script = said["script"] as? String, let mail = said["mail"] as? [String: Any],
          let data = try? JSONSerialization.data(withJSONObject: mail), let words = String(data: data, encoding: .utf8), let c = JSContext() else { return 2 }
    var wrong: [String: Any]?
    c.exceptionHandler = { _, e in
        if wrong == nil { wrong = ["error": e?.toString() ?? "It stopped.", "line": Int(e?.objectForKeyedSubscript("line")?.toInt32() ?? 0)] }
    }
    func give(_ v: [String: Any]) -> Int32 {
        guard let out = try? JSONSerialization.data(withJSONObject: v), out.count < 400_000 else { return 6 }
        FileHandle.standardOutput.write(out)
        return 0
    }
    c.setObject(words, forKeyedSubscript: "__said" as NSString)
    c.evaluateScript("""
    var console = { log() {}, warn() {}, error() {} };
    function days(date) {
      const a = new Date(date), b = new Date(); a.setHours(0, 0, 0, 0); b.setHours(0, 0, 0, 0);
      const n = Math.round((a - b) / 864e5);
      if (isNaN(n)) return "";
      return n === 0 ? "today" : n === 1 ? "tomorrow" : n === -1 ? "yesterday" : n > 0 ? "in " + n + " days" : -n + " days ago";
    }
    var __mail = JSON.parse(__said); __said = undefined;
    (() => {
      const sums = t => (String(t).match(/\\$ ?\\d[\\d,]*(\\.\\d\\d?)?/g) || []).map(s => parseFloat(s.replace(/[$, ]/g, "")));
      const dress = m => {
        m.when = new Date(m.when);
        m.money = sums(m.subject + "\\n" + m.text);
        m.find = r => { const g = (m.subject + "\\n" + m.text).match(r); return g ? (typeof g[1] === "string" && !r.global ? g[1] : g[0]) : ""; };
        return m;
      };
      dress(__mail); __mail.before.forEach(dress);
    })();
    """)
    if let wrong { return give(wrong) }
    c.evaluateScript(script)
    if let wrong { return give(wrong) }
    let out = c.evaluateScript("""
    (() => {
      if (typeof card !== "function") throw new Error("There's no function named card.");
      const c = card(__mail);
      const t = JSON.stringify(c == null || c === false ? null : c, function (k, v) { return this[k] instanceof Date ? this[k].getTime() : typeof v === "function" ? undefined : v; });
      return t === undefined ? "null" : t;
    })()
    """)?.toString() ?? "null"
    if let wrong { return give(wrong) }
    guard let card = try? JSONSerialization.jsonObject(with: Data(out.utf8), options: .fragmentsAllowed) else { return give(["error": "It didn't give back a card.", "line": 0]) }
    return give(["card": card])
}

/// LettersWeb check <id> done|open: checks one reminder off, or puts it back.
func check(_ id: String, _ done: Bool) -> Int32 {
    guard let store = reminders() else { return 7 }
    guard let r = store.calendarItem(withIdentifier: id) as? EKReminder else { return 11 }
    r.isCompleted = done
    return (try? store.save(r, commit: true)) == nil ? 9 : tell(["id": id])
}

/// LettersWeb remind, with a title, notes and when as JSON on the way in: adds one to Apple's Reminders.
func remind() -> Int32 {
    guard let said = try? JSONSerialization.jsonObject(with: FileHandle.standardInput.readDataToEndOfFile()) as? [String: Any],
          let title = said["title"] as? String, let at = (said["starts"] as? NSNumber)?.doubleValue else { return 2 }
    guard let store = reminders() else { return 7 }
    guard let list = store.defaultCalendarForNewReminders() else { return 10 }
    let r = EKReminder(eventStore: store)
    let when = Date(timeIntervalSince1970: at)
    r.title = title
    r.notes = said["notes"] as? String
    r.calendar = list
    r.dueDateComponents = Calendar.current.dateComponents([.year, .month, .day, .hour, .minute], from: when)
    r.addAlarm(EKAlarm(absoluteDate: when))
    return (try? store.save(r, commit: true)) == nil ? 9 : tell(["id": r.calendarItemIdentifier])
}

/// Whether to use the reader that needs nothing but the processor. The better one can wait
/// forever when the part of macOS that prepares it is stuck.
var quick = false

/// The words in a picture.
func see(_ image: CGImage) -> String {
    guard min(image.width, image.height) >= 120 else { return "" }
    func read(_ level: VNRequestTextRecognitionLevel) -> String {
        let look = VNRecognizeTextRequest()
        look.recognitionLevel = level
        look.usesLanguageCorrection = true
        try? VNImageRequestHandler(cgImage: image).perform([look])
        return (look.results ?? []).compactMap { $0.topCandidates(1).first?.string }.joined(separator: "\n")
    }
    if !quick {
        let done = DispatchSemaphore(value: 0)
        var out = ""
        Thread.detachNewThread {
            out = read(.accurate)
            done.signal()
        }
        // Nothing else can read in here once it's stuck, so this ends, and 3 says to start again with the simpler one.
        if done.wait(timeout: .now() + 15) == .timedOut { _exit(3) }
        return out
    }
    return read(.fast)
}

/// What's in a picture, in a few words, most sure first. Small ones are logos and the like.
func shows(_ image: CGImage) -> [String] {
    guard min(image.width, image.height) >= 300 else { return [] }
    let look = VNClassifyImageRequest()
    let done = DispatchSemaphore(value: 0)
    Thread.detachNewThread {
        try? VNImageRequestHandler(cgImage: image).perform([look])
        done.signal()
    }
    // Its words are worth keeping even if this doesn't answer.
    if done.wait(timeout: .now() + 15) == .timedOut { return [] }
    return (look.results ?? []).filter { $0.hasMinimumPrecision(0.8, forRecall: 0.1) && $0.confidence > 0.2 }.prefix(12).map { $0.identifier.replacingOccurrences(of: "_", with: " ") }
}

/// LettersWeb near: takes a JSON list of words, and prints the ones that mean nearly the same as each.
func near() -> Int32 {
    guard let all = try? JSONDecoder().decode([String].self, from: FileHandle.standardInput.readDataToEndOfFile()), let e = NLEmbedding.wordEmbedding(for: .english) else { return 9 }
    return tell(all.map { w in e.neighbors(for: w, maximumCount: 6).filter { $0.1 < 0.96 }.map { $0.0 } })
}

/// LettersWeb show <file.pdf> <page> <words>: a PDF in a window of its own, at a page, with words marked.
final class Shown: NSObject, NSWindowDelegate {
    let window: NSWindow
    let view = PDFView()
    let url: URL

    init?(_ path: String, _ page: Int, _ words: String) {
        url = URL(fileURLWithPath: path)
        guard let pdf = PDFDocument(url: url) else { return nil }
        let room = NSScreen.main?.visibleFrame ?? NSRect(x: 0, y: 0, width: 1200, height: 900)
        window = NSWindow(contentRect: NSRect(x: 0, y: 0, width: min(900, room.width * 0.8), height: room.height * 0.88), styleMask: [.titled, .closable, .resizable, .miniaturizable], backing: .buffered, defer: false)
        super.init()
        window.title = url.lastPathComponent
        window.delegate = self
        window.isReleasedWhenClosed = false
        view.document = pdf
        view.autoScales = true
        window.contentView = view
        let button = NSButton(title: "Open in Preview", target: self, action: #selector(preview))
        button.bezelStyle = .rounded
        button.controlSize = .small
        button.sizeToFit()
        let side = NSTitlebarAccessoryViewController()
        side.view = button
        side.layoutAttribute = .right
        window.addTitlebarAccessoryViewController(side)
        window.center()
        // All of it together if it's there that way, or else each word.
        var marks = words.isEmpty ? [] : pdf.findString(words, withOptions: .caseInsensitive)
        if marks.isEmpty { marks = words.split(separator: " ").filter { $0.count > 1 }.flatMap { pdf.findString(String($0), withOptions: .caseInsensitive) } }
        marks.forEach { $0.color = NSColor.systemYellow.withAlphaComponent(0.55) }
        view.highlightedSelections = marks
        let there = pdf.page(at: max(0, min(page - 1, pdf.pageCount - 1)))
        DispatchQueue.main.async { [self] in
            if let there { view.go(to: there) }
            if let mark = marks.first(where: { s in s.pages.contains { $0 === there } }) { view.go(to: mark) }
        }
        NSEvent.addLocalMonitorForEvents(matching: .keyDown) { [self] e in
            let key = e.charactersIgnoringModifiers ?? ""
            if e.keyCode == 53 || e.modifierFlags.contains(.command) && (key == "w" || key == "q") { window.close(); return nil }
            if e.modifierFlags.contains(.command) && key == "c" { view.copy(nil); return nil }
            return e
        }
    }

    @objc func preview() { NSWorkspace.shared.open(url); window.close() }
    func windowWillClose(_ n: Notification) { exit(0) }
}

func show(_ path: String, _ page: Int, _ words: String) -> Never {
    let app = NSApplication.shared
    app.setActivationPolicy(.accessory)
    guard let shown = Shown(path, page, words) else { exit(5) }
    shown.window.makeKeyAndOrderFront(nil)
    app.activate(ignoringOtherApps: true)
    withExtendedLifetime(shown) { app.run() }
    exit(0)
}

/// LettersWeb words <file> <out>: the text in a PDF, a document or a picture.
func words(_ from: String, _ to: String) -> Int32 {
    let url = URL(fileURLWithPath: from)
    var out = ""
    switch url.pathExtension.lowercased() {
    case "pdf":
        guard let pdf = PDFDocument(url: url), !pdf.isLocked else { return 5 }
        for i in 0..<min(pdf.pageCount, 200) where out.count < 200_000 { out += (pdf.page(at: i)?.string ?? "").replacingOccurrences(of: "\u{0C}", with: " ") + "\u{0C}" }
        // A scan has pictures of words, and none of its own.
        if out.filter({ !$0.isWhitespace }).count < 40 {
            out = ""
            for i in 0..<min(pdf.pageCount, 8) {
                guard let page = pdf.page(at: i) else { continue }
                let box = page.bounds(for: .mediaBox)
                let k = 2000 / max(box.width, box.height, 1)
                let shot = page.thumbnail(of: NSSize(width: box.width * k, height: box.height * k), for: .mediaBox)
                if let image = shot.cgImage(forProposedRect: nil, context: nil, hints: nil) { out += see(image) }
                out += "\u{0C}"
            }
        }
    case "docx", "doc", "rtf":
        let kinds: [String: NSAttributedString.DocumentType] = ["docx": .officeOpenXML, "doc": .docFormat, "rtf": .rtf]
        guard let kind = kinds[url.pathExtension.lowercased()],
              let text = try? NSAttributedString(url: url, options: [.documentType: kind], documentAttributes: nil) else { return 5 }
        out = text.string
    default:
        let options = [kCGImageSourceCreateThumbnailFromImageAlways: true, kCGImageSourceThumbnailMaxPixelSize: 3000, kCGImageSourceCreateThumbnailWithTransform: true] as CFDictionary
        guard let source = CGImageSourceCreateWithURL(url as CFURL, nil), let image = CGImageSourceCreateThumbnailAtIndex(source, 0, options) else { return 5 }
        out = see(image)
        let things = shows(image)
        if !things.isEmpty { out += "\nShows: " + things.joined(separator: ", ") }
    }
    return (try? String(out.prefix(200_000)).write(toFile: to, atomically: false, encoding: .utf8)) == nil ? 6 : 0
}

/// LettersWeb unlock: has macOS make sure it's the person whose Mac this is.
func unlock() -> Int32 {
    let context = LAContext()
    var why: NSError?
    guard context.canEvaluatePolicy(.deviceOwnerAuthentication, error: &why) else { return 4 }
    let wait = DispatchSemaphore(value: 0)
    var yes = false
    context.evaluatePolicy(.deviceOwnerAuthentication, localizedReason: "open Letters") { done, _ in
        yes = done
        wait.signal()
    }
    wait.wait()
    return yes ? 0 : 7
}

/// LettersWeb translate: takes a JSON list of paragraphs on its input and prints them in the Mac's
/// language, with the one they were in. Only languages already on this Mac are used, so nothing is sent.
/// Ends with 8 when there's nothing to translate, 9 when macOS can't, and 10 when the language isn't here.
func translate() {
    guard let all = try? JSONDecoder().decode([String].self, from: FileHandle.standardInput.readDataToEndOfFile()), !all.isEmpty else { exit(2) }
    let look = NLLanguageRecognizer()
    look.processString(String(all.joined(separator: "\n").prefix(4000)))
    guard let found = look.dominantLanguage, found != .undetermined else { exit(8) }
    let own = Locale.preferredLanguages.first ?? "en"
    let (from, to) = (Locale.Language(identifier: found.rawValue), Locale.Language(identifier: own))
    if from.languageCode == to.languageCode { exit(8) }
    let name = Locale(identifier: own).localizedString(forLanguageCode: found.rawValue) ?? found.rawValue
    func say(_ out: [String]) {
        if let data = try? JSONSerialization.data(withJSONObject: ["from": name, "out": out]) { FileHandle.standardOutput.write(data) }
    }
    guard #available(macOS 26.0, *) else { exit(9) }
    Task.detached {
        switch await LanguageAvailability().status(from: from, to: to) {
        case .installed: break
        case .supported: say([]); exit(10)
        default: exit(9)
        }
        let session = TranslationSession(installedSource: from, target: to)
        do {
            let asked = all.enumerated().map { TranslationSession.Request(sourceText: $0.element, clientIdentifier: String($0.offset)) }
            var out = all
            for answer in try await session.translations(from: asked) {
                if let i = answer.clientIdentifier.flatMap(Int.init), out.indices.contains(i) { out[i] = answer.targetText }
            }
            say(out)
            exit(0)
        } catch { exit(9) }
    }
    dispatchMain()
}

/// The parts of a JSON schema that Letters asks with, as macOS's own model wants them.
@available(macOS 26.0, *)
func shape(_ v: [String: Any], _ name: String) -> DynamicGenerationSchema {
    switch v["type"] as? String {
    case "object":
        let must = Set(v["required"] as? [String] ?? [])
        let all = (v["properties"] as? [String: [String: Any]] ?? [:]).sorted { $0.key < $1.key }
        return DynamicGenerationSchema(name: name, properties: all.map { key, of in
            DynamicGenerationSchema.Property(name: key, description: of["description"] as? String, schema: shape(of, name + "_" + key), isOptional: !must.contains(key))
        })
    case "array": return DynamicGenerationSchema(arrayOf: shape(v["items"] as? [String: Any] ?? ["type": "string"], name + "_item"), maximumElements: v["maxItems"] as? Int)
    case "integer": return DynamicGenerationSchema(type: Int.self)
    case "number": return DynamicGenerationSchema(type: Double.self)
    case "boolean": return DynamicGenerationSchema(type: Bool.self)
    default:
        if let some = v["enum"] as? [String] { return DynamicGenerationSchema(name: name, anyOf: some) }
        return DynamicGenerationSchema(type: String.self)
    }
}

/// LettersWeb think: answers {"words", "shape"} on its input with macOS's own model, as JSON of that
/// shape. Nothing leaves this Mac. With no input it only says whether it can. Ends with 9 when it can't,
/// 8 when there's too much to read, and 7 when it won't.
func think() -> Never {
    guard #available(macOS 26.0, *) else { exit(9) }
    guard case .available = SystemLanguageModel.default.availability else { exit(9) }
    let given = FileHandle.standardInput.readDataToEndOfFile()
    if given.isEmpty { exit(0) }
    guard let v = (try? JSONSerialization.jsonObject(with: given)) as? [String: Any], let words = v["words"] as? String, let form = v["shape"] as? [String: Any] else { exit(2) }
    Task.detached {
        do {
            let schema = try GenerationSchema(root: shape(form, "Answer"), dependencies: [])
            let session = LanguageModelSession(model: SystemLanguageModel(guardrails: .permissiveContentTransformations))
            let said = try await session.respond(to: words, schema: schema, options: GenerationOptions(temperature: 0.2))
            FileHandle.standardOutput.write(Data(said.content.jsonString.utf8))
            exit(0)
        } catch let error as LanguageModelSession.GenerationError {
            if case .exceededContextWindowSize = error { exit(8) }
            exit(7)
        } catch { exit(9) }
    }
    dispatchMain()
}

/// LettersWeb listen <pause>: writes down what's said, on this Mac. Prints everything heard so far as a
/// JSON string on a line, each time it changes. Ends when its input does, or after a pause of that many
/// seconds, if that's above 0. Ends with 7 when it may not listen, and 9 when this Mac can't.
final class Ear {
    let engine = AVAudioEngine()
    var ask: SFSpeechAudioBufferRecognitionRequest?
    var task: SFSpeechRecognitionTask?
    var before = "", now = "", heard = Date()

    func tell() {
        let all = (before + " " + now).trimmingCharacters(in: .whitespaces)
        if let data = try? JSONSerialization.data(withJSONObject: all, options: .fragmentsAllowed) { FileHandle.standardOutput.write(data + Data("\n".utf8)) }
    }

    /// Recognition ends by itself after a while, so what's been said is kept and it's begun again.
    func begin(_ ear: SFSpeechRecognizer) {
        let ask = SFSpeechAudioBufferRecognitionRequest()
        ask.requiresOnDeviceRecognition = true
        ask.shouldReportPartialResults = true
        ask.addsPunctuation = true
        self.ask = ask
        task = ear.recognitionTask(with: ask) { said, error in
            DispatchQueue.main.async {
                guard self.ask === ask else { return }
                if let said {
                    let text = said.bestTranscription.formattedString
                    if text != self.now { (self.now, self.heard) = (text, Date()); self.tell() }
                }
                if error != nil || said?.isFinal == true {
                    self.before = (self.before + " " + self.now).trimmingCharacters(in: .whitespaces)
                    self.now = ""
                    DispatchQueue.main.asyncAfter(deadline: .now() + 0.2) { self.begin(ear) }
                }
            }
        }
    }
}

func listen(_ pause: Double) -> Never {
    let wait = DispatchSemaphore(value: 0)
    var may = false
    SFSpeechRecognizer.requestAuthorization { may = $0 == .authorized; wait.signal() }
    wait.wait()
    guard may else { exit(7) }
    AVCaptureDevice.requestAccess(for: .audio) { may = $0; wait.signal() }
    wait.wait()
    guard may else { exit(7) }
    guard let ear = SFSpeechRecognizer(), ear.supportsOnDeviceRecognition else { exit(9) }
    let me = Ear()
    let input = me.engine.inputNode
    let form = input.outputFormat(forBus: 0)
    guard form.sampleRate > 0 else { exit(9) }
    input.installTap(onBus: 0, bufferSize: 2048, format: form) { buffer, _ in me.ask?.append(buffer) }
    me.begin(ear)
    do { try me.engine.start() } catch { exit(9) }
    me.tell()
    DispatchQueue.global().async {
        _ = FileHandle.standardInput.readDataToEndOfFile()
        // The last word may still be on its way.
        DispatchQueue.main.asyncAfter(deadline: .now() + 0.6) { exit(0) }
    }
    Timer.scheduledTimer(withTimeInterval: 0.2, repeats: true) { _ in
        let quiet = Date().timeIntervalSince(me.heard)
        if pause > 0 && quiet > (me.now.isEmpty && me.before.isEmpty ? 8 : pause) { exit(0) }
        // Nobody leaves a microphone on for this long on purpose.
        if quiet > 120 { exit(0) }
    }
    RunLoop.main.run()
    exit(0)
}

/// LettersWeb code: reads some words and writes the code a camera reads them from, a line for each row, 1 for dark.
func code() -> Int32 {
    let words = FileHandle.standardInput.readDataToEndOfFile()
    guard let f = CIFilter(name: "CIQRCodeGenerator") else { return 3 }
    f.setValue(words, forKey: "inputMessage")
    f.setValue("M", forKey: "inputCorrectionLevel")
    guard let image = f.outputImage else { return 4 }
    let (w, h) = (Int(image.extent.width), Int(image.extent.height))
    var dots = [UInt8](repeating: 255, count: w * h)
    CIContext(options: [.useSoftwareRenderer: true]).render(image, toBitmap: &dots, rowBytes: w, bounds: image.extent, format: .L8, colorSpace: CGColorSpaceCreateDeviceGray())
    for y in 0..<h { print(String((0..<w).map { dots[y * w + $0] < 128 ? "1" : "0" })) }
    return 0
}

let args = CommandLine.arguments
if args.count == 2 && args[1] == "think" { think() }
if args.count == 3 && args[1] == "listen" { listen(Double(args[2]) ?? 0) }
if args.count == 2 && args[1] == "translate" { translate() }
if args.count == 2 && args[1] == "code" { exit(code()) }
if args.count == 2 && args[1] == "near" { exit(near()) }
if args.count == 5 && args[1] == "show" { show(args[2], Int(args[3]) ?? 1, args[4]) }
if args.count == 2 && args[1] == "unlock" { exit(unlock()) }
if args.count == 4 && args[1] == "day" { exit(day(Double(args[2]) ?? 0, Double(args[3]) ?? 0)) }
if args.count == 2 && args[1] == "calendars" { exit(places()) }
if args.count == 2 && args[1] == "contacts" { exit(book()) }
if args.count == 2 && args[1] == "card-file" { exit(cardFile()) }
if args.count == 2 && args[1] == "card-read" { exit(cardRead()) }
if args.count == 2 && args[1] == "card-drop" { exit(cardDrop()) }
if args.count == 2 && args[1] == "card-back" { exit(cardBack()) }
if args.count == 2 && args[1] == "card-merge" { exit(cardMerge()) }
if args.count == 2 && args[1] == "contact" { exit(keep()) }
if args.count == 2 && args[1] == "change" { exit(change()) }
if args.count == 2 && args[1] == "remind" { exit(remind()) }
if args.count == 4 && args[1] == "reminders" { exit(due(Double(args[2]) ?? 0, Double(args[3]) ?? 0)) }
if args.count == 2 && args[1] == "drive" { drive() }
if args.count == 2 && args[1] == "map" { map() }
if args.count == 2 && args[1] == "run" { exit(run()) }
if args.count == 2 && args[1] == "pictures" { exit(pictures()) }
if args.count == 4 && args[1] == "check" { exit(check(args[2], args[3] == "done")) }
if (args.count == 4 || args.count == 5) && args[1] == "words" {
    quick = args.count == 5
    exit(words(args[2], args[3]))
}
if args.count == 5 && args[1] == "icon" { exit(shrink(args[2], args[3], Int(args[4]) ?? 96)) }
if args.count == 4 && args[1] == "faces" { exit(faces(args[2], Int(args[3]) ?? 96)) }
/// LettersWeb pdf <page.html> <out.pdf>: the page on sheets of letter paper.
let paper: String? = args.count == 4 && args[1] == "pdf" ? args[3] : nil
if args.count != 5 && paper == nil { exit(2) }
let html: String = (try? String(contentsOfFile: paper == nil ? args[1] : args[2], encoding: .utf8)) ?? ""
let width: Double = paper == nil ? Double(args[3]) ?? 680 : 680
let scale: Double = paper == nil ? Double(args[4]) ?? 2 : 2
let folder = URL(fileURLWithPath: paper == nil ? args[2] : "/")
let tallest = paper == nil ? 6000.0 : 14000.0
let step = 1500.0

final class Drawer: NSObject, WKNavigationDelegate {
    let web: WKWebView
    let window: NSWindow
    var began = false

    override init() {
        let config = WKWebViewConfiguration()
        config.websiteDataStore = .nonPersistent()
        config.defaultWebpagePreferences.allowsContentJavaScript = false
        config.suppressesIncrementalRendering = true
        let frame = NSRect(x: 0, y: 0, width: width, height: 800)
        web = WKWebView(frame: frame, configuration: config)
        window = NSWindow(contentRect: frame, styleMask: [.borderless], backing: .buffered, defer: false)
        super.init()
        web.appearance = NSAppearance(named: .aqua)
        window.contentView = web
        web.navigationDelegate = self
        web.loadHTMLString(html, baseURL: nil)
    }

    // Only the page itself loads. Nothing in it can go anywhere else.
    func webView(_ w: WKWebView, decidePolicyFor action: WKNavigationAction, decisionHandler: @escaping (WKNavigationActionPolicy) -> Void) {
        decisionHandler(began ? .cancel : .allow)
        began = true
    }

    func webView(_ w: WKWebView, didFinish navigation: WKNavigation!) { Task { @MainActor in await draw() } }
    func webView(_ w: WKWebView, didFail navigation: WKNavigation!, withError error: Error) { exit(3) }
    func webView(_ w: WKWebView, didFailProvisionalNavigation navigation: WKNavigation!, withError error: Error) { exit(3) }

    /// Cuts the page into sheets between lines, never through one.
    @MainActor func sheets(_ out: String, _ height: Double) async {
        let config = WKPDFConfiguration()
        config.rect = CGRect(x: 0, y: 0, width: width, height: height)
        guard let data = try? await web.pdf(configuration: config), let from = CGDataProvider(data: data as CFData),
              let whole = CGPDFDocument(from)?.page(at: 1) else { exit(5) }
        let look = """
        (() => {
          const out = [], walk = document.createTreeWalker(document.body, NodeFilter.SHOW_TEXT);
          let n;
          while ((n = walk.nextNode()) && out.length < 6000) {
            if (!n.data.trim()) continue;
            const r = document.createRange(); r.selectNodeContents(n);
            for (const b of r.getClientRects()) out.push([b.top, b.bottom]);
          }
          for (const i of document.images) { const b = i.getBoundingClientRect(); if (b.height < 400) out.push([b.top, b.bottom]); }
          return out;
        })()
        """
        let lines = ((try? await web.evaluateJavaScript(look)) as? [[Double]] ?? []).filter { $0.count == 2 && $0[1] > $0[0] }
        let sheet = CGRect(x: 0, y: 0, width: 612, height: 792)
        let margin = 36.0
        let k = (612 - margin * 2) / width
        let room = (792 - margin * 2) / k
        var box = sheet
        guard let context = CGContext(URL(fileURLWithPath: out) as CFURL, mediaBox: &box, nil) else { exit(6) }
        var y = 0.0
        while y < height - 1 {
            var end = min(y + room, height)
            if end < height {
                // Back up to where no line is, unless that leaves the sheet half empty.
                var up = end
                while let hit = lines.first(where: { $0[0] < up && $0[1] > up }), hit[0] > y + room / 2 { up = hit[0] - 0.5 }
                if !lines.contains(where: { $0[0] < up && $0[1] > up }) { end = up }
            }
            context.beginPDFPage(nil)
            context.saveGState()
            context.clip(to: CGRect(x: margin, y: 792 - margin - (end - y) * k, width: 612 - margin * 2, height: (end - y) * k))
            context.translateBy(x: margin, y: 792 - margin - (height - y) * k)
            context.scaleBy(x: k, y: k)
            context.drawPDFPage(whole)
            context.restoreGState()
            context.endPDFPage()
            y = end
        }
        context.closePDF()
        exit(0)
    }

    @MainActor func draw() async {
        let measure = "Math.max(document.body.scrollHeight, document.documentElement.getBoundingClientRect().height)"
        guard let full = try? await web.evaluateJavaScript(measure) as? Double else { exit(4) }
        let height = min(max(full.rounded(.up), 20), tallest)
        web.setFrameSize(NSSize(width: width, height: height))
        window.setContentSize(NSSize(width: width, height: height))
        try? await Task.sleep(nanoseconds: 150_000_000)
        if let out = paper { await sheets(out, height) }
        let find = """
        Array.from(document.querySelectorAll('a[href]')).slice(0, 400).flatMap(a =>
          Array.from(a.querySelectorAll('img').length ? [a, ...a.querySelectorAll('img')] : [a]).flatMap(e => Array.from(e.getClientRects()))
            .filter(r => r.width > 3 && r.height > 3).map(r => ({x: r.x, y: r.y, w: r.width, h: r.height, url: a.href})))
        """
        let links = (try? await web.evaluateJavaScript(find)) as? [[String: Any]] ?? []
        // The words and where they are, so they can be selected on the picture.
        let read = """
        (() => {
          const out = [], walk = document.createTreeWalker(document.body, NodeFilter.SHOW_TEXT | NodeFilter.SHOW_ELEMENT);
          let p = 0, last = null, space = true, n;
          while ((n = walk.nextNode()) && out.length < 8000) {
            if (n.nodeType === 1) { if (n.tagName === 'BR') { p++; space = true; } continue; }
            let b = n.parentElement;
            while (b && b !== document.body && /^(inline|contents)/.test(getComputedStyle(b).display)) b = b.parentElement;
            if (b !== last) { p++; last = b; space = true; }
            for (const m of n.data.matchAll(/\\S+/g)) {
              const r = document.createRange();
              r.setStart(n, m.index); r.setEnd(n, m.index + m[0].length);
              const box = Array.from(r.getClientRects()).find(q => q.width > 1 && q.height > 4);
              if (!box) continue;
              out.push([box.x, box.y, box.width, box.height, m[0], p, m.index === 0 && !space]);
              space = false;
            }
            if (/\\s$/.test(n.data)) space = true;
          }
          return out;
        })()
        """
        let words = (try? await web.evaluateJavaScript(read)) as? [[Any]] ?? []
        var tiles: [[String: Any]] = []
        var y = 0.0
        while y < height {
            let h = min(step, height - y)
            let config = WKSnapshotConfiguration()
            config.rect = NSRect(x: 0, y: y, width: width, height: h)
            config.snapshotWidth = NSNumber(value: width)
            guard let shot = try? await web.takeSnapshot(configuration: config) else { exit(5) }
            let (pw, ph) = (Int(width * scale), Int((h * scale).rounded()))
            var bytes = [UInt8](repeating: 255, count: pw * ph * 4)
            let drawn = bytes.withUnsafeMutableBytes { b -> Bool in
                guard let c = CGContext(data: b.baseAddress, width: pw, height: ph, bitsPerComponent: 8, bytesPerRow: pw * 4,
                                        space: CGColorSpace(name: CGColorSpace.sRGB)!, bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue)
                else { return false }
                NSGraphicsContext.saveGraphicsState()
                NSGraphicsContext.current = NSGraphicsContext(cgContext: c, flipped: false)
                shot.draw(in: NSRect(x: 0, y: 0, width: pw, height: ph))
                NSGraphicsContext.restoreGraphicsState()
                return true
            }
            let name = "tile\(tiles.count).rgba"
            guard drawn, (try? Data(bytes).write(to: folder.appendingPathComponent(name))) != nil else { exit(6) }
            tiles.append(["file": name, "width": pw, "height": ph])
            y += h
        }
        let said: [String: Any] = ["height": height, "cut": full > tallest, "tiles": tiles, "links": links, "words": words]
        FileHandle.standardOutput.write(try! JSONSerialization.data(withJSONObject: said))
        exit(0)
    }
}

let app = NSApplication.shared
app.setActivationPolicy(.prohibited)
let drawer = Drawer()
DispatchQueue.main.asyncAfter(deadline: .now() + 25) { exit(7) }
app.run()
