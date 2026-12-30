<!-- SPDX-License-Identifier: CC0-1.0 -->

# Proposal: seek previews

Draft of 29 December 2026, for `.wittyinfo` version 2. Not sent to anyone.

## In short

Seek previews are the small pictures a player shows while someone drags along the time bar. Jellyfin calls them trickplay and keeps many of them on one large JPEG, a sheet. This adds `seekPreviews`: one entry for each set of pictures, with their size, how they lie on a sheet, the time between them and where they came from.

The sheets don't go inside the `.wittyinfo`. They lie in one folder beside the video, named after it: `Lantern Hill (2031).wittyseek`. Jellyfin's sheets are copied there byte for byte under new names, so nothing is lost.

## What is missing today

- **No place for them.** The format says nothing about seek previews, and neither does WittyMediaServer.
- **Chapters come near, but don't fit.** `chapters[].thumbnailAt` gives a moment to picture a chapter by, and `chapters[].picture` names one picture. Both are for a few chosen moments, not for one every ten seconds.
- **`beside` doesn't fit either.** It names one plain file in the same folder. A film can have dozens of sheets, or hundreds of single pictures.
- **They are too big to go inside.** A `.wittyinfo` holds at most 64 MB and 512 members, and it is meant to be small enough to pass around.

## What WittyMediaRenamer does today

Nothing. It doesn't read, move or write seek previews. If it renames a video, a Jellyfin folder beside it keeps the old name, and Jellyfin no longer finds it.

## What is asked for

### The folder

| Part | Rule |
| --- | --- |
| Where | In the video's own folder. |
| Name | The video's name with `.wittyseek` for its ending. |
| What is in it | Only sheets, with no folders inside. |
| A sheet's name | From `files`, with the number in place of `{number}`. |
| Number | From 1, with at least four digits: `0001`, `0002`. So any program sorts them rightly. |

```text
Lantern Hill (2031).mkv
Lantern Hill (2031).wittyinfo
Lantern Hill (2031).wittyseek/
    320-0001.jpg
    320-0002.jpg
    …
    640-0001.jpg
```

The folder's name isn't in the `.wittyinfo`. It follows from the video's name, as the name of the `.wittyinfo` does. So no file name is given away, a renamed video needs no change inside the file, and a stranger's file can't point at another folder.

### `seekPreviews`, at the top level

Only in a file with `scope` `item`. At most 20 entries, one for each set. Several widths are several entries.

| Field | What it is |
| --- | --- |
| `id` (required) | Its id. |
| `files` (required) | The names of its sheets, with `{number}` once: `320-{number}.jpg`. Endings: `.jpg`, `.png`, `.webp`. |
| `width`, `height` (required) | The size of one picture, in pixels. |
| `columns`, `rows` (required) | How many pictures lie side by side and one below the other on a sheet. Both 1: each file is one picture. |
| `interval` (required) | Seconds from one picture to the next. |
| `intervalFrom` | How the interval is known. Known: `maker` (written down by the program that made the pictures), `runtime` (worked out from the running time), `compared` (checked against the video). |
| `count` (required) | How many real pictures there are, without the empty places on the last sheet. |
| `duration` (required) | The running time of the video they were made from, in seconds. |
| `cut` | The cut they show. Left out: the base cut. |
| `origin` | Who or what put them here. `source` names, say, Jellyfin in `record.sources`. Without a `source`, the program in `by` made them. |
| `note` | Free text. |

### Finding a picture

Pictures are counted from 0, sheets from 1. For the moment `t`:

- picture: `n = floor(t / interval)`, and at most `count - 1`
- sheet: `floor(n / (columns * rows)) + 1`
- place on the sheet: `p = n mod (columns * rows)`; column `p mod columns`, row `floor(p / columns)`

Picture `n` stands for the time from `n * interval` to `(n + 1) * interval`. Which moment inside that time it shows is up to its maker.

### Rules

