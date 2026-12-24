# One Way Mirror

Makes one folder an exact copy of another. One direction only: the source is never modified, the target ends up 1:1.

**Status:** early development. The synchronization core works and is tested; the desktop app (Tauri, English and Czech) comes next. There is nothing to download yet.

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

## Not copied

Symbolic links and junctions, NTFS permissions and alternate data streams. Skipped links are listed after the run.

## Development

    cargo test

`core/` contains the synchronization logic without any UI. It returns codes instead of sentences, so all texts live in the app's translations.
