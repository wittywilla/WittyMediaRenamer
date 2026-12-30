<!-- SPDX-License-Identifier: CC0-1.0 -->

# Proposal: chapter lists from online sources

Draft of 29 December 2026, for `.wittyinfo` version 2. Not sent to anyone.

## In short

Several services collect chapter names and parts to skip. For one film or episode there can be three lists that differ: other names, other times, made for another cut. Today a file holds one list, so a program has to choose and throw the rest away. This adds `chapterLists`: any number of lists beside the one that plays, each with its source, license, link, the cut or running time it was made for, its revision, and whether it was verified. It is the same for films and for episodes.

`chapters` and `segments` stay what plays. An older reader notices nothing.

## What is missing today

- **Only one list.** `chapters` "replace the media's own chapters". There is no place for a second list to choose from.
- **No facts about a list.** A single chapter can name a source by `origin.source`, and `record.sources` has its label, link and license. Which revision it was, whether the source had verified it and which running time it was made for has no place.
- **No way to say "this may be for another cut".** A mark without `cut` is on the base cut's clock. A list whose cut isn't known can't be kept honestly.

## What WittyMediaRenamer does today

`crates/wmr-core/src/chapters.rs` asks the services and gets a `Set` from each: source, license, link, how well it fits, a note and the marks. Then `merge` makes one list of them, and `save_witty` writes that. It uses no `x-` words: it fits what it can into fields that exist.

```json
{
  "record": { "sources": [
    { "id": "source1", "kind": "service", "label": "Chapter Service A", "link": { "label": "Chapter Service A", "url": "https://a.example/" }, "license": "ODbL-1.0" },
    { "id": "source2", "kind": "service", "label": "Skip Service B", "link": { "label": "Skip Service B", "url": "https://b.example/" } }
  ] },
  "chapters": [
    { "id": "wmr-chapter1", "start": 0, "title": "The gate", "origin": { "how": "program", "source": "source1" } },
    { "id": "wmr-chapter2", "start": 720.5, "title": "Rain", "origin": { "how": "program", "source": "source1" } }
  ],
  "segments": [
    { "id": "wmr-segment1", "start": 45, "end": 90, "type": "intro", "origin": { "how": "program", "source": "source2", "certainty": 0.9 } }
  ]
}
```

What is lost: every list that wasn't chosen, how well each fits (`Fit`), the note ("Times changed for PAL speed"), and the link to the entry itself, for only the service's front page is known. To choose another list, the services have to be asked again.

## What is asked for

### `chapterLists`, at the top level

Only in a file with `scope` `item`, as for `chapters`. At most 20.

| Field | What it is |
| --- | --- |
| `id` (required) | Its id. |
| `label` | What to call it. |
| `source` | A source in `record.sources`. |
| `license` | The license of this list, an SPDX id where there is one. Left out: the source's. |
| `link` | This very list at its source. |
| `attribution` | The words the source wants shown with it. |
| `language` | The language of its titles. |
| `cut` | The cut whose clock its times are on. |
| `duration` | The running time it was made for, in seconds. |
| `revision` | The source's own number or name for this state of the list. |
| `updated` | When the source last changed it. |
| `fetched` | When it was taken from the source. |
| `verified` | Whether the source says that this revision was verified. Left out: not said. |
| `origin` | Who or what put it here. `how: "checked"` when a person looked at it against this video. |
| `note` | Free text. |
| `chapters` | Its chapters, as at the top level. |
| `segments` | Its parts to skip, as at the top level. |

A list has at least one of `chapters` and `segments`.

### `chaptersFrom`, at the top level

The `id` of the list that `chapters` was taken from. It lets an editor show which one is chosen. Segments may come from several lists, so they keep saying it one by one, by `origin.source`.

### Rules

1. **What plays is `chapters` and `segments`, never a list.** Choosing a list copies its entries there, with new ids, and sets `chaptersFrom`. The list stays as it was.
2. **`chaptersFrom` goes when it is no longer true.** A person who changes the chosen chapters by hand removes it. Their work is then theirs.
3. **A list's times are on the clock of its `cut`.** This differs from single marks: a list without `cut` is *not* taken to be on the base cut. Its cut isn't known.
4. **With only a `duration`**, a reader compares it with the cuts by the usual tolerance. If one fits, it may offer the list for that cut (`length-only`, certainty 0.5: only when a person says yes).
5. **With neither**, the fit is `unchecked`. A list is then for looking at. It may be used after a person has checked it.
6. **`verified` is what the source says, `origin.how: "checked"` is what a person here says.** Neither stands for the other. A list verified for another cut is still wrong for this one.
7. **A newer revision replaces an older one from the same source**, unless a person changed or checked it. Then both stay, and the person is asked.
8. **License and attribution stay with the list** when it is copied, exported or shared. When its entries become `chapters`, `origin.source` names the source.
9. **Nothing is fetched because a file says so.** `link` is for a person to press.

