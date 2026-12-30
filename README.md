# One Way Mirror

Makes one folder an exact copy of another. One direction only: the source is never modified, the target ends up 1:1.

A desktop app for Windows in English and Czech, with a light and a dark theme. It also builds on Linux; macOS is untested beyond the core.

**Status:** young software. Try it on unimportant data before you trust it with a real backup.

**Download:** take `one-way-mirror.exe` from the [latest release](../../releases/latest). It is a single file without an installer for Windows 10 and 11. It is not signed, so Windows may warn about an unknown publisher.

## How it works

1. **Compare** – by size and time, or by full content. Times up to 2 seconds apart count as the same, because FAT disks and some cloud services round them.
2. **Preview** – everything that will be copied, moved, overwritten or deleted. Nothing is written yet.
3. **Synchronize** – move renamed files, copy, then delete what the source does not have.
4. **Verify** – optionally read files back from the disk and compare checksums.
5. **Final check** – compare both folders once more and report any remaining difference.

Each profile holds one source, one target and its own settings. The number of files copied at once depends on the disks: one for hard drives and USB sticks, several for SSDs.

Files and folders that were renamed or moved in the source are moved in the target as well instead of being copied again. This works from the first run: a file with the same name, size and time counts as the same file; under another name its content is compared first.

**Overview** shows for each profile whether its disks are connected, how old the last synchronization is and when all content was last checked. **History** lists what each run copied, moved, overwrote and deleted; the list can be saved as CSV. The last 200 runs are kept.

**While it works** the computer does not fall asleep or hibernate on its own. No program can prevent sleep when you choose it, close the lid or run out of battery, so keep a laptop open and plugged in. **When it is done** a notification appears, and the program can disconnect an external disk or shut the computer down after a one-minute countdown.

## Safety

Deleting is permanent; there is no recycle bin and no old versions. Therefore:

- An empty or unavailable source stops the run before anything is deleted.
- Deleting a large part of the target, or anything on a profile's first run, needs explicit consent.
- So does overwriting a large part of it, in case a virus or a program has damaged the source.
- The program remembers the checksum of every file it has read. When content differs although size and time do not, it knows which side went bad: a damaged copy is repaired, a damaged source never replaces a good copy unless you say so.
- A profile is tied to a specific disk, not just a drive letter.
- Every file is copied under a temporary name and renamed only when complete and verified.
- Right before each move or deletion the program checks again that nothing has changed since the preview, and before a deletion that the item is still missing from the source.
- If a source folder cannot be read, its copy in the target is left alone.

## How file integrity is tested

`core/tests/integrity.rs` tries to damage files and runs on Windows, Linux and macOS with every change:

- the program is killed in the middle of copying, or stopped at various moments
- the disk fills up during the run, or silently flips a bit while writing
- another program keeps changing the file being copied
- hundreds of random changes, compared byte by byte by code independent of the program
- the source or the copy goes bad without its size and time changing
- files wander between folders, many of them with the same size, time or content
- sizes around block boundaries and over 4 GB

After each of these, the target must hold a complete old or a complete new version of every file, and the source must be untouched. Power loss cannot be tested this way: data is written out to the disk before a file gets its final name, but the rest is up to the disk.

## Not copied

Symbolic links and junctions, NTFS permissions and alternate data streams. Skipped links are listed after the run.

## Where the program keeps its data

Profiles, checksums and history are in `%APPDATA%\io.github.ma1984.onewaymirror` on Windows and `~/.config/io.github.ma1984.onewaymirror` on Linux. Deleting a profile deletes its checksums and history. For notifications, Windows also needs the name of the program under `HKEY_CURRENT_USER\Software\Classes\AppUserModelId`.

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

End-to-end test (Linux needs `tauri-driver` and `WebKitWebDriver`):

    node e2e/run.mjs target/debug/one-way-mirror
