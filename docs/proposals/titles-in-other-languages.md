<!-- SPDX-License-Identifier: CC0-1.0 -->

# Proposal: titles in other languages, and what each service calls a work

Draft of 29 December 2026, for version 2 of `.wittyinfo`, `.wittyaudio` and `.wittyplay`. Not sent to anyone.

## In short

A film, song or game often has many titles: one for each language, another in Britain than in America, a working title, a short form fans use. Version 2 can hold one title for each language. This extends `translations`, so that a language can also have **further titles**, and so that the show, season or channel an item belongs to can be translated too. It adds the language of the original title, and gives `.wittyplay` the same translations as the other two formats.

It also adds a section of its own, `serviceTitles`: what each metadata service calls the work. TMDB may say one thing and TheTVDB another. Both are kept as they were said, and a person's correction stands beside them and wins.

What is shown stays where it is today, in `translations.<language>.details.title`. The new lists are for finding, matching and choosing.

## What is missing today

- **Only one title for each language.** Aliases, regional titles, festival and working titles and short forms have no place.
- **`originalTitle` has no language.** "The title in its own language" doesn't say which.
- **Some names can't be translated.** `details` has the album, a book or game series and the collection, so those can. The show of an episode is in `work.partOf`, and a translation can't reach it. The season's name has no place at all in an episode's file.
- **People and groups can't be translated.** `translations.<language>.entries` holds text fields by id, but `name` isn't among them. So an artist can't have a name in another script.
- **What a service said is lost.** A file has one title. That TMDB called it something else than TheTVDB has no place, nor which of the two was taken.
- **`.wittyplay` doesn't describe its translations.** The schema only says that `translations` holds objects.

## What version 2 can hold already

This works now, and WittyMediaRenamer can write it without any change to the format:

```json
{
  "format": "wittyinfo",
  "version": 2,
  "scope": "item",
  "language": "en",
  "work": { "kind": "film", "title": "Lantern Hill", "year": 2031 },
  "details": { "title": "Lantern Hill", "originalTitle": "提灯の丘", "collection": "The Lantern Films" },
  "translations": {
    "de": { "details": { "title": "Laternenberg", "collection": "Die Laternenfilme" } },
    "ja": { "details": { "title": "提灯の丘" } },
    "ja-Latn": { "details": { "title": "Chōchin no Oka" } }
  }
}
```

Two things to mind when writing it, both seen in `translation_for` in `crates/witty-format/src/info.rs`:

- **Give `language`.** Without it a reader doesn't know that the file's own words are English.
- **Write the plain tag before the longer ones**: `ja` before `ja-Latn`. Someone whose device asks for `ja-JP` gets the first entry whose language is `ja`, whichever that is.

WittyMediaRenamer reads other titles from the services today, but only to compare them with the file's name. Then it drops them. Wikidata also says which language the original title is in, and that is dropped too.

## What is asked for

### `titles`, in a translation

A new list at `translations.<language>.titles`. The language is the one it stands under. At most 200 for each language.

| Field | What it is |
| --- | --- |
| `title` (required) | The title. |
| `id` | Its id. Only needed if something names it. |
| `kind` | What sort. Default `official`. See below. |
| `region` | Where it is used: two capital letters (ISO 3166-1, such as `GB`), or three digits for a larger area (UN M.49, such as `419`). The same as in the proposal on episode orders. |
| `for` | What it names. Default `work`, the file's own work. Known: `work`, `show`, `season`, `album`, `series`, `collection`, `channel`, `podcast`. |
| `person` | A person or group in `people`, if it is their name. Then `for` is left out. |
| `version` | Only in `.wittyplay`: the version of the game that has this title. |
| `origin` | Who or what says so, with its `source`, as everywhere else. |
| `note` | Free text. |

| `kind` | Meaning |
| --- | --- |
| `official` | Used on a release. |
| `alias` | Also known as. |
| `short` | An abbreviation or short form. |
| `working` | Used while it was being made. |
| `festival` | Used at a festival, before the release. |
| `former` | Used earlier and then changed. |
| `search` | Only for finding: common misspellings and the like. Never shown. |

An unknown `kind` counts as `alias`, an unknown `for` is kept and not used.

### `serviceTitles`, at the top level

In all three formats and every `scope`. One entry for what one service calls one thing. At most 100.

