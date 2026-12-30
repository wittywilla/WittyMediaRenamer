<!-- SPDX-License-Identifier: CC0-1.0 -->

# Proposal: episode orders by region

Draft of 29 December 2026, for `.wittyinfo` version 2. Not sent to anyone.

## In short

A show is often numbered differently in each country. Episodes are swapped, joined, left out or put into other seasons. `orders` can already hold several orders, but it can't say **which region** an order belongs to, or **which number an episode has in it**. This adds both, so a person can sort a show by the American, the Japanese or another order, and a file can keep several.

## What is missing today

An order has `id`, `kind`, `label` and `items`. An item has `season` and `episode`, or a `work`, and a `note`.

1. **No region.** "Japanese order" can only stand in `label`, which is for people. A program can't choose by it.
2. **No number of its own.** The steps give a sequence. They don't say that the third step is called S02E01 there. It can't be worked out from the place in the list either, for a list doesn't show where a season starts.
3. **It isn't said what `season` and `episode` count by.** We take them to be the numbers as first aired, but the text doesn't say so.
4. **An episode's own file doesn't say what its number counts by.** After renaming to a region's order, `work.season` and `work.episode` may be that order's numbers. Someone who reads the file can't tell.

## What WittyMediaRenamer writes today

`witty_show` and `order_kind` in `crates/wmr-core/src/metadata.rs` get by with words of our own and a note:

```json
{
  "orders": [
    { "id": "order1", "kind": "aired", "label": "As first aired", "items": [
      { "season": 1, "episode": 1 }, { "season": 1, "episode": 2 }, { "season": 1, "episode": 3 } ] },
    { "id": "order2", "kind": "x-absolute", "label": "One count across all seasons", "items": [
      { "season": 1, "episode": 1 }, { "season": 1, "episode": 2 }, { "season": 1, "episode": 3 } ] },
    { "id": "order3", "kind": "x-region", "label": "Japan order", "items": [
      { "season": 1, "episode": 2, "note": "S01E01 in this order" },
      { "season": 1, "episode": 1, "note": "S01E02 in this order" },
      { "season": 1, "episode": 3 } ] }
  ]
}
```

The region's code is known when this is written (`Order.region`), and is lost. The number is in a sentence.

## What is asked for

### On an order

| Field | What it is |
| --- | --- |
| `region` | The region whose order this is: two capital letters (ISO 3166-1, such as `US` or `JP`), or three digits for a larger area (UN M.49, such as `419` for Latin America). |
| `language` | The language of the release it belongs to, for an order that goes with a dub and not with a country. |
| `origin` | Who or what says so, as everywhere else. |

New known words for `kind`: `absolute` (one count across all seasons), `regional` (as shown in a region), `production` (as it was made), `broadcast` (another broadcaster's or a streaming service's order). An order of any kind may have a `region`: a Japanese disc release is `disc` with `JP`.

### On an item

| Field | What it is |
| --- | --- |
| `orderSeason` | The season it is in, in this order. |
| `orderEpisode` | The number it has in this order. |
| `part` | Which part of the episode this step is, from 1, when the order splits it. |
| `title` | Its title in this order's region, when it is another one. |
| `released` | When it came out in this order's region. |

`season` and `episode` keep naming the episode **as first aired**. That is the one numbering that ties all orders together. So every order can be turned into every other.

- **Swapped**: only the numbers differ.
- **Joined** (two episodes shown as one): two items with the same `orderSeason` and `orderEpisode`.
- **Split** (one episode shown as two): two items with the same `season` and `episode`, each with its own `orderEpisode` and `part`.
- **Not shown there**: there is no item. A reader lists such episodes after the others, under "Not in this order". It never hides them.
- **One count**: `absolute` has `orderEpisode` and no `orderSeason`.
- **Neither is there**: the numbers are those as first aired.

### On `work`, in an episode's own file

| Field | What it is |
| --- | --- |
| `numbering` | The order `season` and `episode` count by: an object with `kind`, and `region` if it has one. Left out: as first aired. |

It names the order in words and not by an `id`, for an `id` only holds within one file, and the orders are in the show's.

### Who chooses

The file only says which orders there are. The person's choice ("sort by the Japanese order") is a setting of theirs. It stays on the server or in the app, as container-2.md wants under Privacy. A sensible way to choose by itself: the order with the person's region, then `aired`.