1. **The sheets are used only if they fit.** `duration` must fit the video by the usual tolerance. Otherwise they are set aside: wrong pictures are worse than none.
2. **They belong to one cut.** They aren't moved through `pieces` to another cut, as marks are.
3. **All of an entry's sheets are there, or the entry isn't used.** There are `ceil(count / (columns * rows))` of them. All are `width * columns` by `height * rows` pixels. Only the last may be shorter, by whole rows.
4. **A reader picks the entry that suits the screen.** Between two of the same width it takes the shorter `interval`.
5. **Sheets are read like pictures from a stranger**: ordinary files, not links, and at most 16 MB, 8192 pixels a side and 40 million pixels each, as in `images/`. An entry has at most 10,000 sheets.
6. **The folder is never needed.** Without it, a player shows the time alone.
7. **A chapter without a picture** may borrow the one for its `thumbnailAt`. It is small, so a larger one from the video is better.
8. **They stay at home.** The copy to share leaves out `seekPreviews`, for the pictures aren't in it, and they show somebody else's film.

## Byte for byte, or made anew?

| | Copy Jellyfin's sheets as they are | Make new sheets in one fixed Witty layout |
| --- | --- | --- |
| Quality | Nothing is lost. | JPEG is packed a second time, so a little is lost. PNG avoids that, but the files grow. |
| Work | Copying. | Opening, cutting up and saving every sheet. |
| Checking | Easy: the checksums must be the same. | Hard: "looks the same" has to be measured. |
| Going back to Jellyfin | Possible: rename the files. | Not the same files. |
| Cost to the reader | It has to respect `columns` and `rows`. | It could assume one layout. |

**Recommended: copy byte for byte, and change only the names.** The fields describe any grid, so a fixed layout gains almost nothing. When Witty makes previews itself, it can use Jellyfin's defaults: 320 pixels wide, 10 by 10, every 10 seconds.

The sheets are not left in Jellyfin's own folder, for Jellyfin looks after that one. It removes folders in it that it doesn't expect, and in some settings the whole folder.

## Reading Jellyfin's layout

Checked in Jellyfin's source, version 12.4 and the main branch, on 29 December 2026.

| Question | Answer |
| --- | --- |
| Since when | Previews since 10.9.0. Saving them beside the video since 10.10.0, not 10.9. |
| Beside the video | `<video name>.trickplay/<width> - <columns>x<rows>/<number>.jpg`, such as `320 - 10x10/0.jpg` |
| Otherwise | In its data folder: `<trickplay folder>/<first two characters of the item's id>/<item's id>/`, with the same folders inside |
| Numbers | From 0, without leading zeros. They must be sorted as numbers, or `10` comes before `2`. |
| Other files | Perhaps an empty `.jellyfin-trickplay`. It is passed over. |
| Height of a picture | Not in the name: the first sheet's height divided by the rows |
| Last sheet | Filled up to the full grid with black. So its size doesn't say how many pictures are real. |
| Interval and count | Only in the database (`Interval` in milliseconds, `ThumbnailCount`). Jellyfin's interface gives both with an item, as `Trickplay`. |

### How sure is the interval?

**Asked from Jellyfin**, it is usually right, but not always. If Jellyfin found the sheets lying there and didn't make them itself, its own entry is a guess:

- From version 12.0 it works the interval out from the running time, as below.
- When it takes in sheets that match its settings, it can write down the interval set at that time, and the number of *files* as the number of pictures.

So the answer is tested: `round(duration / interval)` should be `count`, give or take one, and `count` must need exactly as many sheets as there are. That finds the wrong count. It doesn't find every wrong interval.

**Worked out from the running time**, it is a range. With `s` sheets of `g` places each:

- shortest: `duration / (s * g)`, and never under 1 second
- longest: `duration / ((s - 1) * g + 1)`

| Running time | Sheets of 10 by 10 | The interval lies between | Whole seconds in it |
| --- | --- | --- | --- |
| 1 h 45 min | 7 | 9.02 and 10.50 s | 10 |
| 45 min | 3 | 9.00 and 13.43 s | 9 to 13 |
| 23 min 41 s | 2 | 7.11 and 14.07 s | 8 to 14 |
| 10 min | 1 | 6 and 600 s | nearly all |

So for a long film it is nearly certain, if the interval was whole seconds. For an episode it is a guess. 10 seconds is Jellyfin's default, so it is the likely one wherever it lies in the range, but no more than that.

**Counting the black places at the end of the last sheet** narrows it a lot: 142 pictures in 1421.4 seconds leave only 9.97 to 10.05. But a film that ends in black has black pictures of its own, and they look the same. So this supports a guess and doesn't prove it.

**Comparing with the video settles it.** Take a few pictures late in the film, where a wrong interval is furthest off, and compare each with the video at that time. If they agree there, the interval is right. FFmpeg puts a picture near the middle of its stretch: with 10 seconds, the first shows about second 5. This was measured with FFmpeg's `fps` filter, which Jellyfin uses, on a made-up video with a steady frame rate. Jellyfin itself was not run. With "key frames only", or a changing frame rate, pictures can lie some seconds off.

