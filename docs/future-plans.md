# Future plans

What is wanted but not built yet. Nothing here is in the app today, and nothing has a date. Titles and numbers in the examples are invented.

## Trailers and extras

A page of its own, beside Subtitles and Chapters, for finding bonus content and matching it to the right film or show.

### What a person does

1. **Pick films or shows.** The page takes the files that are in the list, or a whole library folder.
2. **Search.** The page says where it looks and what it found: trailers, teasers, making-of films, deleted scenes, interviews, shorts, bloopers. It also finds extras that are on the disk already, under names that don't say what they belong to.
3. **Match.** Two lists side by side: the extras at the left, the films, shows, seasons and episodes at the right. Sure matches are joined already and say why. The others are dragged to their place, or picked from a short list.
4. **Check.** Each can be played before anything is saved.
5. **Save.** The page says first which files will be made and where.

### What an extra belongs to

| Belongs to | Example |
| --- | --- |
| A film | The trailer of *The Kettle Lighthouse* |
| One episode | Deleted scenes of season 1, episode 3 |
| A season | The bloopers of season 2 |
| The whole show | A film about how the show was made |

It can be changed at any time, also for many at once.

**One item can be several things at once.** What it belongs to, whether it is an extra, and whether it is an official special are three separate choices, and none of them undoes another:

| Item | An extra of | Official special | Shown |
| --- | --- | --- | --- |
| Before the Harbor, a short prologue | Season 2, episode 1 | `S00E01` | With that episode, and among the Specials |
| The Winter Boat, a holiday special | Season 1 | `S00E04` | With that season, and among the Specials |
| Bloopers | Season 2 | no | With that season only |
| How the show was made | The whole show | no | With the show only |

It may also belong to more than one episode, such as a recap between two of them. The file is there once, however many places show it.

### Official specials

Some extras are also episodes of their own: a holiday special, a pilot that was never shown. Each extra for a show has the choice **Official special**.

- **On**: it also appears in the show's Specials, with a number such as `S00E04`. A special has to have a number, so that everyone can see which one it is.
- **Off**: it stays an extra and never appears among the Specials. This is how every extra starts, unless a provider lists it as a special. Then the page says so and offers to turn it on.

### Specials have a different number at each provider

TMDB, TheTVDB, TVmaze and AniDB don't agree on which specials there are, nor on their order. A media server that asks another provider than the one a file was named by then shows the wrong title. So:

- **Every provider's number is kept**, not only the one in the file name.

  | Special | TheTVDB | TMDB | TVmaze | AniDB |
  | --- | --- | --- | --- | --- |
  | The Winter Boat | S00E04 | S00E02 | a special without a number | S1 |
  | Before the Harbor | S00E01 | not listed | S00E01 | not listed |

- **A person chooses whose order the file names follow**, for each show, with a default in the preferences. The page names the media server that this order suits, as far as that is known.
- **A warning when they differ**: "TMDB calls this S00E02 and TheTVDB S00E04. Your server may show another title." With it comes the choice.
- **A provider that doesn't list it** is shown as "not listed". A person can still give it a free number. It is marked as their own, and it is never taken for a provider's.
- **The ids of the special at each provider** are saved with the numbers. A number can change when a provider sorts its list anew; an id doesn't. When that happens, the page offers to rename, and never does it by itself.
- **Matching is by id, title and date first**, by number last.

### Where it is saved

- For WittyMediaServer: in the `.wittyinfo`, which has a list `extras` already. It still needs three things: which seasons and episodes an extra belongs to, as a list, the mark for an official special, and the number and id at each provider. That is to be a proposal like the others in [proposals](proposals/), and fit with [episode orders by region](proposals/episode-orders-by-region.md).
- For other servers: as files in the places they look in, such as `Season 00` for official specials and an `Extras` or `Trailers` folder for the rest.
- The video itself stays a file. It is far too large to go inside a `.wittyinfo`.

### To find out first

- Which sources may be searched, and which of them allow a download. Many trailers may only be linked to or played from their own site. The page then saves the link, and says so.
- How each media server treats `S00` numbers and the folders for extras today. This has to be tried, not assumed.

## Later

- **A conversion node**: other computers help with converting. See [the proposal](proposals/conversion-nodes.md).
- **WittyMediaPlayer** in place of VLC for the preview.
- **Installers**, beside the portable folder.
