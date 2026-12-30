// All user-facing texts. Plural texts are objects keyed by Intl.PluralRules categories.
const en = {
  now: "just now", newProfile: "New profile", unnamed: "Untitled", never: "Never synchronized",
  lastOk: "Synchronized {when}", lastIssues: "With exceptions, {when}", lastIncomplete: "Unfinished, {when}",
  themeLight: "Light", themeDark: "Dark",
  welcomeTitle: "One folder, one exact copy",
  welcomeText: "Pick a source and a target. You will see every change before it happens, and the source is never modified.",
  overview: "Overview", connected: "Connected", checked: "All content checked {when}", neverChecked: "Content never fully checked",
  history: "History", noRuns: "No run yet.", noChanges: "no changes", allRuns: "All runs", saveList: "Save list", searchRun: "Search in this run", problem: "Problem",
  run_ok: "Exact copy", run_issues: "With exceptions", run_incomplete: "Unfinished", run_interrupted: "Interrupted",
  col_what: "What happened", col_path: "File", col_from: "From", col_bytes: "Size in bytes",
  awake: "The computer will not fall asleep until this is done.", notAwake: "The computer could fall asleep; the system did not allow this program to prevent it.",
  after: "When it is done", after_nothing: "Do nothing", after_eject: "Disconnect the disk", after_shutdown: "Shut down the computer",
  comparedText: "The comparison is finished.", ejected: "The disk is disconnected", ejectedText: "The disk is disconnected, you can unplug it.",
  shutdownTitle: "The computer is about to shut down", shutdownText: { one: "In {n} second. The synchronization has ended.", other: "In {n} seconds. The synchronization has ended." }, shutdownNow: "Shut down now",
  suspects: { one: "{n} file has different content, although its size and time did not change.", other: "{n} files have different content, although their size and time did not change." },
  suspectsText: "The source may be damaged. The copies in the target will stay as they are. Open both versions and compare them.",
  trustSource: "The source is right, overwrite these copies too",
  overwriteMany: "This overwrites a large part of the target. Check that the source has not been damaged, for example by a virus.",
  consentOverwrite: { one: "I understand that {n} file in the target will be overwritten ({size}).", other: "I understand that {n} files in the target will be overwritten ({size})." },
  source: "Source", target: "Target", choose: "Choose folder", change: "Change", chooseSource: "Choose the source folder", chooseTarget: "Choose the target folder",
  notChosen: "No folder chosen", profileName: "Profile name",
  media_ssd: "SSD", media_hdd: "Hard drive", media_flash: "USB stick or card", media_network: "Network", media_unknown: "Disk",
  freeOf: "{free} free of {total}",
  state_missing_source: "This folder does not exist.", state_missing_target: "This folder does not exist yet. It will be created.",
  state_moved: "The disk is now connected here.", state_wrongDisk: "This is not the disk this profile was made for.",
  state_notConnected: "The disk is not connected.", useThisDisk: "Use this disk",
  compareBy: "Compare by", cmp_sizeTime: "Size and time", cmp_content: "Content",
  cmp_sizeTime_hint: "Fast. Fits almost every case.", cmp_content_hint: "Reads every file on both sides. Thorough, but slow.",
  verify: "Verify", ver_none: "Off", ver_copied: "Copied files", ver_all: "Everything",
  ver_none_hint: "Copies are not read back.", ver_copied_hint: "Each copied file is read back from the disk and its checksum compared.",
  ver_all_hint: "Also compares the content of files that did not change. Reads the entire target.",
  skip: "Leave out", skipSystem: "System and helper files", skipHint: "For example {list}",
  ownRules: "Own rules, one per line", rulesHint: "*.tmp matches a name anywhere, cache/ a folder, work/old a path from the source. Left-out files are neither copied nor deleted.",
  atOnce: "Files at once", auto: "Automatic", manual: "Fixed number",
  autoHint: { one: "{n} at a time with these disks.", other: "Up to {n} at a time with these disks." }, autoUnknown: "Decided by the type of disks.",
  deleteProfile: "Delete profile", deleteProfileQ: "Delete the profile “{name}”?", deleteProfileText: "Only the settings are removed. Files in the source and target stay as they are.",
  cancel: "Cancel", compare: "Compare", comparing: "Comparing folders", back: "Back to profile",
  found: { one: "{n} file found", other: "{n} files found" },
  compareNote: "Nothing is written until you confirm the preview.",
  preview: "Preview of changes", new: "New", moved: "Moved", changed: "Changed", delete: "Delete", unchanged: "Unchanged", search: "Search in changes",
  folders: { one: "{n} folder", other: "{n} folders" }, renames: { one: "{n} rename", other: "{n} renames" },
  inSync: "Already identical", inSyncText: "The target matches the source. There is nothing to synchronize.",
  noMatch: "Nothing matches.",
  act_copy: "Copy", act_createDir: "New folder", act_move: "Move", act_overwrite: "Overwrite", act_rename: "Rename", act_delete: "Delete", act_deleteDir: "Delete folder",
  why_new: "", why_size: "different size", why_time: "older in the target by {by}", why_targetNewer: "newer in the target by {by}!", why_content: "different content", why_nameCase: "letter case", why_targetDamaged: "the copy is damaged", why_sourceDamaged: "the source has changed since it was last read", why_unclear: "unclear which side is right", why_notInSource: "not in source", why_otherKind: "file or folder replaced",
  targetNewer: { one: "{n} file is newer in the target than in the source and will be overwritten by the older version.", other: "{n} files are newer in the target than in the source and will be overwritten by the older version." },
  consent: { one: "I understand that {n} file ({size}) will be permanently deleted from the target.", other: "I understand that {n} files ({size}) will be permanently deleted from the target." },
  consentFirst: "This is the first synchronization to this target. Check that it is the right folder.", consentMany: "This is a large part of the target. Check that the source is right.",
  noSpace: "The target disk is short of {size}.", noSpaceDelete: "There is enough space if the extra files are deleted before copying. If the copying then fails, they will already be gone.", deleteFirst: "Delete first, then copy",
  check_now: "Check again", verify_now: "Verify content", sync: "Synchronize", toCopy: "{size} to copy",
  issuesTitle: { one: "{n} item needs attention", other: "{n} items need attention" }, issuesMore: "Only the first {n} are shown.",
  copyList: "Copy list", copied: "Copied",
  ph_scan: "Reading folders", ph_compare: "Comparing content", ph_prepare: "Preparing", ph_copy: "Copying", ph_delete: "Deleting extra files", ph_verify: "Verifying the rest", ph_final: "Final check",
  filesOf: "{done} of {total} files", bytesOf: "{done} of {total}", speed: "{size}/s", left: "{time} left", pause: "Pause", resume: "Continue", paused: "Paused", stop: "Stop",
  stopQ: "Stop the synchronization?", stopText: "Files copied so far stay complete. Next time it continues with the rest.", keepGoing: "Keep going",
  closeQ: "Work is still in progress", closeText: "Stop it and close the program? Files copied so far stay complete.", stopClose: "Stop and close",
  res_ok: "The target is an exact copy", res_ok_text: "The final check found no differences.",
  res_issues: "Done, with exceptions", res_issues_text: "The items below need attention. Everything else matches the source.",
  res_diff: { one: "The final check found {n} remaining difference. Compare again to see it.", other: "The final check found {n} remaining differences. Compare again to see them." },
  res_cancelled: "Stopped", res_cancelled_text: "The target is not a complete copy yet. Run it again to finish.",
  res_stopped: "Interrupted",
  n_copied: "copied", n_moved: "moved", n_overwritten: "overwritten", n_deleted: "deleted", n_verified: "verified", n_bytes: "transferred", n_time: "duration",
  again: "Compare again", done: "Done", failed: "This did not work",
  p_unreadable: "folder or file cannot be read, its copy was left alone", p_linkSkipped: "links are not copied", p_specialSkipped: "special files are not copied",
  p_caseCollision: "differs from another name only by letter case, the target disk cannot hold both", p_tooBigForDisk: "files over 4 GB do not fit on a FAT32 disk",
  p_folderInTheWay: "the target has a folder with left-out content in its place", p_renameFailed: "cannot be renamed", p_createFolderFailed: "folder cannot be created",
  p_copyFailed: "not copied", p_verifyFailed: "verification failed twice, the copy was thrown away", p_changedWhileCopying: "was changing while being copied, try again later",
  p_deleteFailed: "cannot be deleted", p_changedSincePreview: "not deleted, it changed since the preview", p_backInSource: "not deleted, it is in the source again",
  p_compareFailed: "cannot be compared", p_contentDiffers: "the content differs although size and time match; nothing overwritten yet, compare again and decide", p_targetDamaged: "the copy is damaged, the source is fine; the next synchronization repairs it", p_sourceDamaged: "the source has changed since it was last read although its size and time stayed; it may be damaged",
  r_inUse: "used by another program", r_denied: "access denied", r_notFound: "it disappeared in the meantime", r_diskFull: "the disk is full", r_readOnlyDisk: "the disk is read-only",
  r_fileTooLarge: "the file is too large for this disk", r_notEmpty: "the folder is not empty", r_badName: "the name is not allowed on this disk", r_notReady: "the disk is not ready", r_damaged: "read or write error, the disk may be damaged",
  inTarget: "in target",
  e_notSelected_source: "Choose the source folder first.", e_notSelected_target: "Choose the target folder first.",
  e_notAbsolute: "The path must be complete: {path}", e_missing_source: "The source does not exist: {path}", e_missing_target: "The target cannot be created: the folder above it does not exist. {path}",
  e_notAFolder: "This is not a folder: {path}", e_cannotRead: "Cannot read {path}: {reason}.",
  e_wrongDisk_source: "A different disk is connected in place of the source “{label}”.", e_wrongDisk_target: "A different disk is connected in place of the target “{label}”.",
  e_notConnected_source: "The source disk “{label}” is not connected.", e_notConnected_target: "The target disk “{label}” is not connected.",
  e_sameFolder: "The source and the target are the same folder.", e_targetInsideSource: "The target must not be inside the source.", e_sourceInsideTarget: "The source must not be inside the target, it would be deleted.",
  e_badPattern: "The rule “{pattern}” is not valid.", e_patternMatchesAll: "The rule “{pattern}” would leave out everything.",
  e_emptySource: "The source has no files, but the target does. To be safe, nothing will be deleted. Check that the right folder is chosen and that the rules do not leave out everything.",
  e_massOverwriteNotConfirmed: "Confirm the overwriting first.", e_ejectFailed: "The disk cannot be disconnected: {reason}. Close programs that use it and try again.",
  e_massDeleteNotConfirmed: "Confirm the deletion first.", e_diskChanged: "The connected disk has changed since the preview. Compare again.",
  e_notEnoughSpace: "The target disk is short of {size}.", e_cannotCreateTarget: "The target folder cannot be created: {reason}.",
  e_diskFull: "The target disk is full.", e_readOnlyDisk: "The target disk is read-only.", e_lost_source: "The source is no longer available. Is the disk connected?", e_lost_target: "The target is no longer available. Is the disk connected?",
  e_cancelled: "Stopped.", e_internal: "Unexpected error: {text}",
};

