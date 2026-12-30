<!-- SPDX-License-Identifier: CC0-1.0 -->

# Proposal: networks, studios, labels and other companies, with their logos

Draft of 29 December 2026, for version 2 of `.wittyinfo`, `.wittyaudio` and `.wittyplay`. Not sent to anyone.

## In short

A film has a studio and a distributor, a show a network, an album a label, a game a developer and a publisher, a video a channel. Version 2 can hold some of their names as plain text, but not what each of them did, their ids or their logos. This adds no new list. It gives `credits` seven new roles and `pictures` one, gives `.wittyplay` the same `people` and `credits` as the other two formats, and adds a mark that says "a person has settled this".

Logos are usually trademarks of their owners. They are kept only to show who made or brought out a work.

## What is missing today

- **No roles for companies.** `people` holds "people and groups", so a studio may stand there. But the known roles in `credits` are all things a single person or a band does.
- **No role for a company's logo.** The picture role `logo` is the title's own logo, and `label` is the picture on a record's label. A studio's logo under either would be shown in the wrong place.
- **Only bare names in `details`.** `.wittyinfo` has `studios`, `.wittyaudio` has `publisher` for "the label or publisher", `.wittyplay` has `publisher` and `developer`. A network, a distributor and a channel have no place at all.
- **`.wittyplay` has no `people` and no `credits`.** So there is nothing an id or a logo could hang on.
- **No way to say that a person has settled a list.** `origins` says it for a single field, and `record.removed` for a single entry with an id. Neither says "this list is finished, add nothing".

## What WittyMediaRenamer does today

`crates/wmr-core/src/companies.rs` asks the services for the companies and their logos, and keeps up to 40 for each title.

| In | What it writes |
| --- | --- |
| `.wittyinfo`, `.wittyaudio` | An entry in `people` with `name`, `ids` and `picture`, and one in `credits` for each thing it did. The role is one of `x-network`, `x-studio`, `x-distributor`, `x-label`, `x-publisher`, `x-developer`, `x-channel`. |
| `.wittyplay` | A list under `extensions`, in `wittymediarenamer.companies`, with `name`, `role` (without `x-`), `ids` and `picture`. |
| all three | The logo as a member `images/companies/<name>.png`, and in `pictures` with the role `x-company`. |
| all three | `edited: true` in `wittymediarenamer.companies`, once a person has changed the list. Services then change nothing. |
| `details` | `publisher` and `developer` of a game, `publisher` of a song or album. `studios` when a person changed the list. |

```json
{
  "format": "wittyinfo",
  "version": 2,
  "scope": "show",
  "work": { "kind": "show", "title": "The Kettle Lighthouse", "year": 2031 },
  "people": [ { "id": "company1", "name": "Harbor TV", "ids": { "tmdb-network": "1000001" } } ],
  "credits": [ { "id": "company-credit1", "person": "company1", "role": "x-network" } ],
  "extensions": { "wittymediarenamer.companies": { "edited": true } }
}
```

This is allowed: words of one tool start with `x-`, and a tool's own data goes under `extensions`. But no other program knows what the words mean. And a copy to share loses `extensions`: a game loses its companies, and every file loses the mark that a person settled the list.

## What is asked for

### Seven roles in `credits`

| `role` | Who |
| --- | --- |
| `network` | The broadcaster or streaming service a show was made for or first shown on. |
| `studio` | The company that made the film, show or video. |
| `distributor` | The company that brought it to cinemas, shops or broadcasters. |
| `label` | The record label. |
| `publisher` | The publisher of a game, a book or music. |
| `developer` | The company that made the game. |
| `channel` | The channel a video was put out on. |

A company is an entry in `people`, once, however many things it did. It has a credit for each of them.

Two optional fields for a credit:

| Field | What it is |
| --- | --- |
| `region` | Where it did that: two capital letters (ISO 3166-1), or three digits for a larger area (UN M.49), as in the other proposals. A film often has another distributor in each country. |
| `version` | Only in `.wittyplay`: the version of the game it did that for. |

### One role in `pictures`

`company`: the logo of a company. The company names it in `people[].picture`. As with `person`, any number is allowed. The usual limit of 32 for a role would be too low for the 40 companies WittyMediaRenamer may write.

### `people` and `credits` in `.wittyplay`

The same definitions and limits as in the other two formats. People belong there too: who wrote the music of a game, for instance. A list only for companies would be a second way to say the same thing.

### `settled`, in `record`