## Examples

A film with two cuts and three lists. The first is chosen. The second is for the longer cut. The third gives neither a cut nor a running time.

```json
{
  "format": "wittyinfo",
  "version": 2,
  "scope": "item",
  "language": "en",
  "work": { "kind": "film", "title": "Lantern Hill", "year": 2031 },
  "cuts": [
    { "id": "cinema", "kind": "cinema", "duration": 6312.48 },
    { "id": "directors", "kind": "directors", "duration": 6912.48, "pieces": [
      { "start": 0, "end": 3000, "baseStart": 0 },
      { "start": 3600, "end": 6912.48, "baseStart": 3000 } ] }
  ],
  "record": {
    "updated": "2031-05-04T10:00:00Z",
    "sources": [
      { "id": "source1", "kind": "service", "label": "Chapter Service A", "link": { "url": "https://a.example/" }, "license": "ODbL-1.0" },
      { "id": "source2", "kind": "service", "label": "Disc Names C", "link": { "url": "https://c.example/" }, "license": "MIT" }
    ]
  },
  "chapters": [
    { "id": "c1", "start": 0, "title": "The gate", "origin": { "how": "checked", "source": "source1" } },
    { "id": "c2", "start": 720.5, "title": "Rain", "origin": { "how": "checked", "source": "source1" } }
  ],
  "chaptersFrom": "list1",
  "chapterLists": [
    {
      "id": "list1", "label": "Cinema cut, English", "source": "source1", "license": "ODbL-1.0",
      "link": { "label": "Chapter Service A", "url": "https://a.example/lists/1041" },
      "attribution": "Contains data from Chapter Service A, available under the ODbL.",
      "language": "en", "cut": "cinema", "duration": 6312.5, "revision": "7", "updated": "2031-04-30T08:12:00Z", "fetched": "2031-05-04T10:00:00Z",
      "verified": true, "origin": { "how": "checked" },
      "chapters": [ { "id": "list1-c1", "start": 0, "title": "The gate" }, { "id": "list1-c2", "start": 720.5, "title": "Rain" } ],
      "segments": [ { "id": "list1-s1", "type": "credits", "start": 6130, "end": 6250 } ]
    },
    {
      "id": "list2", "label": "Director's cut", "source": "source1",
      "link": { "url": "https://a.example/lists/1188" },
      "language": "en", "cut": "directors", "duration": 6912.5, "revision": "2", "fetched": "2031-05-04T10:00:00Z",
      "verified": false, "origin": { "how": "program" },
      "chapters": [ { "id": "list2-c1", "start": 0, "title": "The gate" }, { "id": "list2-c2", "start": 3010, "title": "The lost letter" } ]
    },
    {
      "id": "list3", "label": "Names from a disc", "source": "source2", "language": "de",
      "fetched": "2031-05-04T10:00:00Z", "origin": { "how": "program" }, "note": "The source doesn't say which cut the disc has.",
      "chapters": [ { "id": "list3-c1", "start": 0, "title": "Das Tor" }, { "id": "list3-c2", "start": 721, "title": "Regen" } ]
    }
  ]
}
```

An episode with two lists of parts to skip. The second was made for a broadcast that is 21 seconds longer, so it isn't used:

```json
{
  "format": "wittyinfo",
  "version": 2,
  "scope": "item",
  "work": { "kind": "episode", "title": "Salt", "season": 1, "episode": 4, "partOf": { "kind": "show", "title": "The Kettle Lighthouse", "year": 2031 } },
  "cuts": [ { "id": "base", "duration": 1421.4 } ],
  "record": { "sources": [
    { "id": "source1", "kind": "service", "label": "Skip Service B", "link": { "url": "https://b.example/" } },
    { "id": "source2", "kind": "service", "label": "Skip Service D", "link": { "url": "https://d.example/" }, "license": "CC-BY-NC-SA-4.0" }
  ] },
  "segments": [ { "id": "s1", "type": "intro", "start": 62, "end": 151.5, "origin": { "how": "program", "source": "source1", "certainty": 0.9 } } ],
  "chapterLists": [
    { "id": "list1", "source": "source1", "cut": "base", "duration": 1421.4, "revision": "2031-03-01", "verified": true, "origin": { "how": "program" },
      "segments": [ { "id": "list1-s1", "type": "intro", "start": 62, "end": 151.5 } ] },
    { "id": "list2", "source": "source2", "duration": 1442.4, "verified": false, "origin": { "how": "program" },
      "segments": [ { "id": "list2-s1", "type": "intro", "start": 83, "end": 172.5 } ] }
  ]
}
```