const cs = {
  now: "právě teď", newProfile: "Nový profil", unnamed: "Bez názvu", never: "Zatím nesynchronizováno",
  lastOk: "Synchronizováno {when}", lastIssues: "S výhradami, {when}", lastIncomplete: "Nedokončeno, {when}",
  themeLight: "Světlý", themeDark: "Tmavý",
  welcomeTitle: "Jedna složka, jedna přesná kopie",
  welcomeText: "Vyber zdroj a cíl. Každou změnu uvidíš předem a ve zdroji se nikdy nic nezmění.",
  overview: "Přehled", connected: "Připojeno", checked: "Obsah celý ověřen {when}", neverChecked: "Obsah zatím nebyl celý ověřen",
  history: "Historie", noRuns: "Zatím nic neproběhlo.", noChanges: "beze změn", allRuns: "Všechny běhy", saveList: "Uložit seznam", searchRun: "Hledat v tomto běhu", problem: "Problém",
  run_ok: "Přesná kopie", run_issues: "S výhradami", run_incomplete: "Nedokončeno", run_interrupted: "Přerušeno",
  col_what: "Co se stalo", col_path: "Soubor", col_from: "Odkud", col_bytes: "Velikost v bajtech",
  awake: "Dokud práce neskončí, počítač sám neusne.", notAwake: "Počítač může usnout, systém nedovolil programu tomu zabránit.",
  after: "Po dokončení", after_nothing: "Nic", after_eject: "Odpojit disk", after_shutdown: "Vypnout počítač",
  comparedText: "Porovnání je hotové.", ejected: "Disk je odpojený", ejectedText: "Disk je odpojený, můžeš ho vytáhnout.",
  shutdownTitle: "Počítač se vypne", shutdownText: { one: "Za {n} sekundu. Synchronizace skončila.", few: "Za {n} sekundy. Synchronizace skončila.", other: "Za {n} sekund. Synchronizace skončila." }, shutdownNow: "Vypnout hned",
  suspects: { one: "{n} soubor má jiný obsah, i když se jeho velikost a čas nezměnily.", few: "{n} soubory mají jiný obsah, i když se jejich velikost a čas nezměnily.", other: "{n} souborů má jiný obsah, i když se jejich velikost a čas nezměnily." },
  suspectsText: "Zdroj může být poškozený. Kopie v cíli zůstanou, jak jsou. Otevři obě verze a porovnej je.",
  trustSource: "Zdroj je v pořádku, přepsat i tyto kopie",
  overwriteMany: "Přepíše se velká část cíle. Zkontroluj, že zdroj něco nepoškodilo, třeba virus.",
  consentOverwrite: { one: "Rozumím, že se v cíli přepíše {n} soubor ({size}).", few: "Rozumím, že se v cíli přepíšou {n} soubory ({size}).", other: "Rozumím, že se v cíli přepíše {n} souborů ({size})." },
  source: "Zdroj", target: "Cíl", choose: "Vybrat složku", change: "Změnit", chooseSource: "Vyber zdrojovou složku", chooseTarget: "Vyber cílovou složku",
  notChosen: "Složka není vybraná", profileName: "Název profilu",
  media_ssd: "SSD", media_hdd: "Pevný disk", media_flash: "Flashka nebo karta", media_network: "Síť", media_unknown: "Disk",
  freeOf: "volno {free} z {total}",
  state_missing_source: "Tato složka neexistuje.", state_missing_target: "Tato složka ještě neexistuje. Vytvoří se.",
  state_moved: "Disk je teď připojený tady.", state_wrongDisk: "Tohle není disk, pro který je profil určený.",
  state_notConnected: "Disk není připojený.", useThisDisk: "Použít tento disk",
  compareBy: "Porovnávat podle", cmp_sizeTime: "Velikosti a času", cmp_content: "Obsahu",
  cmp_sizeTime_hint: "Rychlé, stačí skoro vždy.", cmp_content_hint: "Přečte všechny soubory na obou stranách. Důkladné, ale pomalé.",
  verify: "Ověřovat", ver_none: "Nic", ver_copied: "Zkopírované", ver_all: "Všechno",
  ver_none_hint: "Kopie se znovu nečtou.", ver_copied_hint: "Každý zkopírovaný soubor se přečte zpátky z disku a porovná se kontrolní součet.",
  ver_all_hint: "Porovná i obsah souborů, které se nezměnily. Přečte celý cíl.",
  skip: "Vynechat", skipSystem: "Systémové a pomocné soubory", skipHint: "Například {list}",
  ownRules: "Vlastní pravidla, každé na nový řádek", rulesHint: "*.tmp platí pro název kdekoli, cache/ pro složku, prace/stare pro cestu od zdroje. Vynechané soubory se nekopírují ani nemažou.",
  atOnce: "Souborů najednou", auto: "Automaticky", manual: "Pevný počet",
  autoHint: { one: "S těmito disky po jednom.", few: "S těmito disky až {n} najednou.", other: "S těmito disky až {n} najednou." }, autoUnknown: "Rozhodne se podle typu disků.",
  deleteProfile: "Smazat profil", deleteProfileQ: "Smazat profil „{name}“?", deleteProfileText: "Odstraní se jen nastavení. Soubory ve zdroji i v cíli zůstanou, jak jsou.",
  cancel: "Zrušit", compare: "Porovnat", comparing: "Porovnávám složky", back: "Zpět na profil",
  found: { one: "nalezen {n} soubor", few: "nalezeny {n} soubory", other: "nalezeno {n} souborů" },
  compareNote: "Dokud nepotvrdíš náhled, nic se nezapíše.",
  preview: "Náhled změn", new: "Nové", moved: "Přesunuté", changed: "Změněné", delete: "Smazat", unchanged: "Beze změny", search: "Hledat ve změnách",
  folders: { one: "{n} složka", few: "{n} složky", other: "{n} složek" }, renames: { one: "{n} přejmenování", other: "{n} přejmenování" },
  inSync: "Už je to stejné", inSyncText: "Cíl odpovídá zdroji. Není co synchronizovat.",
  noMatch: "Nic neodpovídá.",
  act_copy: "Kopírovat", act_createDir: "Nová složka", act_move: "Přesunout", act_overwrite: "Přepsat", act_rename: "Přejmenovat", act_delete: "Smazat", act_deleteDir: "Smazat složku",
  why_new: "", why_size: "jiná velikost", why_time: "v cíli je o {by} starší", why_targetNewer: "v cíli je o {by} novější!", why_content: "jiný obsah", why_nameCase: "velikost písmen", why_targetDamaged: "kopie je poškozená", why_sourceDamaged: "zdroj se od posledního čtení změnil", why_unclear: "není jasné, která strana je správná", why_notInSource: "není ve zdroji", why_otherKind: "záměna souboru a složky",
  targetNewer: { one: "{n} soubor je v cíli novější než ve zdroji a přepíše se starší verzí.", few: "{n} soubory jsou v cíli novější než ve zdroji a přepíšou se starší verzí.", other: "{n} souborů je v cíli novějších než ve zdroji a přepíše se starší verzí." },
  consent: { one: "Rozumím, že se z cíle natrvalo smaže {n} soubor ({size}).", few: "Rozumím, že se z cíle natrvalo smažou {n} soubory ({size}).", other: "Rozumím, že se z cíle natrvalo smaže {n} souborů ({size})." },
  consentFirst: "Do tohoto cíle synchronizuješ poprvé. Zkontroluj, že je to správná složka.", consentMany: "Je to velká část cíle. Zkontroluj, že je zdroj správný.",
  noSpace: "Na cílovém disku chybí {size}.", noSpaceDelete: "Místo bude stačit, když se nadbytečné soubory smažou ještě před kopírováním. Pokud by pak kopírování selhalo, budou už pryč.", deleteFirst: "Nejdřív smazat, pak kopírovat",
  check_now: "Zkontrolovat znovu", verify_now: "Ověřit obsah", sync: "Synchronizovat", toCopy: "Ke zkopírování {size}",
  issuesTitle: { one: "{n} položka vyžaduje pozornost", few: "{n} položky vyžadují pozornost", other: "{n} položek vyžaduje pozornost" }, issuesMore: "Zobrazeno je jen prvních {n}.",
  copyList: "Kopírovat seznam", copied: "Zkopírováno",
  ph_scan: "Čtu složky", ph_compare: "Porovnávám obsah", ph_prepare: "Připravuji", ph_copy: "Kopíruji", ph_delete: "Mažu nadbytečné", ph_verify: "Ověřuji ostatní", ph_final: "Závěrečná kontrola",
  filesOf: "{done} z {total} souborů", bytesOf: "{done} z {total}", speed: "{size}/s", left: "zbývá {time}", pause: "Pozastavit", resume: "Pokračovat", paused: "Pozastaveno", stop: "Zastavit",
  stopQ: "Zastavit synchronizaci?", stopText: "Už zkopírované soubory jsou v pořádku. Příště se naváže zbytkem.", keepGoing: "Pokračovat",
  closeQ: "Práce ještě běží", closeText: "Zastavit ji a zavřít program? Už zkopírované soubory jsou v pořádku.", stopClose: "Zastavit a zavřít",
  res_ok: "Cíl je přesná kopie", res_ok_text: "Závěrečná kontrola nenašla žádný rozdíl.",
  res_issues: "Hotovo s výhradami", res_issues_text: "Položky níže vyžadují pozornost. Všechno ostatní odpovídá zdroji.",
  res_diff: { one: "Závěrečná kontrola našla {n} zbývající rozdíl. Zobrazí se po novém porovnání.", few: "Závěrečná kontrola našla {n} zbývající rozdíly. Zobrazí se po novém porovnání.", other: "Závěrečná kontrola našla {n} zbývajících rozdílů. Zobrazí se po novém porovnání." },
  res_cancelled: "Zastaveno", res_cancelled_text: "Cíl zatím není úplná kopie. Dokončíš ji dalším spuštěním.",
  res_stopped: "Přerušeno",
  n_copied: "zkopírováno", n_moved: "přesunuto", n_overwritten: "přepsáno", n_deleted: "smazáno", n_verified: "ověřeno", n_bytes: "přeneseno", n_time: "doba běhu",
  again: "Porovnat znovu", done: "Hotovo", failed: "Tohle se nepovedlo",
  p_unreadable: "nelze přečíst, kopie v cíli zůstala beze změny", p_linkSkipped: "odkazy se nekopírují", p_specialSkipped: "zvláštní soubory se nekopírují",
  p_caseCollision: "od jiného názvu se liší jen velikostí písmen, na cílovém disku nemohou být oba", p_tooBigForDisk: "soubor nad 4 GB se na disk FAT32 nevejde",
  p_folderInTheWay: "v cíli je na jeho místě složka s vynechaným obsahem", p_renameFailed: "nelze přejmenovat", p_createFolderFailed: "složku nelze vytvořit",
  p_copyFailed: "nezkopírováno", p_verifyFailed: "ověření dvakrát selhalo, kopie se zahodila", p_changedWhileCopying: "během kopírování se měnil, zkus to později znovu",
  p_deleteFailed: "nelze smazat", p_changedSincePreview: "nesmazáno, od náhledu se změnilo", p_backInSource: "nesmazáno, ve zdroji je to znovu",
  p_compareFailed: "nelze porovnat", p_contentDiffers: "obsah se liší, i když velikost a čas sedí; zatím nic nepřepsáno, porovnej znovu a rozhodni", p_targetDamaged: "kopie je poškozená, zdroj je v pořádku; další synchronizace ji opraví", p_sourceDamaged: "zdroj se od posledního čtení změnil, i když velikost a čas zůstaly; může být poškozený",
  r_inUse: "používá ho jiný program", r_denied: "přístup odepřen", r_notFound: "mezitím zmizel", r_diskFull: "disk je plný", r_readOnlyDisk: "disk je jen pro čtení",
  r_fileTooLarge: "soubor je pro tento disk příliš velký", r_notEmpty: "složka není prázdná", r_badName: "název není na tomto disku povolený", r_notReady: "disk není připravený", r_damaged: "chyba čtení nebo zápisu, disk může být poškozený",
  inTarget: "v cíli",
  e_notSelected_source: "Nejdřív vyber zdrojovou složku.", e_notSelected_target: "Nejdřív vyber cílovou složku.",
  e_notAbsolute: "Cesta musí být úplná: {path}", e_missing_source: "Zdroj neexistuje: {path}", e_missing_target: "Cíl nelze vytvořit, chybí složka nad ním: {path}",
  e_notAFolder: "Tohle není složka: {path}", e_cannotRead: "Nelze přečíst {path}: {reason}.",
  e_wrongDisk_source: "Místo zdrojového disku „{label}“ je připojený jiný.", e_wrongDisk_target: "Místo cílového disku „{label}“ je připojený jiný.",
  e_notConnected_source: "Zdrojový disk „{label}“ není připojený.", e_notConnected_target: "Cílový disk „{label}“ není připojený.",
  e_sameFolder: "Zdroj a cíl jsou stejná složka.", e_targetInsideSource: "Cíl nesmí ležet uvnitř zdroje.", e_sourceInsideTarget: "Zdroj nesmí ležet uvnitř cíle, smazal by se.",
  e_badPattern: "Pravidlo „{pattern}“ není platné.", e_patternMatchesAll: "Pravidlo „{pattern}“ by vynechalo všechno.",
  e_emptySource: "Ve zdroji nejsou žádné soubory, ale v cíli ano. Pro jistotu se nic nesmaže. Zkontroluj, že je vybraná správná složka a že pravidla nevynechávají všechno.",
  e_massOverwriteNotConfirmed: "Nejdřív potvrď přepsání.", e_ejectFailed: "Disk nejde odpojit: {reason}. Zavři programy, které ho používají, a zkus to znovu.",
  e_massDeleteNotConfirmed: "Nejdřív potvrď mazání.", e_diskChanged: "Od náhledu se změnil připojený disk. Porovnej složky znovu.",
  e_notEnoughSpace: "Na cílovém disku chybí {size}.", e_cannotCreateTarget: "Cílovou složku nelze vytvořit: {reason}.",
  e_diskFull: "Cílový disk je plný.", e_readOnlyDisk: "Cílový disk je jen pro čtení.", e_lost_source: "Zdroj přestal být dostupný. Je disk připojený?", e_lost_target: "Cíl přestal být dostupný. Je disk připojený?",
  e_cancelled: "Zastaveno.", e_internal: "Neočekávaná chyba: {text}",
};