| How it is known | `intervalFrom` | `origin.certainty` |
| --- | --- | --- |
| Compared with the video, and it agrees | `compared` | 1 |
| From Jellyfin, and the count agrees | `maker` | 0.9 |
| Worked out, one whole second possible | `runtime` | 0.8 |
| Worked out, several possible | `runtime` | 0.5 |

As everywhere, below 0.8 they are used only when a person says yes. The numbers are a start and haven't been measured.

## Plex and Emby: BIF files

**The fields fit. The file doesn't.** A BIF is one file with single pictures one after another, and a table with the time of each. It is Roku's format. What follows is from two open programs that read it, for Roku's own page couldn't be read.

| In the BIF file | With this |
| --- | --- |
| Number of images | `count` |
| Time unit in milliseconds (0 means 1000), times the numbers in the table | `interval`, with `intervalFrom: "maker"` |
| Each picture | One file, copied byte for byte, with `columns` and `rows` 1 |
| Size | Not in the header. Read from the first picture. |

- The table could hold uneven times. Such a file doesn't fit and is left alone. The first time must be 0.
- One file for each picture means about 630 files for a film of 1 h 45 min. Putting them on sheets makes fewer files, but packs the JPEGs a second time. Recommended: keep single files on import.
- **Emby** can keep them beside the video, as `<video name>-320-10.bif`: 320 pixels wide, every 10 seconds. That naming is from its forum, not from its documentation. What the file itself says goes first.
- **Plex** keeps them in its own data folder. By its forum (2018) it reads none from beside the video. So they can be read from there, but never removed: the folder is Plex's.

## Converting safely

Nothing is removed unless a person asked for it, and then only at the very end.

1. **Look first.** Read the layout, count the sheets, open each one and check its size. If a number is missing or a size is wrong, stop.
2. **Check the space.** For a while both sets exist.
3. **Write into a new folder** beside the video, `<video name>.wittyseek.making`. Copy; don't move or link.
4. **Check the copies.** Read each back from the disk. Its SHA-256 must be that of the original. There must be as many as before.
5. **Put them in place.** Rename the folder to `.wittyseek`. If one is there already, add the new sheets to it and never overwrite one.
6. **Write the `.wittyinfo`** in the usual safe way, read it again, and find the first, a middle and the last picture through it.
7. **Only now may the originals go**, and only if all of this is true:
   - the person chose it for this run, having seen how many files and how much space it is about
   - `intervalFrom` is `compared`, or a person looked at the pictures and said they are right
   - the originals haven't changed since step 1
   - they lie beside the video, not in another program's data folder
8. **Remove only what was copied**, file by file, to the bin where there is one. Then a folder, if it is empty. An unknown file stays, and so does its folder.

If anything fails, the originals stay as they were, and only the unfinished `.making` folder is removed.

The person is told what removing means: Jellyfin then has no previews for this video. If it is set to make them, it makes them again, and the space isn't saved. So "keep both" is the default.

## Examples

A film with two widths. The first was copied from Jellyfin, the second made by Witty:

```json
{
  "format": "wittyinfo",
  "version": 2,
  "scope": "item",
  "work": { "kind": "film", "title": "Lantern Hill", "year": 2031 },
  "cuts": [ { "id": "cinema", "kind": "cinema", "duration": 6312.48 } ],
  "record": {
    "makers": [ { "id": "witty", "kind": "program", "name": "WittyMediaServer" } ],
    "sources": [ { "id": "jellyfin", "kind": "file", "label": "Jellyfin" } ]
  },
  "chapters": [ { "id": "c1", "start": 0, "title": "The gate" }, { "id": "c2", "start": 720.5, "title": "Rain", "thumbnailAt": 725 } ],
  "seekPreviews": [
    {
      "id": "seek320", "files": "320-{number}.jpg", "width": 320, "height": 180, "columns": 10, "rows": 10,
      "interval": 10, "intervalFrom": "compared", "count": 631, "duration": 6312.48, "cut": "cinema",
      "origin": { "how": "program", "by": "witty", "source": "jellyfin", "certainty": 1, "at": "2031-05-04T10:00:00Z" }
    },
    {
      "id": "seek640", "files": "640-{number}.jpg", "width": 640, "height": 360, "columns": 5, "rows": 5,
      "interval": 5, "intervalFrom": "maker", "count": 1262, "duration": 6312.48, "cut": "cinema",
      "origin": { "how": "program", "by": "witty", "at": "2031-05-04T10:20:00Z" }
    }
  ]
}
```