## How today's data maps

| In `chapters.rs` | With this |
| --- | --- |
| a `Set` that `merge` leaves out | a list in `chapterLists` |
| the `Set` that gives the chapters | a list too, and `chaptersFrom` names it |
| `Set.source`, `Set.license` | `record.sources`, and `source` and `license` of the list |
| `Set.link` (the service's front page) | `record.sources[].link`. The list's own `link` where the service has an address for each entry |
| `Fit::Exact` | `cut`: the list was made from this file |
| `Fit::Runtime` | `cut` and `duration` |
| `Fit::Title` | neither, or `duration` alone if the service gives one |
| `Set.note` | `note` |
| `Mark.certainty` | `origin.certainty` of the entry, as now |
| the services' revision and verified marks, where they have them. Not read today | `revision`, `updated`, `verified` |
| `origin.how: "program"` | the same. `checked` once a person has confirmed it |

## Compatibility

- **Older readers** ignore `chapterLists` and `chaptersFrom` and keep them (container-2.md, section 6). They play `chapters` and `segments` as before. `version` stays 2.
- **Newer readers, older files**: there are no lists, and nothing else changes.
- **An older program that edits `chapters`** leaves a `chaptersFrom` that is no longer true. So a reader treats it as a hint: if the titles and times differ from the list, it says "Based on".
- **An older program that shares a file** doesn't know that a list can have a license of its own. This is the one weak place, for it would pass a list on whatever its license says. Until programs know the rule, writers should leave lists that may not be shared freely out of files meant for others.
- **Limits**: 20 lists, and in each the usual 2,000 chapters and 1,000 segments. The 2 MB and the 50,000 entries for the whole manifest hold as before.

## Text to change

### wittyinfo-2.md, "Where it lies"

Replace

> Season and show files hold no `cuts`, `chapters`, `filters`, `safety` or `disc`.

with

> Season and show files hold no `cuts`, `chapters`, `chapterLists`, `filters`, `safety` or `disc`.

### wittyinfo-2.md, "Top level"

After the row `chapters`, add

> | `chapterLists` | Other lists of chapters and parts to skip, from online sources. None of them plays by itself. | kept |
> | `chaptersFrom` | The list `chapters` was taken from. A hint. | kept |

### wittyinfo-2.md, a new part after "Chapters"

> ### Chapter lists
>
> Lists to choose from, each from one source. What plays is always `chapters` and `segments`.
>
> | Field | What it is | Status |
> | --- | --- | --- |
> | `id` (required) | Its id. | kept |
> | `label` | What to call it. | kept |
> | `source` | A source in `record.sources`. | kept |
> | `license` | Its licence, an SPDX id where there is one. Left out: the source's. | kept |
> | `link` | This very list at its source. | kept |
> | `attribution` | The words the source wants shown with it. | kept |
> | `language` | The language of its titles. | kept |
> | `cut` | The cut whose clock its times are on. Left out: not known. | kept |
> | `duration` | The running time it was made for. | kept |
> | `revision` | The source's own number or name for this state of it. | kept |
> | `updated` | When the source last changed it. | kept |
> | `fetched` | When it was taken from the source. | kept |
> | `verified` | Whether the source says this revision was verified. | kept |
> | `origin` | Who or what put it here. `checked`: a person compared it with this video. | kept |
> | `note` | Free text. | kept |
> | `chapters` | Its chapters. | kept |
> | `segments` | Its parts to skip. | kept |
>
> - A list has `chapters`, `segments` or both. Its entries have no `cut` of their own.
> - A list without `cut` is not on the base cut's clock: its cut isn't known. With a `duration` that fits a cut it is `length-only`, without one `unchecked`. Both are used only when a person says yes.
> - Choosing a list copies its entries into `chapters` or `segments` with new ids and `origin.source`, and sets `chaptersFrom`. Changing them by hand afterwards removes `chaptersFrom`.
> - A newer revision replaces an older one of the same source, unless a person changed or checked it.

### container-2.md, "cuts"

After "All times in the file are on its clock, unless an entry names another cut in `cut`.", add

> The lists in `chapterLists` are the exception: their times are on the clock of the list's own `cut`, and without one it isn't known.

### container-2.md, "record"

Replace

> Pictures, clips, subtitles, lyrics and texts have a `license` and `source` of their own

with

> Pictures, clips, subtitles, lyrics, texts and chapter lists have a `license` and `source` of their own

### container-2.md, "Merging two files"

After rule 10, add

> 11. Chapter lists are the same if `source` and `link` agree, or `source` and `cut` where there is no `link`. The later `revision` by `updated` stays. One a person checked is never replaced without asking.

### container-2.md, "Privacy", in what the copy to share leaves out

Replace

> - pictures, clips, subtitles, lyrics and texts without a free licence, unless ticked.

with

> - pictures, clips, subtitles, lyrics, texts and chapter lists without a free licence, unless ticked.

A free licence that asks for something keeps doing so. For a list under the ODbL or a CC BY licence, `license`, `source` and `attribution` go with it.

### wittyinfo-2.schema.json

In `properties`, add

```json
{
  "chapterLists": { "type": "array", "items": { "$ref": "#/$defs/chapterList" }, "maxItems": 20, "description": "Other lists of chapters and parts to skip, from online sources.", "x-status": "kept" },
  "chaptersFrom": { "$ref": "#/$defs/id", "description": "The list `chapters` was taken from.", "x-status": "kept" }
}
```

In `$defs`, add

```json
{
  "chapterList": {
    "type": "object",
    "description": "A list of chapters and parts to skip from one source. It doesn't play by itself.",
    "properties": {
      "id": { "$ref": "#/$defs/id", "description": "Its id.", "x-status": "kept" },
      "label": { "$ref": "#/$defs/text", "description": "What to call it.", "x-status": "kept" },
      "source": { "$ref": "#/$defs/id", "description": "A source in `record.sources`.", "x-status": "kept" },
      "license": { "$ref": "#/$defs/text", "description": "Its licence, an SPDX id where there is one. Left out: the source's.", "x-status": "kept" },
      "link": { "$ref": "#/$defs/link", "description": "This very list at its source.", "x-status": "kept" },
      "attribution": { "$ref": "#/$defs/text", "description": "The words the source wants shown with it.", "x-status": "kept" },
      "language": { "$ref": "#/$defs/language", "description": "The language of its titles.", "x-status": "kept" },
      "cut": { "$ref": "#/$defs/id", "description": "The cut whose clock its times are on. Left out: not known.", "x-status": "kept" },
      "duration": { "type": "number", "minimum": 0.001, "maximum": 604800, "description": "The running time it was made for.", "x-status": "kept" },
      "revision": { "$ref": "#/$defs/text", "description": "The source's own number or name for this state of it.", "x-status": "kept" },
      "updated": { "$ref": "#/$defs/moment", "description": "When the source last changed it.", "x-status": "kept" },
      "fetched": { "$ref": "#/$defs/moment", "description": "When it was taken from the source.", "x-status": "kept" },
      "verified": { "type": "boolean", "description": "Whether the source says this revision was verified.", "x-status": "kept" },
      "origin": { "$ref": "#/$defs/origin", "description": "Who or what put it here.", "x-status": "kept" },
      "note": { "$ref": "#/$defs/longText", "description": "Free text.", "x-status": "kept" },
      "chapters": { "type": "array", "items": { "$ref": "#/$defs/chapter" }, "maxItems": 2000, "description": "Its chapters.", "x-status": "kept" },
      "segments": { "type": "array", "items": { "$ref": "#/$defs/segment" }, "maxItems": 1000, "description": "Its parts to skip.", "x-status": "kept" }
    },
    "required": ["id"]
  }
}
```

### The crate `witty-format`

`cut` and `share` in `crates/witty-format` have to know the new list: `cut` must leave its times alone, and `share` must look at each list's license. `check` has the names of the fields that point at an id (`REFS`); `chaptersFrom` joins them.

## Left open

- Whether `disc.titles[]` should have `chapterLists` too. A disc's own names already have a place there, by chapter number.
- Whether a very long list should go into a member under `data/`, as lyrics do. The limits above make it unnecessary for now.