| Field | What it is |
| --- | --- |
| `id` | Its id. Only needed if something names it. |
| `service` (required) | Which service: the key its ids have in `work.ids`, such as `tmdb`, `tvdb`, `tvmaze`, `wikidata`, `anilist`, `musicbrainz-recording`, `igdb`. |
| `serviceId` | The id this service has for it. |
| `title` (required) | The title, exactly as the service gave it. |
| `originalTitle` | The original title, exactly as the service gave it. |
| `language` | The language of `title`. Left out: not known. |
| `originalLanguage` | The language of `originalTitle`. |
| `region` | The country, if the service said one. As in `titles`. |
| `for` | What it names, as in `titles`: `show` in an episode's file, `album` in a song's. Default `work`. |
| `person` | Or the person or group in `people` whose name it is. Not in `.wittyplay`. |
| `fetched` | When the service was asked. |
| `source` | A source in `record.sources`, with the service's link and license. |
| `chosen` | `true` if the title shown was taken from here. |
| `correction` | What a person says it should be: `title`, `originalTitle`, `language`, `originalLanguage`, `note`, `at`. Only what differs. |

`service` isn't called `source`, for `source` names an entry in `record.sources` everywhere in these formats. `musicbrainz` alone isn't one of the formats' keys: it has a key for each sort of id, such as `musicbrainz-recording` for a song and `musicbrainz-release-group` for an album.

How it differs from `titles`: `serviceTitles` is a record of who said what, one main title for each service. `titles` is the tidy list of names for the work, whoever they come from. Other names a service gives, its aliases, go into `titles` with `origin.source`.

### `partOf`, in a translation

What the item belongs to, as it is shown in that language.

| Field | What it is |
| --- | --- |
| `title` | The title of what `work.partOf` names: the show, channel, album or podcast. |
| `seasonTitle` | The name of the season. |

### Fields beside it

| Field | Where | What it is |
| --- | --- | --- |
| `originalLanguage` | `details`, in all three formats | The language of `originalTitle`. |
| `seasonTitle` | `work.partOf` | The name of the season, in the file's own language. |
| `name` | `translations.<language>.entries.<id>` | The name of a person or group in `people`. It joins the text fields listed there. |

`work.kind` gets the known word `channel`, for a video channel in `partOf`.

### Where each name goes

| Name of | In the file's own language | In another language | Further names |
| --- | --- | --- | --- |
| film, episode, video, song, game | `details.title` | `translations.<l>.details.title` | `titles` |
| an episode's show | `work.partOf.title` | `translations.<l>.partOf.title` | `titles`, `for: "show"` |
| an episode's season | `work.partOf.seasonTitle` | `translations.<l>.partOf.seasonTitle` | `titles`, `for: "season"` |
| a video's channel | `work.partOf.title`, `kind: "channel"` | `translations.<l>.partOf.title` | `titles`, `for: "channel"` |
| a song's album | `details.album` | `translations.<l>.details.album` | `titles`, `for: "album"` |
| an artist | `people[].name` | `translations.<l>.entries.<id>.name` | `titles`, `person` |
| the artists as shown | `details.artists` | `translations.<l>.details.artists` | none |
| a book's or game's series | `details.series` | `translations.<l>.details.series` | `titles`, `for: "series"` |
| a film's collection | `details.collection` | `translations.<l>.details.collection` | `titles`, `for: "collection"` |

In the file of a show, season, album or artist, that is the work itself. Its names are in `details.title` and `titles` without `for`. An episode's or song's file repeats them only so that it can stand alone. If both are there and differ, the show's or album's own file is right.

### Rules

1. **`titles` is never shown by itself.** What is shown is `details.title`, by the nearest language, as today.
2. **Choosing a title** copies it into `translations.<language>.details.title`, or into `details.title` for the file's own language. The list stays as it was.
3. **What a person set is never replaced.** If `origins` says `person` or `checked` for a title, a program adds what it finds to `titles` and leaves the title alone. A new title from a source replaces only one that a program set.
4. **Further titles in the file's own language** stand under that language too: `translations.en.titles` in an English file. The file must then have `language`. Such an entry has no `details`, so nothing is said twice.
5. **Another language with `titles` or `partOf` also has `details.title`, if a title in it is known.** Today's reader takes one language and stops there. Without a title in it, it shows the file's own and not the reader's second choice. If none is known, the rest is still written, and none is made up.
6. **Regions go in `region`, not in the tag.** `en` with `region: "GB"`, not `en-GB`. The tag may say the script: `ja-Latn` for Japanese in Latin letters, `zh-Hant` for traditional Chinese. In a German file, an `en-GB` entry with only `titles` would hide `en` from readers in Britain.
7. **An unknown language is `und`.** Some sources give only a country. A country isn't a language, so none is guessed: `und` with `region`. Nobody reads in `und`, so it needs no `details.title`.
8. **Matching.** Ids come first. All titles of all languages may be used to match a name, whatever their `kind`. Capitals, width, accents and punctuation don't count. A `short` or `search` title alone is never enough: the year, the length or an id must agree too.
9. **The same title is kept once.** Two are the same if language, `title`, `region`, `for`, `person` and `version` agree. Then the origin with the higher trust stays.
10. **A title that is too long is left out, not cut.** The limit is 200 characters, as for every title. One that is longer makes the checker refuse the whole file.
11. **When there are too many**, `official` ones stay before `alias`, and `search` goes first. One a person set is never dropped.
12. **A game's title for a version** doesn't change what is shown. A reader may offer it when that version is played: "In Japan: …".