A list of words for the parts of the file that a person has settled. Known: `companies`. Such a part is changed only when a person says so.

It stands in `record`, for that is where the format says who worked on the file, and it stays in a copy to share. It isn't an `origin`, for it also holds for what isn't there. A person who takes out a wrong network doesn't want it back tomorrow, even if nothing is left in the list.

### Ids

New known systems in `ids`: `tmdb-company`, `tmdb-network`, `tvdb-company`, `tvmaze-network`, `musicbrainz-label`. TMDB counts companies and networks each by themselves, so one key wouldn't do. `wikidata` is known already.

### Rules

1. **Companies aren't cast.** A reader that lists people leaves out the credits with these seven roles, and lists them by themselves: "Studio: Lantern Works".
2. **What `details` says is what is shown as text.** `studios`, `publisher` and `developer` stay as they are, and older readers go on using them. A writer that adds companies fills them in where they are empty. If the two differ, `details` is right for the text.
3. **The same company is one entry.** Two are the same if an id of the same system agrees. Without one: if the names agree but for capitals, spaces and punctuation, and no id contradicts it.
4. **A name isn't enough for a logo from elsewhere**, unless it is exactly the same and the entry found is a company of that sort. No logo is better than a wrong one.
5. **With `companies` in `record.settled`** a program neither adds, changes nor removes companies, their credits or their logos by itself. It may show what a service says and offer it.
6. **A person who changes the list** sets the mark. "Ask the services again" takes it away, after asking.
7. **The show's file has the show's companies.** An episode's file has only those that differ for this episode. The album's file goes before a song's in the same way.
8. **Without the picture, the name is shown.** A logo is never the only thing that says who it is.

### Logos

- **They are trademarks.** The names and logos belong to their owners. They are kept only to identify the company that made or brought out the work. A logo in a file doesn't mean that the owner knows of it, supports it or has agreed to it.
- **Shown as they are**: not recoloured, cut or drawn over, and next to the work they belong to. No program uses one as its own sign.
- **`license` is about copyright only.** A plain word in a plain typeface may be free of copyright and still be a trademark. So a free `license` on a logo doesn't make the mark free.
- **Where it comes from** goes into `source`, and its license into `license` if the source says one. WittyMediaRenamer writes neither today. So all of its logos are left out of a copy to share, unless "pictures" is ticked. That is the careful side, and the names stay.
- **One for each company**, about 500 pixels wide, as PNG or WebP with a clear background. Under 2 MB. Drawings (SVG) aren't allowed in these files, so they are turned into pictures first.
- **`alt`** is the company's name, if left out.

This is a plain summary of careful practice, not legal advice.

## Reading today's `x-` words

A file written before this keeps working. A reader that knows the new words treats the old ones like this:

| It finds | It reads |
| --- | --- |
| a credit with `x-network`, `x-studio`, `x-distributor`, `x-label`, `x-publisher`, `x-developer` or `x-channel` | the same role without `x-` |
| a picture with the role `x-company` | `company` |
| `wittymediarenamer.companies`, `edited: true` | `companies` in `record.settled` |
| `wittymediarenamer.companies`, `list`, in a `.wittyplay` | companies in `people` and `credits` |

1. **Only these eight words.** Any other word with `x-` belongs to some tool and stays unknown.
2. **Both spellings of the same credit count once.**
3. **Reading changes nothing in the file.** The new words are written only when the file is saved for another reason, and only for entries the program changes anyway. WittyMediaRenamer may change all of them, for it wrote them.
4. **The list of a game**: each different name becomes an entry in `people`, with its `ids` and `picture`, and each entry of the list a credit. If `people` and `credits` have companies already, they go first and only what is missing is added. If `edited` is `true`, nothing is added to companies that are already there.
5. **Only WittyMediaRenamer removes its key** from `extensions`, once the new fields are saved and read back. Other programs may read it and leave it where it is.
6. **The mark is never lost on the way.** `edited: true` becomes `settled` in the same save. If the list is empty, that is what the person wanted, and it stays empty.

## Examples

A film with a studio, two distributors and one logo. The studio is also one of the distributors:

