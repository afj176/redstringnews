# Red String News

An investigative newsroom that runs on your own computer. It watches the wire, follows leads into public records, finds what connects the people, companies and money, and drafts stories where every claim cites its source. The language models run locally.

There are three native apps, which must look and behave the same:

| Platform | Folder | Built with |
|---|---|---|
| Windows | [`windows/`](windows/README.md) | C# (.NET 10), WinUI 3 |
| macOS | [`macos/`](macos/README.md) | Swift, SwiftUI |
| Linux | [`linux/`](linux/README.md) | Rust, GTK 4 |

What they share (design tokens, interface text, model prompts, the database schema, fixtures and the exact behaviour spec) lives in [`shared/`](shared/README.md). Every pull request runs the same 52 checks on all three systems and fails if their results differ.

- The website (redstringnews.com) lives in `sites/`.
- Releases and the website setup are described in [RELEASING.md](RELEASING.md).