### Rules for `serviceTitles`

1. **What a service said stays as it was said.** No program and no person changes `title` or `originalTitle` there. Not even spaces or capitals.
2. **A person's correction stands in `correction` and wins.** Wherever the entry is used, for showing, choosing or matching, each field of `correction` goes before the same field of the entry. The editor shows both: "TMDB says … You changed it to …". Emptying the field removes the correction.
3. **Asking again replaces only that service's entry.** Which one: the same `service`, `for`, `person` and `language`. All other entries stay, and so does `correction`. If the service now says what the correction says, the correction goes, for nothing differs any more.
4. **Another `serviceId` is another work.** Then all entries of that service with the same `for` and `person` are replaced. If one has a correction, the person is asked first.
5. **No answer changes nothing.** If a service can't be reached or finds nothing, its old entry stays, with its old `fetched`.
6. **At most one entry is `chosen`** for each thing (`for` and `person`) and language. Choosing one copies its title, corrected if it is, to where that title is shown. For the work in the file's own language that is `details.title`. The table above has the rest.
7. **`chosen` is a hint.** What is shown is always the shown title. A person who types another title there removes `chosen`. If the two differ, the reader says "Based on TMDB".
8. **Asking again changes the shown title only if** the entry is `chosen`, has no correction for it, and `origins` doesn't say `person` or `checked`.
9. **A person may delete an entry.** With an `id`, `record.removed` remembers it, so a program doesn't bring it back by itself.
10. **Too long or too many**: a title over 200 characters is left out, with its entry. Over 100 entries, the ones asked longest ago go first, but never one that is chosen or corrected.

All of it can be edited by a person: titles by language and `titles` directly, with `origin.how: "person"`, and what services said through `correction`.

## Examples

A film. "Lantern Hill" was called something else in Britain, and had a working title:

```json
{
  "format": "wittyinfo",
  "version": 2,
  "scope": "item",
  "language": "en",
  "work": { "kind": "film", "title": "Lantern Hill", "year": 2031 },
  "record": { "sources": [ { "id": "source1", "kind": "service", "label": "Film Service A", "link": { "url": "https://a.example/" } } ] },
  "details": { "title": "Lantern Hill", "originalTitle": "提灯の丘", "originalLanguage": "ja", "collection": "The Lantern Films" },
  "origins": { "/details/title": { "how": "person" } },
  "translations": {
    "en": { "titles": [
      { "title": "The Hill of Lanterns", "region": "GB", "origin": { "how": "program", "source": "source1" } },
      { "title": "Project Candle", "kind": "working", "origin": { "how": "program", "source": "source1" } },
      { "title": "Lantern Films", "kind": "short", "for": "collection" }
    ] },
    "de": { "details": { "title": "Laternenberg", "collection": "Die Laternenfilme" }, "titles": [
      { "title": "Der Laternenhügel", "region": "AT" },
      { "title": "Das Licht am Berg", "kind": "festival", "note": "Shown under this name in 2030." }
    ] },
    "ja": { "details": { "title": "提灯の丘" } },
    "ja-Latn": { "details": { "title": "Chōchin no Oka" }, "titles": [ { "title": "Chouchin no Oka", "kind": "alias" } ] },
    "und": { "titles": [ { "title": "Lampara Burol", "region": "PH", "origin": { "how": "program", "source": "source1" } } ] }
  }
}
```

An episode, with its show and season:

```json
{
  "format": "wittyinfo",
  "version": 2,
  "scope": "item",
  "language": "en",
  "work": { "kind": "episode", "title": "Salt", "season": 1, "episode": 4,
    "partOf": { "kind": "show", "title": "The Kettle Lighthouse", "year": 2031, "seasonTitle": "The First Winter" } },
  "details": { "title": "Salt" },
  "translations": {
    "en": { "titles": [ { "title": "TKL", "kind": "short", "for": "show" } ] },
    "fr": { "details": { "title": "Le sel" }, "partOf": { "title": "Le Phare à la bouilloire", "seasonTitle": "Le premier hiver" },
      "titles": [ { "title": "Le Phare", "kind": "short", "for": "show" }, { "title": "La Théière du phare", "region": "CA", "for": "show" } ] }
  }
}
```

