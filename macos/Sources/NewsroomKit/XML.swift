// A small XML tree, loaded the way `XDocument.Load` loads one: namespaces resolved, text
// that is only whitespace dropped unless `xml:space="preserve"` is in force, CDATA kept.
import Foundation
#if canImport(FoundationXML)
import FoundationXML
#endif

public final class XElement: @unchecked Sendable {
    public let namespace: String
    public let localName: String
    public let attributes: [String: String]
    public private(set) var children: [XElement] = []
    /// Text pieces and child elements in document order (`nil` marks a child element).
    private(set) var content: [String?] = []
    weak var parent: XElement?

    init(namespace: String, localName: String, attributes: [String: String]) {
        self.namespace = namespace
        self.localName = localName
        self.attributes = attributes
    }

    func add(_ child: XElement) {
        child.parent = self
        children.append(child)
        content.append(nil)
    }

    func addText(_ text: String) { content.append(text) }

    /// `XElement.Value`: all descendant text, concatenated.
    public var value: String {
        var out = ""
        var childIndex = 0
        for piece in content {
            if let text = piece {
                out += text
            } else {
                out += children[childIndex].value
                childIndex += 1
            }
        }
        return out
    }

    /// Every descendant element, in document order (`Descendants()`).
    public var descendants: [XElement] {
        var out: [XElement] = []
        func walk(_ n: XElement) {
            for c in n.children {
                out.append(c)
                walk(c)
            }
        }
        walk(self)
        return out
    }

    public func descendants(_ localName: String, _ namespace: String) -> [XElement] {
        descendants.filter { $0.localName == localName && $0.namespace == namespace }
    }

    public func elements(_ localName: String, _ namespace: String) -> [XElement] {
        children.filter { $0.localName == localName && $0.namespace == namespace }
    }

    public func element(_ localName: String, _ namespace: String) -> XElement? {
        children.first { $0.localName == localName && $0.namespace == namespace }
    }

    /// An attribute without a namespace prefix.
    public func attribute(_ name: String) -> String? { attributes[name] }
}

public enum XML {
    /// Parses a document and returns its root element. Throws `invalidData` when it is not
    /// well-formed XML.
    public static func load(_ data: [UInt8]) throws -> XElement {
        let builder = Builder()
        let parser = XMLParser(data: Data(data))
        parser.shouldProcessNamespaces = true
        parser.shouldReportNamespacePrefixes = false
        parser.shouldResolveExternalEntities = false
        parser.delegate = builder
        if !parser.parse() || builder.root == nil {
            let message = parser.parserError.map { "\($0.localizedDescription)" } ?? "The XML is not valid."
            throw NewsroomError.invalidData(builder.root == nil && parser.parserError == nil ? "Root element is missing." : message)
        }
        return builder.root!
    }

    final class Builder: NSObject, XMLParserDelegate {
        var root: XElement?
        var stack: [XElement] = []
        var preserve: [Bool] = []
        var pending = ""
        var pendingSignificant = false

        func flush() {
            guard let top = stack.last else {
                pending = ""
                pendingSignificant = false
                return
            }
            if !pending.isEmpty {
                let whitespaceOnly = pending.unicodeScalars.allSatisfy { $0 == " " || $0 == "\t" || $0 == "\n" || $0 == "\r" }
                if !whitespaceOnly || pendingSignificant || (preserve.last ?? false) {
                    top.addText(pending)
                }
            }
            pending = ""
            pendingSignificant = false
        }

        func parser(_ parser: XMLParser, didStartElement elementName: String, namespaceURI: String?, qualifiedName qName: String?, attributes attributeDict: [String: String] = [:]) {
            flush()
            let node = XElement(namespace: namespaceURI ?? "", localName: elementName, attributes: attributeDict)
            if let top = stack.last { top.add(node) } else if root == nil { root = node }
            var keep = preserve.last ?? false
            if let space = attributeDict["xml:space"] ?? attributeDict["space"] {
                keep = space == "preserve"
            }
            stack.append(node)
            preserve.append(keep)
        }

        func parser(_ parser: XMLParser, didEndElement elementName: String, namespaceURI: String?, qualifiedName qName: String?) {
            flush()
            stack.removeLast()
            preserve.removeLast()
        }

        func parser(_ parser: XMLParser, foundCharacters string: String) {
            pending += string
        }

        func parser(_ parser: XMLParser, foundCDATA CDATABlock: Data) {
            pending += String(decoding: CDATABlock, as: UTF8.self)
            pendingSignificant = true
        }
    }
}
