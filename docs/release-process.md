# Sonoxide — Release Process

**Status:** Release automation implemented, first release blocked on POC validation · 2026-12-28

## 1. Decision

Use release-please to version from Conventional Commits, and ship through the existing [homebrew-tap](https://github.com/will-wright-eng/homebrew-tap) as a source-built formula. This combines the release automation in `hc` with the formula pattern in `loch` and `disktree`.

| Concern | Choice | Reason |
|---|---|---|
| Versioning | SemVer, one version for all three crates | `workspace.package.version` is already shared |
| Release trigger | Merge the release-please PR | The version and changelog are reviewed before the tag exists |
| Tag | `vX.Y.Z` | Matches the tap's archive URLs and `:github_latest` livecheck |
| Artifacts | GitHub source archive only | Homebrew builds locally, so notarization is not needed |
| Homebrew | One formula with the CLI and `Sonoxide.app` | Same pattern as `disktree` |

The CLI is the formula's primary output and the app is an optional extra. Homebrew's policy does not accept formulae whose main output is an `.app`. The target is the personal tap, not `homebrew/core`.

Not in scope: crates.io, prebuilt binaries, bottles, and a notarized cask. A cask becomes worthwhile when people without Homebrew or a compiler need the app. It requires a paid Apple Developer ID.

## 2. Flow

```mermaid
flowchart LR
  PR[Merge PR to main] --> RP[release-please updates release PR]
  RP --> CI[CI on release PR]
  CI --> M[Merge release PR]
  M --> T[Tag and GitHub release]
  T --> L[Tap livecheck opens bump PR]
  L --> A[Tap audit builds and tests]
  A --> B[brew upgrade sonoxide]
```

## 3. Version rules

| Commit | Before 1.0 | From 1.0 |
|---|---|---|
| `fix:` | patch | patch |
| `feat:` | minor | minor |
| `feat!:` or `BREAKING CHANGE:` | minor | major |
| `docs:`, `ci:`, `build:`, `chore:`, `test:`, `refactor:` | no release | no release |

The compatibility surface is the CLI commands and flags, and the JSON schema. A change that requires a new `schema_version` is breaking. The Rust API of `sonoxide-core` is internal while `publish = false`.

The `commit-msg` hook checks commits made locally. Squash merges of multi-commit PRs use the PR title, which the hook does not see, so write PR titles in the same format.

## 4. release-please configuration

Do not use `release-type: rust`. Its updater rejects a root `Cargo.toml` without a `[package]` table, which is how this workspace is laid out. Use `simple` and name the version fields:

```json
{
  "$schema": "https://raw.githubusercontent.com/googleapis/release-please/main/schemas/config.json",
  "packages": {
    ".": {
      "release-type": "simple",
      "package-name": "sonoxide",
      "initial-version": "0.1.0",
      "include-component-in-tag": false,
      "bump-minor-pre-major": true,
      "extra-files": [
        { "type": "toml", "path": "Cargo.toml", "jsonpath": "$.workspace.package.version" },
        { "type": "toml", "path": "Cargo.lock", "jsonpath": "$.package[?(!@.source)].version" }
      ]
    }
  }
}
```

`initial-version` applies only while `.release-please-manifest.json` is empty, so the first release is 0.1.0 whatever commits precede it. release-please maintains the manifest from then on.

The config was run through release-please 17.13.1 with GitHub stubbed. The first release proposes 0.1.0. A later bump changes the workspace version and the three `sonoxide-*` lock entries in the Cargo files, and nothing else there.

`simple` also maintains `version.txt` if that file exists. Do not add one.

## 5. Changes required

1. **License.** Done: `LICENSE` and the Cargo manifests declare GPL-3.0-or-later.
2. **Bundle version.** Done: `make app` writes `CFBundleShortVersionString` and `CFBundleVersion` from the workspace version before signing. The values in `Info.plist` are placeholders.
3. **Locked bundle build.** Done: `make app` builds with `--locked`. The formula runs this target without network access, so it must not download anything.
4. **Release workflow.** Done: `release.yml` maintains the release PR and creates the tag and GitHub release when it merges.
5. **CI on the release PR.** Done: GitHub does not start `pull_request` workflows for PRs opened with `GITHUB_TOKEN`, so `release.yml` dispatches `ci.yml` on the release branch. This avoids a personal token.
6. **Repository settings.** Pending:
   - Allow Actions to create PRs before `release.yml` reaches `main`. Otherwise its first run fails.
   - Require the `hooks` and `check` jobs in the `main` ruleset.
   - Enable immutable releases and add a tag ruleset that blocks updating or deleting `v*`, because the formula pins the checksum of the tag's archive. Fix a bad release with a new patch version, never by moving its tag.
7. **First release.** Pending: leave the `0.1.0` release PR open until the POC validation passes, then merge it.
8. **Formula.** Pending: add `Formula/sonoxide.rb` to the tap after `v0.1.0` exists, because it needs the archive checksum.

To allow Actions to create PRs while keeping the default token read-only:

```sh
gh api -X PUT repos/will-wright-eng/sonoxide/actions/permissions/workflow \
  -f default_workflow_permissions=read \
  -F can_approve_pull_request_reviews=true
```

## 6. Formula draft

```ruby
class Sonoxide < Formula
  desc "Inspect audio devices, defaults and per-process activity"
  homepage "https://github.com/will-wright-eng/sonoxide"
  url "https://github.com/will-wright-eng/sonoxide/archive/refs/tags/v0.1.0.tar.gz"
  sha256 "<archive checksum>"
  license "GPL-3.0-or-later"
  head "https://github.com/will-wright-eng/sonoxide.git", branch: "main"

  livecheck do
    url :stable
    strategy :github_latest
  end

  depends_on "rust" => :build
  depends_on macos: :sonoma

  deny_network_access!

  def fetch
    system "cargo", "fetch", *std_cargo_fetch_args
  end

  def install
    ENV["CARGO_NET_OFFLINE"] = "true"
    system "cargo", "install", *std_cargo_args(path: "crates/cli")
    system "make", "app"
    prefix.install "target/Sonoxide.app"
  end

  def caveats
    <<~EOS
      To open Sonoxide.app from Finder, link it into ~/Applications:
        mkdir -p ~/Applications
        ln -sfn #{opt_prefix}/Sonoxide.app ~/Applications/Sonoxide.app
      The app is ad-hoc signed, so macOS may ask for Bluetooth access
      again after an upgrade.
    EOS
  end

  test do
    assert_match version.to_s, shell_output("#{bin}/sonoxide --version")
    assert_equal 1, JSON.parse(shell_output("#{bin}/sonoxide devices --json"))["schema_version"]
    assert_match version.to_s, (prefix/"Sonoxide.app/Contents/Info.plist").read
    system "codesign", "--verify", "--strict", prefix/"Sonoxide.app"
  end
end
```

How this follows Homebrew's conventions:

- **Network:** `fetch` downloads the locked crates, and `deny_network_access!` blocks the network for the build and test. `std_cargo_args` adds `--offline` by itself, but `make app` needs `CARGO_NET_OFFLINE`.
- **Test:** Homebrew considers a `--version` check alone a bad test, so the test also reads audio devices as JSON. It checks only the schema version, because CI machines and sandboxes may have no devices. Update the assertion when `schema_version` changes.
- **Bundle:** the test fails if the bundle version drifts from the tag, or if installation breaks the signature.
- **Caveats:** `ln -sfn` replaces an existing link. With plain `-sf`, running the command again would create a link inside the signed bundle.
- **macOS version:** `:sonoma` admits macOS 14.0 and 14.1, while the app requires 14.2. Homebrew supports only macOS 15 and later, so Sonoma installs are best effort.

The draft passes `brew style`. It has not been audited, installed or tested under Homebrew, which needs a published tag. The equivalent Cargo and `make app` commands succeed locally with network access blocked.

Before opening the formula PR, run these from a tap checkout with the formula in place:

```sh
brew style will-wright-eng/tap/sonoxide
brew audit --strict --new --online will-wright-eng/tap/sonoxide
brew install --build-from-source will-wright-eng/tap/sonoxide
brew test will-wright-eng/tap/sonoxide
```

The tap's CI runs `brew audit --strict` without `--new`, so the new-formula checks only happen here. Homebrew's notability check applies only to `homebrew/core`.

## 7. Tap updates

The tap's livecheck runs on the 1st of each month. For an immediate update after a release:

```sh
gh workflow run livecheck.yml -R will-wright-eng/homebrew-tap
```

Start with this manual step. Triggering it from `release.yml` needs a token with access to the tap, which is not justified until releases are frequent. The tap already allows Actions to create PRs.

## 8. Resolved decisions

- **License:** GPL-3.0-or-later, matching `loch`.
- **Timing:** the first release waits for the POC validation in the [technical design](specification.md), because the macOS 14.2 baseline is still untested. The automation is in place before then because nothing is released until the release PR is merged.

## References

- [Sonoxide technical design](specification.md)
- [Semantic Versioning 2.0.0](https://semver.org/spec/v2.0.0.html)
- [Conventional Commits 1.0.0](https://www.conventionalcommits.org/en/v1.0.0/)
- [release-please: customizing releases](https://github.com/googleapis/release-please/blob/main/docs/customizing.md)
- [release-please: Rust manifest updater](https://github.com/googleapis/release-please/blob/main/src/updaters/rust/cargo-toml.ts)
- [GitHub: triggering a workflow from a workflow](https://docs.github.com/en/actions/how-tos/write-workflows/choose-when-workflows-run/trigger-a-workflow)
- [Homebrew Formula Cookbook](https://docs.brew.sh/Formula-Cookbook)
- [Homebrew: Rust formulae](https://docs.brew.sh/Language-Specific-Formulae#rust)
- [Homebrew: Acceptable Formulae](https://docs.brew.sh/Acceptable-Formulae)
- [Homebrew: Support Tiers](https://docs.brew.sh/Support-Tiers)
- [GitHub: immutable releases](https://docs.github.com/en/code-security/supply-chain-security/understanding-your-software-supply-chain/immutable-releases)
- [Tap formula design](https://github.com/will-wright-eng/homebrew-tap/blob/main/docs/design-doc.md)