A video of a channel that has a name in two languages:

```json
{
  "format": "wittyinfo",
  "version": 2,
  "scope": "item",
  "language": "en",
  "work": { "kind": "video", "title": "How we fold paper boats", "partOf": { "kind": "channel", "title": "Small Paper Harbour" } },
  "details": { "title": "How we fold paper boats" },
  "translations": {
    "en": { "titles": [ { "title": "Paper Harbour Crafts", "kind": "former", "for": "channel" } ] },
    "es": { "details": { "title": "Cómo doblamos barcos de papel" }, "partOf": { "title": "Pequeño puerto de papel" } }
  }
}
```

A song. The band's name is translated by its id in `people`:

```json
{
  "format": "wittyaudio",
  "version": 2,
  "scope": "song",
  "language": "ja",
  "work": { "kind": "song", "title": "川の光", "partOf": { "kind": "album", "title": "紙の船" } },
  "details": { "title": "川の光", "originalTitle": "川の光", "originalLanguage": "ja", "artists": [ "紙ぎつね" ], "album": "紙の船" },
  "people": [ { "id": "foxes", "name": "紙ぎつね" } ],
  "credits": [ { "person": "foxes", "role": "performer" } ],
  "translations": {
    "en": {
      "details": { "title": "Light on the River", "artists": [ "The Paper Foxes" ], "album": "Paper Boats" },
      "entries": { "foxes": { "name": "The Paper Foxes" } },
      "titles": [ { "title": "River Light", "kind": "alias" }, { "title": "Paper Foxes", "person": "foxes", "kind": "alias" }, { "title": "Paper Ships", "region": "GB", "for": "album" } ]
    },
    "ja-Latn": { "details": { "title": "Kawa no Hikari", "artists": [ "Kamigitsune" ], "album": "Kami no Fune" }, "entries": { "foxes": { "name": "Kamigitsune" } } }
  }
}
```

A game that was sold under two names:

```json
{
  "format": "wittyplay",
  "version": 2,
  "language": "en",
  "work": { "kind": "game", "title": "Moss Runner", "year": 1994 },
  "versions": [
    { "id": "usa", "label": "American release", "region": "USA", "languages": [ "en" ] },
    { "id": "europe", "label": "European release", "region": "Europe", "languages": [ "en", "de" ] },
    { "id": "japan", "label": "Japanese release", "region": "Japan", "languages": [ "ja" ] }
  ],
  "details": { "title": "Moss Runner", "originalTitle": "コケ走り", "originalLanguage": "ja", "console": "snes", "series": "Moss" },
  "translations": {
    "en": { "titles": [ { "title": "Super Moss", "region": "150", "version": "europe" } ] },
    "ja": { "details": { "title": "コケ走り", "series": "コケ" }, "titles": [ { "title": "コケ走り", "region": "JP", "version": "japan" } ] },
    "ja-Latn": { "details": { "title": "Koke Bashiri" } }
  }
}
```

`region` in a version stays as dump names write it ("USA"). In a title it is a code. `version` ties the two together.

What three services call a film. The person took TMDB's title, and corrected a slip in the one from TheTVDB:

```json
{
  "format": "wittyinfo",
  "version": 2,
  "scope": "item",
  "language": "en",
  "work": { "kind": "film", "title": "Lantern Hill", "year": 2031, "ids": { "tmdb": "1000001", "tvdb": "2000002", "wikidata": "Q3000003" } },
  "details": { "title": "Lantern Hill", "originalTitle": "提灯の丘", "originalLanguage": "ja" },
  "serviceTitles": [
    { "service": "tmdb", "serviceId": "1000001", "title": "Lantern Hill", "originalTitle": "提灯の丘", "language": "en", "originalLanguage": "ja", "fetched": "2031-05-04T10:00:00Z", "chosen": true },
    { "service": "tvdb", "serviceId": "2000002", "title": "Lantern Hil", "language": "en", "fetched": "2031-05-04T10:00:01Z",
      "correction": { "title": "Lantern Hill", "note": "A letter was missing.", "at": "2031-05-04T10:05:00Z" } },
    { "service": "wikidata", "serviceId": "Q3000003", "title": "The Hill of Lanterns", "language": "en", "fetched": "2031-05-04T10:00:02Z" }
  ]
}
```

An episode's file has what they call the episode, and what they call the show:

```json
{
  "format": "wittyinfo",
  "version": 2,
  "scope": "item",
  "language": "en",
  "work": { "kind": "episode", "title": "Salt", "season": 1, "episode": 4, "partOf": { "kind": "show", "title": "The Kettle Lighthouse", "ids": { "tvmaze": "4000004", "anilist": "5000005" } } },
  "details": { "title": "Salt" },
  "serviceTitles": [
    { "service": "tvmaze", "serviceId": "4100041", "title": "Salt", "fetched": "2031-05-04T10:00:00Z", "chosen": true },
    { "service": "tvmaze", "serviceId": "4000004", "for": "show", "title": "The Kettle Lighthouse", "fetched": "2031-05-04T10:00:00Z", "chosen": true },
    { "service": "anilist", "serviceId": "5000005", "for": "show", "title": "Yakan Tōdai", "language": "ja-Latn", "originalTitle": "やかん灯台", "originalLanguage": "ja", "fetched": "2031-05-04T10:00:03Z" }
  ]
}
```

A song and a game work the same way:

```json
{
  "format": "wittyaudio",
  "version": 2,
  "scope": "song",
  "language": "en",
  "work": { "kind": "song", "title": "Light on the River" },
  "details": { "title": "Light on the River", "album": "Paper Boats" },
  "people": [ { "id": "foxes", "name": "The Paper Foxes" } ],
  "serviceTitles": [
    { "service": "musicbrainz-recording", "serviceId": "00000000-0000-4000-8000-000000000001", "title": "Light on the River", "fetched": "2031-05-04T10:00:00Z", "chosen": true },
    { "service": "musicbrainz-release-group", "serviceId": "00000000-0000-4000-8000-000000000002", "for": "album", "title": "Paper Boats", "chosen": true },
    { "service": "musicbrainz-artist", "serviceId": "00000000-0000-4000-8000-000000000003", "person": "foxes", "title": "The Paper Foxes", "chosen": true }
  ]
}
```

```json
{
  "format": "wittyplay",
  "version": 2,
  "language": "en",
  "work": { "kind": "game", "title": "Moss Runner", "year": 1994 },
  "details": { "title": "Moss Runner", "series": "Moss" },
  "serviceTitles": [
    { "service": "igdb", "serviceId": "6000006", "title": "Moss Runner", "fetched": "2031-05-04T10:00:00Z", "chosen": true },
    { "service": "mobygames", "serviceId": "7000007", "title": "Super Moss", "region": "150" }
  ]
}
```

## How the sources map

Looked up in the services' own descriptions on 29 December 2026, but not tried with real searches.

| Source | What it gives | With this |
| --- | --- | --- |
| TMDB, translations | country, language, title | `details.title` of that language. If one language has several countries, one of them, and the others in `titles` with `region` |
| TMDB, alternative titles | country, title, type in free words; no language | `titles` under `und` with `region`. The type goes into `note` unless it is plainly one of the kinds |
| TheTVDB, translations | language, name, whether it is an alias | `details.title`, or `titles` with `alias` |
| TheTVDB, aliases | language, name | `titles` with `alias` |
| TVmaze, other names | country, name; no language | `titles` under `und` with `region` |
| Wikidata, labels and aliases | by language | `details.title`, and `titles` with `alias` |
| Wikidata, title (P1476) | text and language | `originalTitle` and `originalLanguage` |
| MusicBrainz, aliases | name, sort, language or region if known | a name is `alias`, a "search hint" is `search` |
| IGDB, alternative names | name, a comment in free words | `titles` under `und`, with the comment in `note` |
| IGDB, localizations | name, region | `titles` under `und` with `region` |

`und` titles are still found by a search. A person can move one to its language.

## Until the format has it: WittyMediaRenamer's own data

WittyMediaRenamer keeps this under `extensions` for now:

```json
{
  "format": "wittyinfo",
  "version": 2,
  "scope": "item",
  "language": "en",
  "work": { "kind": "episode", "title": "Salt", "season": 1, "episode": 4 },
  "details": { "title": "Salt" },
  "extensions": {
    "wittymediarenamer.names": {
      "services": [
        { "source": "tvmaze", "id": "4100041", "title": "Salt", "original": "", "language": "" },
        { "source": "tvmaze", "id": "4000004", "title": "The Kettle Lighthouse", "original": "", "language": "", "of": "show" }
      ],
      "others": [ { "title": "TKL", "language": "en", "note": "short form", "of": "show" } ]
    }
  }
}
```

**It keeps to the rules.** The key has the form `tool.key`, in small letters. The format doesn't look at what is inside, and every program keeps it. Three things follow from being there:

- **It isn't in a copy to share.** `extensions` is left out as a whole.
- **No other program uses it.** The server shows and finds nothing by it.
- **Nothing checks it.** WittyMediaRenamer has to test lengths, languages and ids itself when it reads it back, for the file may come from a stranger.