## Examples

A show's file, with three orders. In Japan the first two episodes were swapped, and the fourth was shown in two parts. In America the second and third were joined, and the fourth opened a second season.

```json
{
  "format": "wittyinfo",
  "version": 2,
  "scope": "show",
  "language": "en",
  "work": { "kind": "show", "title": "The Kettle Lighthouse", "year": 2031 },
  "record": {
    "updated": "2031-05-04T10:00:00Z",
    "sources": [ { "id": "source1", "kind": "service", "label": "An episode guide", "link": { "url": "https://guide.example/shows/1" }, "license": "CC-BY-SA-4.0" } ]
  },
  "orders": [
    { "id": "order1", "kind": "aired", "label": "As first aired", "items": [
      { "season": 1, "episode": 1 },
      { "season": 1, "episode": 2 },
      { "season": 1, "episode": 3 },
      { "season": 1, "episode": 4 }
    ] },
    { "id": "order2", "kind": "regional", "region": "JP", "label": "Japanese order", "origin": { "how": "program", "source": "source1" }, "items": [
      { "season": 1, "episode": 2, "orderSeason": 1, "orderEpisode": 1, "released": "2031-02-02" },
      { "season": 1, "episode": 1, "orderSeason": 1, "orderEpisode": 2, "released": "2031-02-09" },
      { "season": 1, "episode": 3, "orderSeason": 1, "orderEpisode": 3 },
      { "season": 1, "episode": 4, "orderSeason": 1, "orderEpisode": 4, "part": 1 },
      { "season": 1, "episode": 4, "orderSeason": 1, "orderEpisode": 5, "part": 2 }
    ] },
    { "id": "order3", "kind": "regional", "region": "US", "label": "American order", "origin": { "how": "program", "source": "source1" }, "items": [
      { "season": 1, "episode": 1, "orderSeason": 1, "orderEpisode": 1 },
      { "season": 1, "episode": 2, "orderSeason": 1, "orderEpisode": 2, "title": "The Long Fog" },
      { "season": 1, "episode": 3, "orderSeason": 1, "orderEpisode": 2, "title": "The Long Fog" },
      { "season": 1, "episode": 4, "orderSeason": 2, "orderEpisode": 1 }
    ] }
  ]
}
```

One of its episodes, renamed to the American order. It is the fourth as first aired:

```json
{
  "format": "wittyinfo",
  "version": 2,
  "scope": "item",
  "work": {
    "kind": "episode",
    "title": "Salt",
    "season": 2,
    "episode": 1,
    "numbering": { "kind": "regional", "region": "US" },
    "partOf": { "kind": "show", "title": "The Kettle Lighthouse", "year": 2031 }
  }
}
```

## How today's words map

| WittyMediaRenamer today | With this |
| --- | --- |
| `"kind": "x-absolute"` | `"kind": "absolute"`, and `orderEpisode` on each item |
| `"kind": "x-region"`, the region only in `label` | `"kind": "regional"`, `"region": "JP"` |
| `"kind": "x-other"` for a broadcaster's or streaming order | `"kind": "broadcast"` |
| `"kind": "x-other"` for the order it was made in | `"kind": "production"` |
| `"kind": "x-other"` for anything else, a person's own order too | stays `x-other`: it is known by its `label` |
| `"note": "S01E02 in this order"` | `"orderSeason": 1, "orderEpisode": 2`, no note |
| no note, because the number is the same | the numbers as first aired, as before |

Files written before can be brought over without asking any service, for the note always has the form `SxxEyy in this order`. The region comes back when the order is next looked up. WittyMediaRenamer would do this only in files that no one else worked on.

## Compatibility

- **Older readers.** By container-2.md, section 6, unknown keys and words are ignored and kept. An older reader sees the same steps in the same order, without the numbers.
- **What acts on it today.** Nothing: `orders` and `work` are **kept**. No playback changes, and `version` stays 2.
- **Newer readers, older files.** Without the new fields everything means what it meant.
- **An older program that edits the file** keeps the new fields, as section 6 asks.
- **Size.** A step takes about 70 bytes. The manifest may have 2 MB, so about 25,000 steps fit in all, less than the 50 orders of 5,000 the schema allows. Writers leave out an order that is the same as `aired`, and leave out the numbers where they are the same.

