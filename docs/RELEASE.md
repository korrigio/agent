# Release a version

Only when Felix has said that a version is to be published.

1. Set the same new version in `package.json`, `src-tauri/Cargo.toml` and `src-tauri/Cargo.lock`, and write its section `## <version>` in `CHANGELOG.md`: in
   German, for teachers, plain Markdown, the most important points first: installed apps show it before an update and korrigio.de/agent shows it, there with
   the first three points open. Push it as usual and wait until `Checks` is green on this commit.
2. After a change of the workflow, the signing, the entitlements or what the app contains, rehearse: `gh workflow run release.yml`, or push the commit to
   the branch `rehearsal`. That builds, signs and checks on all systems and publishes nothing.
3. Tag exactly this commit with `v<version>` and push the tag. `.github/workflows/release.yml` makes a draft, builds and signs on Windows, macOS and Linux, starts
   each signed app once and publishes the draft when all three are finished. If one fails, the draft stays hidden: delete it before the next try.
4. Afterwards look at the files of the release and at `latest.json`, which installed apps read.
5. Not every version has to be in WinGet, because the app updates itself. To send one there as `Korrigio.Agent`, make a pull request to
   `microsoft/winget-pkgs` with the address and the SHA-256 of `_x64-setup.exe`. Its manifest sets `RequireExplicitUpgrade`, because a silent
   installation closes an app that is open.

Never delete a published release: GitHub counts the downloads per file, and Korrigio's admin dashboard adds up those of the installers
(`_x64-setup.exe`, `_aarch64.dmg`, `_amd64.deb`) over all releases. Installed apps update from other files, on Windows and Linux from a copy with
`.update` in its name, so that an update does not count as a new download.

## Signing

The secrets are in the settings of the repository. Their originals are on Felix's computer, outside every repository.

| What | With | Valid until |
| --- | --- | --- |
| Windows | Certum "Open Source Code Signing in the Cloud", the same as ChessRiddle Studio. Certum allows it only for software that is not sold. | 2027-11-18 |
| macOS | Felix's Developer ID, notarized by Apple, the same as ChessRiddle Studio | 2027-12-16 |
| Updates | a key of this app only. If it is lost, installed apps can never be updated again. | no end |

Windows can still warn of a file that few people have downloaded, although it is signed. This stops with the number of downloads.