**What is missing there**: `fetched`, `chosen` and `correction`. Without `correction`, a person's change overwrites what the service said, and the two can't be told apart later. So these three are best added now, under the same names as here. A program that doesn't have them can't make them up afterwards.

### Moving it over

| In `wittymediarenamer.names` | Becomes |
| --- | --- |
| `services[].source` | `service` |
| `services[].id` | `serviceId` |
| `services[].title` | `title` |
| `services[].original` | `originalTitle` |
| `services[].language` | `language` |
| `services[].of`, `others[].of` | `for`. Left out: the work itself |
| `services[].fetched`, `chosen`, `correction`, if there | the same |
| `others[].title` and `note` | an entry in `translations.<language>.titles`, with `kind: "alias"` |
| `others[].language` | the language it stands under. Left out: `und` |

1. An empty text counts as left out. An entry without a title is passed over.
2. `musicbrainz` as a source becomes `musicbrainz-recording` in a song's file. In other files the sort of id isn't known, so it stays as it is: an unknown word is kept.
3. A missing `fetched` stays missing. The file's own date says nothing about it.
4. A missing `chosen` stays missing too, even if a title is the same as the one shown.
5. What is there in the native fields goes first. An entry with the same `service`, `for` and `language` isn't added again, nor a title that is already in the list.
6. An `alias` never becomes `details.title` by moving.
7. **Only WittyMediaRenamer removes the old key**, once the new fields are saved and read back. Any other program may read it, but leaves it where it is, as with all data of another tool. Because of point 5, it does no harm if both are there.

## Compatibility

- **Older readers** ignore `titles`, `serviceTitles`, `partOf`, `originalLanguage` and `seasonTitle`, and keep them. They show the same title as before, as long as writers follow rules 4 and 6. Where a language has no title of the work (rule 5), they may show the file's own title instead of the reader's second choice. `version` stays 2.
- **Newer readers, older files**: there are no further titles. A missing `originalLanguage` means "not known", not "the file's own".
- **An older program that writes the file** may change `details.title`. The list doesn't depend on it, so nothing becomes wrong.
- **Sharing**: titles stay in the copy to share, and so does what services said. Corrections go along. A title a person typed goes out as well, as `details.title` does today.
- **The summary before sharing** says "words in 4 more languages". It should not count `und`, nor the file's own language.
- **Limits**: 200 languages and 200 titles for each, and 100 entries in `serviceTitles`. The 2 MB and the 50,000 entries for the whole manifest hold as before.

## Text to change

### container-2.md, "work"

Replace

> | `kind` | What it is. Known: `film`, `episode`, `season`, `show`, `video`, `disc`. | kept |

with

> | `kind` | What it is. Known: `film`, `episode`, `season`, `show`, `video`, `disc`, `channel`. | kept |

After the table, add

> `partOf` may also have `seasonTitle`, the name of an episode's season.

Known id systems: after `tvdb`, add `tvmaze` and `anilist`. The text lists neither today.

After the known id systems, add

> ### What services call it
>
> `serviceTitles`, at the top level of every format: what each service calls the work, or what the work belongs to.
>
> | Field | What it is | Status |
> | --- | --- | --- |
> | `id` | Its id. | kept |
> | `service` (required) | Which service, by its key in `ids`. | kept |
> | `serviceId` | Its id there. | kept |
> | `title` (required) | The title as the service gave it. | kept |
> | `originalTitle` | The original title as the service gave it. | kept |
> | `language` | The language of `title`. | kept |
> | `originalLanguage` | The language of `originalTitle`. | kept |
> | `region` | The country the service said. | kept |
> | `for` | What it names, as in further titles (part 7). Default `work`. | kept |
> | `person` | Or the person or group in `people` whose name it is. | kept |
> | `fetched` | When the service was asked. | kept |
> | `source` | A source in `record.sources`. | kept |
> | `chosen` | Whether the title shown was taken from here. A hint. | kept |
> | `correction` | What a person says it should be: `title`, `originalTitle`, `language`, `originalLanguage`, `note`, `at`. | kept |
>
> - What a service said is never changed. A person's `correction` stands beside it and wins, field by field.
> - Asking again replaces only the entry with the same `service`, `for`, `person` and `language`, and keeps its `correction`. No answer changes nothing.
> - One entry at most is `chosen` for each thing and language.

### The tables "Top level" and "The file"

In `wittyinfo-2.md`, `wittyaudio-2.md` and `wittyplay-2.md`, after the row `details`, add