## Text to change

### wittyinfo-2.md, "Extras, orders, trivia"

Replace

> | `kind` (required) | Which. Known: `aired`, `story`, `disc`, `recommended`. | kept |

with

> | `kind` (required) | Which. Known: `aired`, `story`, `disc`, `recommended`, `absolute`, `regional`, `production`, `broadcast`. | kept |
> | `region` | The region whose order it is: two capital letters (ISO 3166-1) or three digits (UN M.49). | kept |
> | `language` | The language of the release it goes with. | kept |
> | `origin` | Who or what says so. | kept |

Replace

> An item of an order has `season` and `episode`, or another `work`, and a `note`.

with

> An item of an order:
>
> | Field | What it is | Status |
> | --- | --- | --- |
> | `season` | The season, as first aired. | kept |
> | `episode` | The episode, as first aired. | kept |
> | `work` | Or another work. | kept |
> | `orderSeason` | The season it is in, in this order. | kept |
> | `orderEpisode` | The number it has in this order. | kept |
> | `part` | Which part of the episode, from 1, when the order splits it. | kept |
> | `title` | Its title in this order, when it is another one. | kept |
> | `released` | When it came out in this order's region. | kept |
> | `note` | Why here. | kept |
>
> - `season` and `episode` are always those as first aired, in every order. They tie the orders together.
> - Without `orderSeason` and `orderEpisode`, the numbers are those as first aired. `absolute` has only `orderEpisode`.
> - Items with the same `orderSeason` and `orderEpisode` are shown as one episode there. An episode may be in several items, each with its `part`.
> - An episode that is in no item is listed after the others, never hidden.
> - Which order a person wants is their setting. It is never in the file.

The sentence about trivia that follows stays as it is.

### container-2.md, "work"

After the row `episode`, add

> | `numbering` | What `season` and `episode` count by: `kind` and `region`, as in a show's `orders`. Left out: as first aired. | kept |

### wittyinfo-2.schema.json

In `$defs.order.properties`, add the four words to the `x-known` of `kind`, and add

```json
{
  "region": { "type": "string", "pattern": "^([A-Z]{2}|[0-9]{3})$", "description": "The region whose order it is: ISO 3166-1, or UN M.49 for a larger area.", "x-status": "kept" },
  "language": { "$ref": "#/$defs/language", "description": "The language of the release it goes with.", "x-status": "kept" },
  "origin": { "$ref": "#/$defs/origin", "description": "Who or what says so.", "x-status": "kept" }
}
```

In `$defs.orderItem.properties`, change the descriptions of `season` and `episode` to "The season, as first aired." and "The episode, as first aired.", and add

```json
{
  "orderSeason": { "type": "integer", "minimum": 0, "maximum": 9999, "description": "The season it is in, in this order.", "x-status": "kept" },
  "orderEpisode": { "type": "integer", "minimum": 0, "maximum": 99999, "description": "The number it has in this order.", "x-status": "kept" },
  "part": { "type": "integer", "minimum": 1, "maximum": 99, "description": "Which part of the episode, when the order splits it.", "x-status": "kept" },
  "title": { "$ref": "#/$defs/text", "description": "Its title in this order, when it is another one.", "x-status": "kept" },
  "released": { "$ref": "#/$defs/day", "description": "When it came out in this order's region.", "x-status": "kept" }
}
```

In `$defs.work.properties`, add

```json
{
  "numbering": {
    "type": "object",
    "description": "What `season` and `episode` count by. Left out: as first aired.",
    "properties": {
      "kind": { "$ref": "#/$defs/word", "x-known": ["aired", "story", "disc", "recommended", "absolute", "regional", "production", "broadcast"], "description": "As in `orders`.", "x-status": "kept" },
      "region": { "type": "string", "pattern": "^([A-Z]{2}|[0-9]{3})$", "description": "As in `orders`.", "x-status": "kept" }
    },
    "x-status": "kept"
  }
}
```

A test compares the parts the two schemas share. `work` may be one of them, so the same goes into `wittyaudio-2.schema.json` if that test asks for it.

## Left open

- Whether `region` should be a list, for an order that several countries share. One is simpler, and an order can be written twice.
- Whether the server should name files on disk and in its apps by the chosen order, or only sort by it.