"Rain" is pictured by second 725. In `seek320` that is picture 72, on sheet `320-0001.jpg`, column 2, row 7, both counted from 0.

An episode whose interval was only worked out. It isn't used until a person says yes:

```json
{
  "format": "wittyinfo",
  "version": 2,
  "scope": "item",
  "work": { "kind": "episode", "title": "Salt", "season": 1, "episode": 4, "partOf": { "kind": "show", "title": "The Kettle Lighthouse", "year": 2031 } },
  "cuts": [ { "id": "base", "duration": 1421.4 } ],
  "record": { "sources": [ { "id": "jellyfin", "kind": "file", "label": "Jellyfin" } ] },
  "seekPreviews": [
    {
      "id": "seek320", "files": "320-{number}.jpg", "width": 320, "height": 240, "columns": 10, "rows": 10,
      "interval": 10, "intervalFrom": "runtime", "count": 142, "duration": 1421.4,
      "origin": { "how": "program", "source": "jellyfin", "certainty": 0.5 },
      "note": "2 sheets. Anything from 7.11 to 14.07 seconds is possible; 10 is Jellyfin's default."
    }
  ]
}
```

## How Jellyfin's data maps

| In Jellyfin | With this |
| --- | --- |
| `Width`, or the first number of the folder's name | `width` |
| `Height`, or the sheet's height divided by the rows | `height` |
| `TileWidth`, the number before the `x` | `columns` |
| `TileHeight`, the number after the `x` | `rows` |
| `Interval` in milliseconds | `interval` in seconds |
| `ThumbnailCount` | `count`, once tested |
| `Bandwidth` | left out: it can be worked out from the files |
| `0.jpg`, `1.jpg` | `320-0001.jpg`, `320-0002.jpg` |
| one folder for each width | one entry for each width |

## Compatibility

- **Older readers** ignore `seekPreviews` and keep it (container-2.md, section 6). They don't look into the folder. `version` stays 2.
- **Newer readers, older files**: there are none, and nothing else changes.
- **An older program that renames a video** leaves the folder behind under the old name. The previews are then not found, and nothing worse happens. WittyMediaRenamer would have to rename the folder along with the video.
- **An older program that shares a file** leaves `seekPreviews` in. That gives away only numbers.
- **Other media servers** may look into the folder. Jellyfin passes over `.trickplay` folders by name, but doesn't know `.wittyseek`. This has to be tried out before anything is built.
- **Large sheets**: Jellyfin can be set to make sheets wider than 8192 pixels, such as 10 pictures of 1280. They go over the limit, so they aren't imported and stay where they are.

## Text to change

### wittyinfo-2.md, "Where it lies"

Replace

> Season and show files hold no `cuts`, `chapters`, `filters`, `safety` or `disc`.

with

> Season and show files hold no `cuts`, `chapters`, `seekPreviews`, `filters`, `safety` or `disc`.

### wittyinfo-2.md, "Top level"

After the row `chapters`, add

> | `seekPreviews` | Small pictures for the time bar, in a folder beside the video. | kept |

### wittyinfo-2.md, a new part after "Chapters"

> ### Seek previews
>
> Small pictures to show while someone moves along the time bar. They lie on sheets in a folder beside the video: the video's name with `.wittyseek` for its ending. One entry for each set.
>
> | Field | What it is | Status |
> | --- | --- | --- |
> | `id` (required) | Its id. | kept |
> | `files` (required) | The names of its sheets, with `{number}` once. | kept |
> | `width` (required) | The width of one picture in pixels. | kept |
> | `height` (required) | The height of one picture in pixels. | kept |
> | `columns` (required) | Pictures side by side on a sheet. | kept |
> | `rows` (required) | Pictures one below the other on a sheet. | kept |
> | `interval` (required) | Seconds from one picture to the next. | kept |
> | `intervalFrom` | How the interval is known. Known: `maker`, `runtime`, `compared`. | kept |
> | `count` (required) | How many real pictures there are. | kept |
> | `duration` (required) | The running time of the video they were made from. | kept |
> | `cut` | The cut they show. Left out: the base cut. | kept |
> | `origin` | Who or what put them here. | kept |
> | `note` | Free text. | kept |
>
> - Sheets are numbered from 1, with at least four digits. Pictures run from left to right, then down.
> - Picture `n`, counted from 0, stands for the time from `n * interval` to `(n + 1) * interval`.
> - Places after the last picture are empty. `count` says where they start.
> - They are used only if `duration` fits the video and every sheet is there. They are never moved to another cut.