```json
{
  "format": "wittyinfo",
  "version": 2,
  "scope": "item",
  "language": "en",
  "work": { "kind": "film", "title": "Lantern Hill", "year": 2031 },
  "record": { "sources": [ { "id": "source1", "kind": "service", "label": "Film Service A", "link": { "url": "https://a.example/" } } ], "settled": [ "companies" ] },
  "details": { "title": "Lantern Hill", "studios": [ "Lantern Works" ] },
  "people": [
    { "id": "ada", "name": "Ada Example" },
    { "id": "works", "name": "Lantern Works", "ids": { "tmdb-company": "2000002", "wikidata": "Q3000003" } },
    { "id": "far", "name": "Far Films", "ids": { "tvdb-company": "4000004" } }
  ],
  "credits": [
    { "person": "ada", "role": "director" },
    { "person": "works", "role": "studio" },
    { "person": "works", "role": "distributor", "region": "US" },
    { "person": "far", "role": "distributor", "region": "GB" }
  ]
}
```

With a logo, the file is a ZIP and the picture lies inside. These are the parts that belong together:

```text
"people":   { "id": "works", "name": "Lantern Works", "picture": "works-logo" }
"pictures": { "id": "works-logo", "role": "company", "file": "images/companies/lantern-works.png",
              "alt": "Lantern Works", "source": "source1" }
```

An album with its label and publisher:

```json
{
  "format": "wittyaudio",
  "version": 2,
  "scope": "album",
  "work": { "kind": "album", "title": "Paper Boats", "year": 2031 },
  "details": { "title": "Paper Boats", "artists": [ "The Paper Foxes" ], "publisher": "Small Tide Records" },
  "people": [
    { "id": "tide", "name": "Small Tide Records", "ids": { "musicbrainz-label": "00000000-0000-4000-8000-000000000004" } },
    { "id": "sheets", "name": "Open Harbor Music" }
  ],
  "credits": [ { "person": "tide", "role": "label" }, { "person": "sheets", "role": "publisher" } ]
}
```

A video and its channel:

```json
{
  "format": "wittyinfo",
  "version": 2,
  "scope": "item",
  "work": { "kind": "video", "title": "How we fold paper boats" },
  "people": [ { "id": "harbour", "name": "Small Paper Harbour" } ],
  "credits": [ { "person": "harbour", "role": "channel" } ]
}
```

A game that had another publisher in Japan:

```json
{
  "format": "wittyplay",
  "version": 2,
  "work": { "kind": "game", "title": "Moss Runner", "year": 1994 },
  "versions": [ { "id": "usa", "region": "USA" }, { "id": "japan", "region": "Japan" } ],
  "details": { "title": "Moss Runner", "developer": "Green Step", "publisher": "Bright Cartridge" },
  "people": [
    { "id": "step", "name": "Green Step" },
    { "id": "bright", "name": "Bright Cartridge" },
    { "id": "tsubame", "name": "Tsubame Soft" }
  ],
  "credits": [
    { "person": "step", "role": "developer" },
    { "person": "bright", "role": "publisher", "version": "usa" },
    { "person": "tsubame", "role": "publisher", "region": "JP", "version": "japan" }
  ]
}
```

The same game as WittyMediaRenamer writes it today:

```json
{
  "format": "wittyplay",
  "version": 2,
  "work": { "kind": "game", "title": "Moss Runner", "year": 1994 },
  "details": { "title": "Moss Runner", "developer": "Green Step", "publisher": "Bright Cartridge" },
  "extensions": { "wittymediarenamer.companies": { "edited": true, "list": [
    { "name": "Green Step", "role": "developer" },
    { "name": "Bright Cartridge", "role": "publisher", "ids": { "wikidata": "Q3000004" } }
  ] } }
}
```

## Together with the other proposals

- **Titles in other languages**: a company's name in another language is `translations.<language>.entries.<id>.name`, as for any other entry in `people`. With `people` in `.wittyplay`, the fields `person` in `titles` and `serviceTitles` can be there too. That proposal leaves them out only because `.wittyplay` has no `people`.
- **A video's channel** may stand in two places. `work.partOf` says that the video belongs to it. The credit gives its ids and logo. If the names differ, `work.partOf` is right.
- **Until the format has it**, WittyMediaRenamer goes on as it does today. No other program should start writing the `x-` words.

## Compatibility

- **Older readers** keep the new words, `region`, `version` and `settled`, and don't act on them. An unknown role makes no entry wrong. `version` of the format stays 2.
- **Older readers and `.wittyplay`**: `people` and `credits` are unknown keys there. They are ignored and kept.
- **An older reader that lists `people`** may show a studio among the cast. The same happens with today's `x-` roles. WittyMediaServer keeps `people` and `credits` and doesn't use them yet.
- **An older program that asks services** doesn't know `settled`, and may add companies again. Until all know it, that can't be helped.
- **Sharing**: names, ids and the mark stay. A logo without a free `license` is left out, unless ticked. The company then names a picture that isn't there. That is ignored and reported, as everywhere. It would be cleaner to take `picture` out as well.
- **Limits**: 2,000 people and 5,000 credits, as today. 256 pictures in a `.wittyinfo` or `.wittyaudio` and 128 in a `.wittyplay`, all roles together.

