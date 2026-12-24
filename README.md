# One Way Mirror

Makes one folder an exact copy of another. One direction only: the source is never modified, the target ends up 1:1.

A desktop app for Windows in English and Czech, with a light and a dark theme. It also builds on Linux; macOS is untested beyond the core.

**Status:** first version. Try it on unimportant data before you trust it with a real backup.

**Download:** open the latest successful run under [Actions](../../actions/workflows/ci.yml) (GitHub sign-in required) and take `one-way-mirror-windows`. It is a single `.exe` without an installer. It is not signed, so Windows may warn about an unknown publisher.

## How it works

1. **Compare** – by size and time, or by full content.
2. **Preview** – everything that will be copied, overwritten or deleted. Nothing is written yet.
3. **Synchronize** – copy, then delete what the source does not have.
4. **Verify** – optionally read files back from the disk and compare checksums.
5. **Final check** – compare both folders once more and report any remaining difference.

Each profile holds one source, one target and its own settings. The number of files copied at once depends on the disks: one for hard drives and USB sticks, several for SSDs.

## Safety

Deleting is permanent; there is no recycle bin and no old versions. Therefore:

- An empty or unavailable source stops the run before anything is deleted.
- Deleting a large part of the target, or anything on a profile's first run, needs explicit consent.
- A profile is tied to a specific disk, not just a drive letter.
- Every file is copied under a temporary name and renamed only when complete and verified.
- Right before each deletion the program checks again that the item is missing from the source and unchanged since the preview.
- If a source folder cannot be read, its copy in the target is left alone.

## How file integrity is tested

`core/tests/integrity.rs` tries to damage files and runs on Windows, Linux and macOS with every change:

- the program is killed in the middle of copying, or stopped at various moments
- the disk fills up during the run, or silently flips a bit while writing
- another program keeps changing the file being copied
- hundreds of random changes, compared byte by byte by code independent of the program
- sizes around block boundaries and over 4 GB

After each of these, the target must hold a complete old or a complete new version of every file, and the source must be untouched. Power loss cannot be tested this way: data is written out to the disk before a file gets its final name, but the rest is up to the disk.

## Not copied

Symbolic links and junctions, NTFS permissions and alternate data streams. Skipped links are listed after the run.

## Development

| Folder | Content |
|---|---|
| `core/` | Synchronization logic without any UI. Returns codes instead of sentences. |
| `app/` | Tauri shell connecting the core and the UI. |
| `ui/` | HTML, CSS and JavaScript without a build step. All texts are in `i18n.js`. |
| `e2e/` | Drives the real application window. |

Tests of the core:

    cargo test

The application (Linux needs `libwebkit2gtk-4.1-dev`):

    cargo run -p one-way-mirror
    cargo build --release -p one-way-mirror --features custom-protocol

End-to-end test, with `tauri-driver` and `WebKitWebDriver` (Linux) or `msedgedriver` (Windows) installed:

    node e2e/run.mjs target/debug/one-way-mirror