> | `serviceTitles` | What each metadata service calls it. | kept |

### container-2.md, "Languages"

After the paragraph that begins "The nearest language wins", add

> A translation has these parts:
>
> | Field | What it is | Status |
> | --- | --- | --- |
> | `details` | Text fields of `details`, among them the title that is shown. | as the format says |
> | `partOf` | `title` and `seasonTitle` of what the work belongs to. | kept |
> | `entries` | By entry id: the text fields translated. For people, `name`. | as the format says |
> | `titles` | Further titles in this language. Never shown by themselves. | kept |
> | `notes` | The notes. | kept |
>
> A further title:
>
> | Field | What it is | Status |
> | --- | --- | --- |
> | `title` (required) | The title. | kept |
> | `id` | Its id. | kept |
> | `kind` | What sort. Default `official`. Known: `official`, `alias`, `short`, `working`, `festival`, `former`, `search`. | kept |
> | `region` | Where it is used: ISO 3166-1, two letters, or UN M.49, three digits. | kept |
> | `for` | What it names. Default `work`. Known: `work`, `show`, `season`, `album`, `series`, `collection`, `channel`, `podcast`. | kept |
> | `person` | Or the person or group in `people` whose name it is. | kept |
> | `version` | In a `.wittyplay`: the version that has it. | kept |
> | `origin` | Who or what says so. | kept |
> | `note` | Free text. | kept |
>
> - Further titles are for finding, matching and choosing. Choosing one copies it into `details.title` of its language.
> - Further titles in the file's own language stand under that language, without `details`. The file then has `language`.
> - Any other language with `titles` or `partOf` has `details.title` too, if one is known. `und` is an unknown language and needs none.
> - A region goes in `region`, not in the tag. The tag may name the script, as in `ja-Latn`. The plain tag comes before the longer ones.
> - A title a person set or checked is never replaced by a program.

### container-2.md, "Merging two files"

As the last rules, add

> Further titles are the same if language, `title`, `region`, `for`, `person` and `version` agree. The origin with the higher trust stays.
>
> Entries in `serviceTitles` are the same if `service`, `for`, `person` and `language` agree. The later `fetched` stays. A `correction` is never lost: if both have one and they differ, the person is asked.

### wittyinfo-2.md and wittyaudio-2.md, the table of `details`

After this row, which is the same in both

> | `originalTitle` | The title in its own language. | kept |

add

> | `originalLanguage` | The language of `originalTitle`. | kept |

### wittyplay-2.md, "The file"

Replace

> | `translations` | The words in other languages. | kept |

with

> | `translations` | The words in other languages, as in container-2.md, part 7. | kept |

`.wittyplay` has no table for `details` in its text. `originalLanguage` goes into the schema only.

### The three schemas

In `$defs`, add to all three. `version` stands in `.wittyplay` only, and `person` in the other two.

```json
{
  "furtherTitle": {
    "type": "object",
    "description": "One more title in the language it stands under. Never shown by itself.",
    "properties": {
      "title": { "$ref": "#/$defs/text", "description": "The title.", "x-status": "kept" },
      "id": { "$ref": "#/$defs/id", "description": "Its id.", "x-status": "kept" },
      "kind": { "$ref": "#/$defs/word", "x-known": ["official", "alias", "short", "working", "festival", "former", "search"], "description": "What sort. Default `official`.", "x-status": "kept" },
      "region": { "type": "string", "pattern": "^([A-Z]{2}|[0-9]{3})$", "description": "Where it is used: ISO 3166-1, two letters, or UN M.49, three digits.", "x-status": "kept" },
      "for": { "$ref": "#/$defs/word", "x-known": ["work", "show", "season", "album", "series", "collection", "channel", "podcast"], "description": "What it names. Default `work`.", "x-status": "kept" },
      "person": { "$ref": "#/$defs/id", "description": "Or the person or group in `people` whose name it is.", "x-status": "kept" },
      "version": { "$ref": "#/$defs/id", "description": "The version that has it.", "x-status": "kept" },
      "origin": { "$ref": "#/$defs/origin", "description": "Who or what says so.", "x-status": "kept" },
      "note": { "$ref": "#/$defs/longText", "description": "Free text.", "x-status": "kept" }
    },
    "required": ["title"]
  }
}
```

In `properties`, add to all three

```json
{ "serviceTitles": { "type": "array", "items": { "$ref": "#/$defs/serviceTitle" }, "maxItems": 100, "description": "What each metadata service calls it.", "x-status": "kept" } }
```

In `$defs`, add to all three, in `.wittyplay` without `person`