export const languages = { en, cs };
let lang = "en";
export const getLang = () => lang;
export function setLang(l) {
  lang = languages[l] ? l : "en";
  document.documentElement.lang = lang;
}

export function t(key, vars = {}) {
  let s = languages[lang][key] ?? en[key] ?? key;
  if (typeof s === "object") {
    s = s[new Intl.PluralRules(lang).select(vars.n)] ?? s.other;
    vars = { ...vars, n: num(vars.n) };
  }
  return s.replace(/\{(\w+)\}/g, (_, k) => vars[k] ?? "");
}

// All texts of the current language with a matching key.
export const texts = (pattern) => Object.fromEntries(Object.entries(languages[lang]).filter(([k, v]) => pattern.test(k) && typeof v === "string"));

export const num = (n) => new Intl.NumberFormat(lang).format(n);

export function size(b) {
  const units = ["B", "KB", "MB", "GB", "TB"];
  let i = 0;
  while (b >= 1000 && i < units.length - 1) { b /= 1024; i++; }
  const digits = i === 0 || b >= 100 ? 0 : 1;
  return new Intl.NumberFormat(lang, { maximumFractionDigits: digits }).format(b) + "\u00a0" + units[i];
}

export function duration(s) {
  s = Math.round(s);
  const h = Math.floor(s / 3600), m = Math.floor((s % 3600) / 60);
  if (h) return `${h} h ${m} min`;
  if (m) return m < 10 ? `${m} min ${s % 60} s` : `${m} min`;
  return `${s} s`;
}

// How far apart two times are, in the largest fitting unit.
export function span(ms) {
  const s = Math.abs(ms) / 1000;
  const [unit, one] = s < 100 ? ["second", 1] : s < 3600 ? ["minute", 60] : s < 172800 ? ["hour", 3600] : ["day", 86400];
  return new Intl.NumberFormat(lang, { style: "unit", unit, unitDisplay: "short", maximumFractionDigits: s / one < 10 ? 1 : 0 }).format(s / one);
}

export function ago(unix) {
  const f = new Intl.RelativeTimeFormat(lang, { numeric: "auto" });
  const s = Date.now() / 1000 - unix;
  if (s < 60) return t("now");
  if (s < 3600) return f.format(-Math.max(0, Math.round(s / 60)), "minute");
  if (s < 86400) return f.format(-Math.round(s / 3600), "hour");
  if (s < 86400 * 30) return f.format(-Math.round(s / 86400), "day");
  return new Date(unix * 1000).toLocaleDateString(lang);
}