### container-2.md, "The archive"

After the point about `beside`, add

> - **Seek previews lie in a folder beside the video**: its name with `.wittyseek` for its ending. The file doesn't name the folder. This is the only folder it can mean.

### container-2.md, "Privacy", in what the copy to share leaves out

Replace

> - `notes`, unless ticked,

with

> - `notes`, unless ticked,
> - `seekPreviews`, for the pictures lie outside the file,

### container-2.md, "Reading a stranger's file"

After the point about `beside`, add

> - Seek previews: only plain names that `files` gives, only in the video's own `.wittyseek` folder. The folder and the sheets are ordinary ones, not links. Each sheet has the limits of a member in `images/`, and an entry has at most 10 000. Someone who may not see the video doesn't get its sheets.

### wittyinfo-2.schema.json

In `properties`, add

```json
{
  "seekPreviews": { "type": "array", "items": { "$ref": "#/$defs/seekPreview" }, "maxItems": 20, "description": "Small pictures for the time bar, in a folder beside the video.", "x-status": "kept" }
}
```

In `$defs`, add

```json
{
  "seekPreview": {
    "type": "object",
    "description": "One set of small pictures for the time bar.",
    "properties": {
      "id": { "$ref": "#/$defs/id", "description": "Its id.", "x-status": "kept" },
      "files": { "type": "string", "maxLength": 100, "pattern": "^([A-Za-z0-9_][A-Za-z0-9 ._-]*)?\\{number\\}[A-Za-z0-9 ._-]*\\.(jpg|png|webp)$", "description": "The names of its sheets, with `{number}` once.", "x-status": "kept" },
      "width": { "type": "integer", "minimum": 1, "maximum": 8192, "description": "The width of one picture in pixels.", "x-status": "kept" },
      "height": { "type": "integer", "minimum": 1, "maximum": 8192, "description": "The height of one picture in pixels.", "x-status": "kept" },
      "columns": { "type": "integer", "minimum": 1, "maximum": 100, "description": "Pictures side by side on a sheet.", "x-status": "kept" },
      "rows": { "type": "integer", "minimum": 1, "maximum": 100, "description": "Pictures one below the other on a sheet.", "x-status": "kept" },
      "interval": { "type": "number", "minimum": 0.1, "maximum": 604800, "description": "Seconds from one picture to the next.", "x-status": "kept" },
      "intervalFrom": { "$ref": "#/$defs/word", "x-known": ["maker", "runtime", "compared"], "description": "How the interval is known: written down by the maker, worked out from the running time, or compared with the video.", "x-status": "kept" },
      "count": { "type": "integer", "minimum": 1, "maximum": 1000000, "description": "How many real pictures there are.", "x-status": "kept" },
      "duration": { "type": "number", "minimum": 0.001, "maximum": 604800, "description": "The running time of the video they were made from.", "x-status": "kept" },
      "cut": { "$ref": "#/$defs/id", "description": "The cut they show. Left out: the base cut.", "x-status": "kept" },
      "origin": { "$ref": "#/$defs/origin", "description": "Who or what put them here.", "x-status": "kept" },
      "note": { "$ref": "#/$defs/longText", "description": "Free text.", "x-status": "kept" }
    },
    "required": ["id", "files", "width", "height", "columns", "rows", "interval", "count", "duration"]
  }
}
```

### The crate `witty-format`

`cut` must leave out entries of another cut and move none. `share` must drop the list. A new function gives the sheet and the place on it for a moment, so that every program finds the same picture.

## Left open

- **A folder that can't be written to.** A server may then keep the same sheets in its own data folder, under the same names. Where, is up to the server.
- **Discs and disc images.** Jellyfin makes no previews for them. Witty could, one set for each title, but then an entry has to name its title.
- **Checksums in the entry.** They would show a sheet that was swapped or damaged later. For small preview pictures it seems too much.
- **Reading a BIF file where it lies**, without converting it. That would be a second way to keep the same thing.