```json
{
  "serviceTitle": {
    "type": "object",
    "description": "What one service calls the work, or what it belongs to.",
    "properties": {
      "id": { "$ref": "#/$defs/id", "description": "Its id.", "x-status": "kept" },
      "service": { "$ref": "#/$defs/word", "description": "Which service, by its key in `ids`.", "x-status": "kept" },
      "serviceId": { "type": "string", "minLength": 1, "maxLength": 200, "description": "Its id there.", "x-status": "kept" },
      "title": { "$ref": "#/$defs/text", "description": "The title as the service gave it.", "x-status": "kept" },
      "originalTitle": { "$ref": "#/$defs/text", "description": "The original title as the service gave it.", "x-status": "kept" },
      "language": { "$ref": "#/$defs/language", "description": "The language of `title`.", "x-status": "kept" },
      "originalLanguage": { "$ref": "#/$defs/language", "description": "The language of `originalTitle`.", "x-status": "kept" },
      "region": { "type": "string", "pattern": "^([A-Z]{2}|[0-9]{3})$", "description": "The country the service said.", "x-status": "kept" },
      "for": { "$ref": "#/$defs/word", "x-known": ["work", "show", "season", "album", "series", "collection", "channel", "podcast"], "description": "What it names. Default `work`.", "x-status": "kept" },
      "person": { "$ref": "#/$defs/id", "description": "Or the person or group in `people` whose name it is.", "x-status": "kept" },
      "fetched": { "$ref": "#/$defs/moment", "description": "When the service was asked.", "x-status": "kept" },
      "source": { "$ref": "#/$defs/id", "description": "A source in `record.sources`.", "x-status": "kept" },
      "chosen": { "type": "boolean", "description": "Whether the title shown was taken from here. A hint.", "x-status": "kept" },
      "correction": {
        "type": "object",
        "description": "What a person says it should be. It wins, field by field.",
        "properties": {
          "title": { "$ref": "#/$defs/text", "description": "The title.", "x-status": "kept" },
          "originalTitle": { "$ref": "#/$defs/text", "description": "The original title.", "x-status": "kept" },
          "language": { "$ref": "#/$defs/language", "description": "The language of `title`.", "x-status": "kept" },
          "originalLanguage": { "$ref": "#/$defs/language", "description": "The language of `originalTitle`.", "x-status": "kept" },
          "note": { "$ref": "#/$defs/longText", "description": "Why.", "x-status": "kept" },
          "at": { "$ref": "#/$defs/moment", "description": "When.", "x-status": "kept" }
        },
        "x-status": "kept"
      }
    },
    "required": ["service", "title"]
  }
}
```

In `$defs`, `translation`, `properties`, add. `.wittyplay` first gets the whole definition `translation` from the other two, and its `translations` becomes the same as theirs.

```json
{
  "partOf": {
    "type": "object",
    "description": "What the work belongs to, in this language.",
    "properties": {
      "title": { "$ref": "#/$defs/text", "description": "Its title.", "x-status": "kept" },
      "seasonTitle": { "$ref": "#/$defs/text", "description": "The name of the season.", "x-status": "kept" }
    },
    "x-status": "kept"
  },
  "titles": { "type": "array", "items": { "$ref": "#/$defs/furtherTitle" }, "maxItems": 200, "description": "Further titles in this language.", "x-status": "kept" }
}
```

In the description of `entries` there, `name` joins the text fields. In `$defs`, `details` (`gameDetails` in `.wittyplay`), `properties`, add

```json
{ "originalLanguage": { "$ref": "#/$defs/language", "description": "The language of `originalTitle`.", "x-status": "kept" } }
```

In `$defs`, `workRef`, `properties`, add

```json
{ "seasonTitle": { "$ref": "#/$defs/text", "description": "The name of the season.", "x-status": "kept" } }
```

`work.kind` gets the known word `channel` in `.wittyinfo`.

### The crate `witty-format`

- `TRANSLATED_FIELDS` in `info.rs` gets `name`.
- `translation_for` takes one language for everything. It should look for each field by itself: the nearest language that has a title gives the title. Then a language with only `titles` or `partOf` hides nothing.
- `summary` in `share.rs` counts languages as said under "Compatibility".
- A new function gives all titles of a file with their language, for searching and matching: the shown ones, `titles` and `serviceTitles`, corrected where a person did.

## Left open

- **When a title was used.** MusicBrainz knows from when to when. For now that goes into `note`.
- **A sort title for each language** is possible already: `translations.<language>.details.sortTitle`. Whether the server should use it is a question for the server.
- **Several languages in one title.** It stands under the language most of it is in.
- **Titles of discs and extras.** They have ids, so `entries` gives them one title for each language. Further titles for them seem too much.
