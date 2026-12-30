# Your first folder

From the download to the first folder with proper names. No earlier knowledge needed.

This is an early version. **Use a copy of a few files the first time**, not your whole library.

## 1. Get the app

1. Open the [releases page](https://github.com/wittywilla/WittyMediaRenamer/releases) and take the file for your computer. For a Mac with an Apple chip its name has `macos-arm64` in it.
2. Unpack it, and put the folder where you like. There is no installer.
3. Start `wittymediarenamer` in that folder.

Your computer will warn you, because the app isn't signed yet. [The first start](../README.md#the-first-start) says what to press. The app was tried by hand on a Mac only. The versions for Windows and Linux are built, but nobody has tried them by hand yet.

Renaming works without any other program. To play videos in the window you also need VLC, and to convert or to find chapters you need FFmpeg. The early downloads don't have them inside, so install them if you want those parts. Preferences, Tools shows what was found.

## 2. Say where you watch

At the first start the app asks **Where do you watch?** Choose your media server or player. This decides how names look and in what form the rest is saved:

| You choose | You get |
| --- | --- |
| WittyMediaServer | One `.wittyinfo` file beside each video, with everything inside |
| Plex, Jellyfin or Emby, Kodi | Separate files beside each video: info, pictures and subtitles |
| I just open the files | Good names, every file stays in its folder, and separate files beside each video |

Under it are ticks for info, pictures and subtitles. Take a tick away for whatever you don't want, whichever player you use. "Save it for" also lets you have both forms, or none.

Press **Start**. All of this can be changed later in Preferences.

## 3. Add a folder

The start page shows a few examples. **Tell me more** explains the app with drawings, and the words you may meet.

Press **Choose a folder**, or drop a folder on the window. Nothing is changed by this.

The app works out from each name what the file is. If it guesses wrong, say it yourself under **What are you adding?** before you add the files.

It reads the old names and searches online for the right titles. It sends what it read from the name, such as the title and year. It doesn't send your files. You can turn the search off in Preferences, General. Then it starts only when you press the button.

## 4. Look at the new names

Each file shows its old name and its new one, and a word that says how sure the app is:

| Word | What it means |
| --- | --- |
| Matched | The title was found online |
| Guess | Made from the old name only. It waits until you search, or tick "Guesses too" |
| Which one? | Several titles fit. Select the file and choose the right one |
| Already correct | Nothing to do |

- **Wrong title?** Select the file, type the right one under "Wrong title? Search again", and choose from the results.
- **Leave a file alone?** Take away its tick.

## 5. Press the button

At the bottom is a sentence that says what will happen. Each part of it can be changed. For most servers the names include folders, so files can move into a new folder for each film or show. If you don't want that, choose "I just open the files" as in step 2.

Press **Rename … files**. The app renames, and then looks for subtitles if "Subtitles too" is ticked. It saves only those that surely fit. The others wait for you on the Subtitles page.

At the end a message says what was done. **Show in folder** opens the result.

## If you don't like it

Press **Undo** in that message. The files get their old names back. Later you can do the same on the page History: select a line and press Undo.

## What next

- **Another view of your files**: Preferences, General, Layout. Covers shows posters, Compact shows one line for each file.
- **A short tour of a page**: press **?** at the top.
- **A folder you sorted long ago**: the page Library tools shows what is missing, and packs or unpacks the files around your videos.
- **All of it**: [Everything the app can do](features.md).
