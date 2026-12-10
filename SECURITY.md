# Security policy

## Supported versions

Security fixes go into the latest release only, before and after 1.0:
update to it before reporting, if you can.

| Version | Supported |
|---|---|
| The latest release | Yes |
| Older releases | No |

## Reporting a vulnerability

Please report security problems privately, not in a public issue, through
GitHub's private vulnerability reporting: on the repository's
[Security advisories](https://github.com/asingingbird/picos/security/advisories)
page, choose **Report a vulnerability**. Only the maintainers see the
report, and you can discuss and follow the fix in the advisory with them.

If that button is missing, open an issue that asks for a security contact,
without any details of the problem, and the maintainer will arrange a
private channel with you.

Please include:

- the picos version, the operating system and its version, and how picos
  was installed (installer, package, or a build from source);
- what an attacker can do, and what they need: a file the user opens, a
  link, local access;
- the steps or a proof of concept, with the file that triggers it if there
  is one (attach it to the advisory, not to a public issue);
- whether the problem is already public anywhere.

When a fix is released, the maintainer publishes the advisory. GitHub
credits the reporter on it; say so if you would rather not be named.

## What counts

The parts of picos that guard against an attacker
([DESIGN.md §8.2](docs/DESIGN.md#82-security)):

- **Image files.** Every file picos opens is untrusted. A file that makes
  picos run code, read or write files it should not, or exhaust memory or
  hang despite the decoders' size limits is a security problem. That
  includes picos's own decoders and parsers in `picos-core`, and the
  operating system's HEIF decoders (Windows Imaging Component, ImageIO,
  libheif) that `picos-oscodec` calls; a flaw inside an OS decoder itself
  belongs to its vendor, but tell us too if picos could guard against it.
- **The `picos://` protocol.** It serves only images the user opened and
  the thumbnails of their folder. A request that reaches any other file
  is a vulnerability.
- **Capabilities and the webview.** Each window may use only the commands
  its Tauri capabilities grant; capture overlays and pin windows cannot
  touch the file system. Getting past a capability, the Content Security
  Policy, or the list of addresses picos may open (a scanned QR code opens
  only `http` and `https` addresses) counts.
- **Downloads.** AI models and ONNX Runtime are checked against SHA-256
  hashes built into picos (DESIGN.md §8.2). A download that gets past that
  check counts. picos only checks for updates today; once it installs them,
  an update will have to carry the signature of picos's update key
  (§10.4).
- **Privacy.** picos makes no network request except the update check and
  the model downloads the user confirms (DESIGN.md §8.3). Any other request,
  or one that sends data the user did not choose to send, is worth a
  private report too.

A crash on a damaged file that shows an error message, or a bug that only
the user's own actions can trigger against themselves, is a normal bug:
please open an issue for it.

Vulnerabilities in picos's Rust dependencies are tracked through the
RustSec advisory database, which CI checks on every pull request
([deny.toml](deny.toml)). If one affects picos in a way that check misses,
report it here.