## Text to change

### wittyinfo-2.md, "Details"

In the row `role` of a credit, replace

> `guest`, `translator`. | kept |

with

> `guest`, `translator`; for companies `network`, `studio`, `distributor`, `label`, `publisher`, `developer`, `channel`. | kept |

After the row `note` of a credit, add

> | `region` | Where they did that: ISO 3166-1, two letters, or UN M.49, three digits. | kept |

After that table, add

> A company is an entry in `people` too, once, with a credit for each thing it did. Its logo is a picture with the role `company`. Readers list companies apart from the cast. `studios`, `publisher` and `developer` in `details` stay what is shown as text.
>
> The names and logos of companies are usually trademarks of their owners. They are kept only to identify who made or brought out the work, and are shown unchanged. A `license` on a logo is about copyright, not about the trademark.
>
> Files from before have these roles with `x-` in front, and `x-company` for the logo. Readers take them as the same.

### wittyinfo-2.md and wittyaudio-2.md, the role of a picture

In both, replace

> `person`, `chapter`, `title`, `map`.

with

> `person`, `company`, `chapter`, `title`, `map`.

In both, replace

> but any number for `person`, `chapter` and `title`.

with

> but any number for `person`, `company`, `chapter` and `title`.

### wittyplay-2.md, "The file"

After the row `details`, add

> | `people` | People and companies named in the file, as in a `.wittyinfo`. | kept |
> | `credits` | Who did what, as in a `.wittyinfo`. A credit may name a `version`. | kept |

### container-2.md, "record"

After the row `removed`, add

> | `settled` | Parts of the file a person has settled. Programs don't change them by themselves. Known: `companies`. | kept |

### container-2.md, "work"

To the known id systems, add `tmdb-company`, `tmdb-network`, `tvdb-company`, `tvmaze-network` and `musicbrainz-label`.

### container-2.md, "Merging two files"

As the last rule, add

> If one side has a part in `record.settled`, that part is taken from it whole. If both have, ours stays and the difference is shown.

### The three schemas

In `$defs`, `credit`, `properties`, add. `version` stands in `.wittyplay` only.

```json
{
  "region": { "type": "string", "pattern": "^([A-Z]{2}|[0-9]{3})$", "description": "Where they did that: ISO 3166-1, two letters, or UN M.49, three digits.", "x-status": "kept" },
  "version": { "$ref": "#/$defs/id", "description": "The version they did that for.", "x-status": "kept" }
}
```

In `$defs`, `record`, `properties`, add to all three

```json
{ "settled": { "type": "array", "items": { "$ref": "#/$defs/word", "x-known": ["companies"] }, "maxItems": 50, "description": "Parts of the file a person has settled. Programs don't change them by themselves.", "x-status": "kept" } }
```

- The known words of `role` in `credit` get `network`, `studio`, `distributor`, `label`, `publisher`, `developer` and `channel`.
- The known words of `role` in `picture`, and in `art` in `.wittyplay`, get `company`.
- `.wittyplay` gets the definitions `person` and `credit`, and in `properties` `people` and `credits`, as in the other two.
- `art` in `.wittyplay` gets `alt`, as `picture` has it.

### The crate `witty-format`

- The list of picture roles in `edit.rs` gets `company`. The limit `MAX_PICTURES_PER_ROLE` there holds for every role today, also for those the text excepts. It should follow the text.
- One function says whether a role is a company's, with or without `x-`, so that all programs agree.
- `share` takes out a `picture` whose picture was left out.

## Left open

- **Logos for light and dark pages.** Many logos are white or black on a clear background, and vanish on a page of the same colour. For now a reader puts a plain field behind the logo. A second logo for a company would need a field that says which page it suits.
- **Former logos.** A film of 1994 had the logo of its time. The services mark logos by their dates, but one for each company seems enough.
- **Whether `people` should say what sort an entry is**: a person, a group or a company. The roles say it well enough for now.
- **Settling other parts**, such as titles, chapters or pictures. `settled` could name them later, without a new field.
