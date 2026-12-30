# Everything the app can do

A checklist, so that no feature gets lost when the window changes. It was made from the code: "where it was" is commit `1c9fd99`, before the redesign, and "where it is now" is the version this file comes with. It says that a feature is in the code and can be reached, not that each one was tried by hand.

How to read it:

- **Same** means the same place with the same words.
- **Not found** means that no place in the window leads to it any more. These are gathered [at the end](#not-found).
- "The bar at the foot" is the band at the bottom with the main button. "The details" are what is shown about the selected file: under the chosen line in Covers, where "All details" opens a panel at the right with everything, and under the list in Compact.
- Before, there were three layouts: Workbench, Wide list and By title. Now there are two: **Covers** took the place of By title, and **Compact** the place of the other two. A saved choice of an old layout leads to the new one.

## Adding files

| Feature | Where it was | Where it is now |
| --- | --- | --- |
| Drop files or folders on the window | Anywhere | Same |
| Choose files, choose folders | "Add files" and "Add folder" in the toolbar or at the left | "Choose files" and "Choose a folder" on the start page. With files in the list: "Add more files" at the left in Covers ("Add" when narrow), as icons above the list in Compact |
| Files on a server or NAS | "Network" on the main window of every layout | "From a server or NAS" on the start page, an icon above the list in Compact, and Preferences, History and servers, "Servers…". In Covers with files in the list: "Add more files", "Add from a server" |
| Paste copied paths | Ctrl+V or ⌘V in the list | Same |
| Open files given on the command line | `wittymediarenamer FILES` | Same |
| Say what kind the next files are | "Add as: Any kind" | "What are you adding?" on the start page, then "New files: detect kind" under "Add more files" at the left in Covers, and above the list in Compact |
| Search for titles as soon as files are added | On by itself, without a switch in the window | Preferences, General, and the first page of the setup: "Look up titles as soon as files are added" |
| Page before there are files | "Drop files or folders here" | A start page with examples for Rename, Subtitles, Chapters and Convert, and a line that says what is set |
| The app explained with drawings, and a list of words | Not there | "Tell me more" on the start page. Only while the list is empty |
| Earlier renames found in an added folder | A question: "Add to history" or "Leave them" | Same |

## What it recognizes

| Feature | Where it was | Where it is now |
| --- | --- | --- |
| Movies, TV episodes, anime, music, music videos, audiobooks, games, disc images, YouTube and creators, books and comics, other | Column or line "Kind" | "Kind" in the details; in the list only in Compact |
| Correct the kind | Details, "Kind", or right click, "It is a…" | Same |
| Games by checksum or serial | By itself | Same |
| Read the resolution from the video when the name doesn't say it | Preferences, General, "Read video quality" | Preferences, Details |

## The list

| Feature | Where it was | Where it is now |
| --- | --- | --- |
| Files gathered under their show, film or album, with a picture | Layout By title | Layout Covers |
| One line for each file, with whole names and folders | Layout Wide list | Layout Compact |
| One list with the details beside it | Layout Workbench | The layout is gone. Covers opens the details under the chosen line, and in a panel beside the list with "All details". Compact has one line for each file |
| Open and close titles, all or one | By title: "Open all", "Close all", double click, ← → | Covers: the same |
| Tick or untick a file, a title, or all shown | Boxes in the list | Same |
| Select several, with Shift and Ctrl or ⌘ | In the list | Same |
| Show only one state | "Ready", "Guesses", "Need your check", "Already correct", "Done" | "Matched", "Guesses", "Needs you", "Already correct", "Done": at the left in Covers, above the list in Compact |
| Show only one kind | A choice in the toolbar, or in the rail or chips | At the left in Covers, above the list in Compact |
| Show only one folder | By title: "Where from" | Covers: in the same menu as the kinds, "Every kind". Not in Compact, as it wasn't in Wide list |
| Find a name in the list | "Find" in every layout, or Ctrl+F, ⌘F | Covers: the same. In Compact: **not found** |
| Sort | By title: "Sort by". The others: press a column's head | Covers: "Sort by". Compact: press a column's head |
| Change how wide the names are | Drag the line between the columns | Compact: the same |
| Menu of a file | Right click: search online, extract, use odd data, go by the old name, kind, tick, copy the new name, open its folder, take off the list | Same |
| Take files off the list | Delete, or right click | Same |
| How many are selected, and how large they are together | A strip of keys at the foot in Workbench and Wide list | Covers: above the list when there is room, otherwise under "All details". Compact: at the right under the list |

## Finding the right title

| Feature | Where it was | Where it is now |
| --- | --- | --- |
| Search online for all ticked files | Button in the line above the list, or Ctrl+L, ⌘L | Same |
| Search again for some files | Right click, "Search online" | Same |
| Search with other words | Details, "Wrong title? Search again" | Same |
| Results by service, with pictures, facts and how well they fit | Details | Same |
| Answer "Which one?" in the list | By title, in the list | Covers, in the list |
| Go by the old name instead | In the list or by right click | Same |
| Take a title for a whole show at once, or for the selected files | By choosing a result | Same |
| Change the title, year, season, episode and the episode's title | Details | Same |
| Warning about odd data from a service: "Use it anyway" or "Go by the old name" | Details, and by right click | Same |
| Logos of networks, studios and labels | Details | Same |
| A line that says what was found and what comes next | Above the list | Same |

## Episode orders

| Feature | Where it was | Where it is now |
| --- | --- | --- |
| Choose the order the files are numbered in and the one to write | Details, "Episode order": "In files" and "Write" | Same |
| Own order from a CSV file | Details, "Own order from a file…" | Same |
| Old and new numbers of the selected files side by side | "What that gives": in Workbench beside the list, in Wide list under it when the window is wide | Compact: "Edit", when the window is wide enough. Covers: under "Episode order", and in the panel |

## Names

| Feature | Where it was | Where it is now |
| --- | --- | --- |
| Names for WittyMediaServer, Plex, Jellyfin and Emby, Kodi, or file names only | Bar at the foot, "Names for", and Preferences, Names | Bar at the foot, after "named for", Preferences, Names, and by "Where do you watch?" in Preferences, General |
| Change how names look, on the file at hand | Bar at the foot, "Format…" | Same |
| Own patterns for each kind, own presets: save, rename, delete | Preferences, Names | Same |
| Keep the video format as the old name writes it | A tick in the bar at the foot, and Preferences, Names | Bar at the foot, "More…", "Video format", and Preferences, Names |
| Symbols that many systems can't store: plain, look-alike or keep | A strip above the list, Preferences, Names, and in the details for one file | Same |
| Own replacement for a symbol | Preferences, Names, and in the details for one file | Same |
| Titles in English, Japanese in Latin letters, or the original script | Preferences, General, "Titles in", and in the setup | Preferences, General, and the setup under "More choices…" |

## The names window

| Feature | Where it was | Where it is now |
| --- | --- | --- |
| What each service calls a title, and use one of them | Details, "Names…" | Same |
| Titles in other languages, also of the episode | "Names…" | Same |
| Other names | "Names…" | Same |
| Networks, studios and labels, with what they did | "Names…" | Same |
| Own logo from a file or from a page on Wikimedia Commons, with the notice on rights | "Names…", "Logo" | Same |
| Save at once without renaming, or with the rename | "Names…", "Save now" or "Save with the rename" | Same |

## Renaming

| Feature | Where it was | Where it is now |
| --- | --- | --- |
| Rename or move, copy, hard link, symbolic link, only save info | Bar at the foot | Bar at the foot, the first part of the sentence |
| Where files go | Bar at the foot, "Into", and Preferences, General | Same |
| One button that renames | Bar at the foot, or Ctrl+Enter, ⌘Enter | Same |
| Subtitles in the same run, where a match is sure | Bar at the foot, "Subtitles too". Off until chosen | The same tick, and Preferences, General. On until taken away |
| Chapters in the same run, inside the `.wittyinfo` | Bar at the foot, "Chapters too" | Same |
| Names that are only guesses wait | "Guesses too" | Same |
| Only the selected files | "Only the … selected" | Same |
| Say beforehand what will happen | "What will happen" above the bar | The sentence above the bar, without that heading |
| Summary at the end, with "Undo" and "Show in folder" | Above the list | Same, larger |
| A name that is taken stops that file | State "Name taken" | Same |
| Save the info again when it failed | Details, "Save the info again" | Same |
| Seek previews (`.trickplay`, `.wittyseek`) go with their video | By itself | Same |
| How long the pauses take | Beside the button | Same |

## What is saved with the names

| Feature | Where it was | Where it is now |
| --- | --- | --- |
| For WittyMediaServer, for the others, for both, or nothing | "Info saved as" on the pages, Preferences, and the setup | Same. On the Rename page it says "info saved as", and is under "More…" when the window is narrow. On Subtitles and Convert it is under "More…" |
| Leave out the info | Only together with everything else | "Info" under "More…", Preferences, General, "Save with each video", and the setup |
| Leave out pictures | A tick in the bar at the foot, and Preferences | "Pictures" under "More…", Preferences, and the setup |
| Leave out subtitles | "Subtitles too" | The same tick, Preferences, and the setup |
| Logos, titles in every language, what each service calls it | "Logos and other names" in the bar at the foot, and Preferences | "More…", and Preferences |
| Logos on their own, with the notice on rights | Preferences, General | Preferences, Details, and the setup under "More choices…" |
| Which languages titles are kept in | Preferences, General, "Titles in other languages" | Preferences, Details |
| Ask every service what it calls a film | Preferences, General | Preferences, Details, and the setup under "More choices…" |
| Keep the old name in the Witty file | Preferences, History and servers | Same |

## Subtitles

| Feature | Where it was | Where it is now |
| --- | --- | --- |
| Choose languages, and the types: everything said, with sounds (SDH), foreign parts only | Subtitles, "I want", Preferences and the setup | Same: in the setup the languages are on the first page, the types under "More choices…" |
| Find what is missing, look at it, then save | Subtitles, bar at the foot | Same |
| Go through those that need a check | "Show the next to check" | Same |
| Read a found subtitle, jump to a line | Details | Details, "Read it" |
| Watch the video with it before it is saved | Details, "Watch with it" | Details, "Play from the first words", then "Too early", "They fit" or "Too late" |
| Show it earlier or later, or change its speed | Details | Details, "Exact timing and where it is from" |
| Use one timing for all selected files | Not there | Details, "Apply this timing to all selected" |
| Try another, leave it out, or add any of all that were found | Details | Same |
| Own look: size, letters, colors, outline, box, height, shadow | Details, "How the text looks" | Same |
| Change subtitles that are in the `.wittyinfo` already, or show one first | Details, "Inside the .wittyinfo file" | Same |
| Copy subtitles out of the video | "Other ways" | "More…" |
| Give loose subtitle files the name of their video | "Other ways", "Match loose subtitle files" | "More…", "Match loose subtitle files" |
| OpenSubtitles and Subvault without a key, SubDL and SubSource with one | By itself | Same |

## Chapters

| Feature | Where it was | Where it is now |
| --- | --- | --- |
| Find chapters and parts to skip | Chapters, "Search first" | Same: for videos, and for audiobooks and sound that can hold chapters (.m4b, .mka) |
| Save them inside the `.wittyinfo`, in the video, or both | Chapters, bar at the foot. A question comes before videos are replaced | Same |
| Choose between lists, and see how well each fits | Details | Same |
| Save for one file | Details, "Save for this file" | Same |
| Take them from the video itself and from files beside it | By itself | Same |
| Services: ChaptersDB (chaptersdb.com), TheIntroDB, IntroDB, AniSkip, SponsorBlock, TheDiscDB, and ChapterDB (chapterdb.net) with a key | By itself | Same |

## Converting

| Feature | Where it was | Where it is now |
| --- | --- | --- |
| Ready choices for FFmpeg and HandBrake | Convert, bar at the foot | Three choices at the foot: "Make smaller", "Plays everywhere", "Only change the file type". All others under "More…" |
| Import a preset saved in HandBrake | "Import…" | "More…", "Add a HandBrake preset…" |
| An estimate for each file and for all | List and bar at the foot | Same |
| Where converted files go | Convert, "Into", and Preferences | Convert, "Into", and Preferences, Details |
| Results that look wrong are held back: keep, try again with better quality, or delete | A strip above the list, and in the details | Same |
| Compare the original with the new file | Details, "Original" and "New file" | Same |
| Copy parts out: subtitles, chapters, covers, fonts, other attachments, sound tracks, tags | "Extract parts…", also in the details and by right click | "Copy parts out…", in the same places |
| Copy parts out before converting | A question before it begins | Same |

## Watching a video

| Feature | Where it was | Where it is now |
| --- | --- | --- |
| A picture of the video, and playing it with VLC | Details, or Ctrl+I, ⌘I, or double click on a file | Same |
| Go to a place, back 10 seconds, ahead 30, volume | Under the picture | Same |
| Open it in your own player | Under the picture | Same |

## History and undo

| Feature | Where it was | Where it is now |
| --- | --- | --- |
| Undo the last run, with what it saved | "Undo" in the summary, or Ctrl+Z, ⌘Z | Same |
| All earlier renames, with a search | History | Same, by day |
| Subtitles and chapters that were saved, and files packed or unpacked | Not there | History, by day |
| Undo an earlier rename, all of it together | History, "Undo" | Same |
| Take over what a folder's record knows | History and Preferences, "Import a folder…" | History, "Bring in old names from another folder…", and Preferences |
| A record in each folder | Preferences, History and servers | Same |
| Turn the history off, or clear it | Preferences, History and servers | Same |
| What to do with records that are found | Preferences, History and servers | Same |

## Library tools

All of it is on the page Library tools, before and now.

| Feature | Where it is |
| --- | --- |
| Pack loose files into `.wittyinfo`, unpack them, or keep both up to date | "Posters and subtitles" |
| "Then move the leftover files away": loose files leave the folder afterwards. They are set aside, and Undo brings them back | "Posters and subtitles", bar at the foot |
| Choose which one is right when both changed | "Posters and subtitles", for one or for all |
| Show only: with loose files, only inside, changed, incomplete, no video, can't be read | "Posters and subtitles", above the list |
| See what is inside a `.wittyinfo` | "What's inside?", or "Look into a file…" |
| Look at the folder again after changes | "Scan for changes" |
| List specials, extras and trailers of a show or film, and say what each is | "Trailers and extras" |
| Say which episodes or seasons an extra belongs to, also several | The same view, in the details |
| Mark an official special, and give it its number | The same view, in the details |
| Look up what each service numbers a special, and use one service's numbers for the show | The same view, "Look up special numbers" |
| Save the list into the `.wittyinfo` | "Save this list" |
| Sort extras into folders that media servers know | "Sort into folders" |
| Subtitles for specials and extras | The same view, in the details |
| Missing episodes, specials and seasons, by the list of a service you choose | "Missing episodes" |
| Copy the missing episodes as text | "Missing episodes", "Copy list" |
| Leave out an episode you don't want | "Missing episodes", "I don't want this one" |
| Save what is missing into the show's `show.wittyinfo` | "Missing episodes", "Save this list" |

## Automatic

All of it is on the page Automatic, before and now. How it works is in [Automatic conversion](automatic-conversion.md).

| Feature | Where it is |
| --- | --- |
| Run, pause after this file, stop now | "Start", "Pause" and "Stop now", each when it applies: on Recipes in the page, elsewhere at the top |
| The queue: running, waiting, failed. Priority, next, try again, take off | "Queue" |
| Add files by hand | "Queue", "Add files…" |
| Ready-made recipes, on or off | "Recipes" |
| Name new files that are surely matched | "Recipes" |
| Your own recipes: new, import, export, order, copy, remove | "Recipes", "Advanced" |
| Which files, what to do, when to keep the result | "Recipes", "Edit" |
| Watched folders: where results go, which recipes, how often to look | "Watched folders" |
| Damaged files | "Health checks" |
| Space saved, what was done, by recipe and folder, save as CSV or JSON | "Queue", "Details" |
| Put an old video back | "Queue", "Details", "Old copies" |
| How many at once, other limits at other times, room to leave free | "Queue", "Options" |

## Servers

| Feature | Where it was | Where it is now |
| --- | --- | --- |
| SMB, NFS, SFTP, FTP and WebDAV: add, test, change, remove | The window "Network" | The same window. For the ways to it see "Adding files" |
| Look through folders on a server and add from them | "Network" | Same |
| Compare a server's fingerprint at the first SFTP connection | "Network" | Same |

## Preferences and help

| Feature | Where it was | Where it is now |
| --- | --- | --- |
| Find a setting by a word | Preferences, at the top left | Same |
| "Where do you watch?" sets names and form at once | Not there | Preferences, General, and the first page of the setup |
| Layout | Preferences, General, and the setup | Same |
| Dark or light | Preferences, General, and the setup | Preferences, General, and the second page of the setup |
| Text size | Not there | Preferences, General, and the second page of the setup |
| Keys for TMDB, TheTVDB, OpenSubtitles, SubDL, SubSource and ChapterDB | Preferences, Keys, and the setup | Preferences, Accounts, and the setup. OpenSubtitles is only in Preferences, as before |
| List of services that need no key | Preferences, Keys | Preferences, Accounts |
| Pauses between files, by kind of drive or server | Preferences, Pauses | Same |
| FFmpeg, ffprobe and HandBrake: which is used, choose another | Preferences, Tools | Same |
| Whether VLC was found | Only said where a video should play | Preferences, Tools as well |
| FFmpeg with nonfree parts | Preferences, Tools, and the setup | Same |
| Log folder and settings folder | Preferences, on the page for logs | Same |
| License and credits | Preferences | Same |
| Setup at the first start | Seven steps | One page is enough. The other steps are behind "More choices…" |
| Tutorial for each page | "?" or "Tutorial" | "?" at the top |
| Choose, start again or turn off tutorials | Preferences, Tutorials | Same |
| List of all keys | F1, Ctrl+/ or ⌘/, and "All keys" at the foot of Workbench and Wide list | The same keys, and "All keys": at the left in Covers (under "Add" when narrow), under the list in Compact |
| The most used keys, always in sight | At the foot of Workbench and Wide list | Compact: under the list, as many as fit. Covers: under "All keys" |
| The key of each page, beside its name or when pointed at | Wide list and By title | When the page's name is pointed at, in both |
| What didn't work, with the log | "… problems" at the top or left | Same |
| What is running, with "Stop" | At the top or left | Same |
| A question before closing while a job runs | A small window | Same |

## Without the window

The command line didn't change: `rename`, `orders`, `subs`, `chapters`, `convert`, `auto`, `history`, `undo` and `import`. `--data FOLDER` keeps settings and history elsewhere. See the [README](../README.md#using-the-command-line).

## Not found

Nothing.
