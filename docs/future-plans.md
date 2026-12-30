# Future plans

What is wanted but not built yet. Nothing here is in the app today, and nothing has a date. Titles and numbers in the examples are invented.

## Finding extras and trailers online

**Built already**, on the page Tidy up, "Trailers and extras": the extras that are on the disk are listed for each show or film. You say what each one is and which episodes or seasons it belongs to, and mark official specials. The app looks up what each service numbers a special, warns when they differ, and lets you choose whose numbers to use. Each extra can be played, and its subtitles found. The list is saved in the `.wittyinfo`, and the videos can be sorted into folders that Plex, Jellyfin and Emby recognize. An extra whose kind isn't known goes to `Featurettes`, which all three read.

**Not built**: finding extras that you don't have.

1. **Pick films or shows**, or a whole library folder.
2. **Search.** The page says where it looks and what it found: trailers, teasers, making-of films, deleted scenes, interviews, shorts, bloopers.
3. **Match.** Two lists side by side: the extras at the left, the films, shows, seasons and episodes at the right. Sure matches are joined already and say why. The others are dragged to their place, or picked from a short list. This would also help with extras on the disk whose names don't say what they belong to.
4. **Check** each before anything is saved.
5. **Save.** The page says first which files will be made and where.

Also wanted for specials:

- **A default for whose numbers to use**, in the preferences. Today it is chosen for each show.
- **Naming the media server that an order suits**, as far as that is known.
- **An offer to rename when a service sorts its list anew.** The ids of a special at each service are saved for this. It should never happen by itself.

### To find out first

- Which sources may be searched, and which of them allow a download. Many trailers may only be linked to or played from their own site. The page then saves the link, and says so.
- How each media server treats `S00` numbers and the folders for extras today. This has to be tried, not assumed.

## Reviewing and choosing

- **Reviewing matches one by one with keys.** One title at a time, large, with keys for yes, no and another one.
- **An episode picker.** Choose the episode from the show's list, with names and pictures, instead of typing its number.
- **A list of all changes before pressing the button.** Every file that will be renamed, made or moved. Today a sentence says what will happen, and the list shows the new names.

## Going back

- **Undo for one file or one show.** Today everything that was renamed together is undone together.
- **Restoring the last session.** The files that were in the list, with what was chosen for them, after the app is closed.

## The window

- **Further layouts** beside the three there are. The settings are made so that one can be added.

## Later

- **An own conversion node**: other computers help with converting. See [the proposal](proposals/conversion-nodes.md).
- **WittyMediaPlayer** in place of VLC for the preview.
- **Signed installers**, so that no system warns about them. An app store listing or package repository, so that updates come by themselves.
