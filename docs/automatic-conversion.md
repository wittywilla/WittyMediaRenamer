# Automatic conversion

`crates/wmr-flow` watches folders, decides what to do with each file, and converts with the FFmpeg or HandBrakeCLI on your computer. It has no window code. The window and the command line both use it.

Nothing is done until you turn a recipe on.

## Recipes

A recipe says which files it is for, what to do with them, and when to keep the result. A file gets the first recipe that fits, in your order. Each decision is one sentence, and you can read it without converting anything:

> Would convert with “HEVC, balanced”: H.264 at 25 Mbit/s, over your limit of 8. Expected about 60% smaller

| Part | What it can be |
|---|---|
| Which files | Folder, kind, codec, sound codec, resolution, bitrate, HDR, size, age, length, container, sound language, subtitle language, channels, name. Also "not" and "any of" |
| What to do | Convert with a preset, keep, drop or reorder tracks by language, add stereo, take text subtitles out, change only the container, write details, look for damage |
| When to keep the result | At least so many percent smaller, not larger, passes the damage check, same length, HDR kept |

What isn't known never counts as a yes. A file whose sound has no language isn't taken for English, nor for "not English".

Seven recipes are ready, each with a switch: “Shrink huge videos”, “Fix old formats”, “Tidy up recordings”, “Only my languages”, “Clear sound on small speakers”, “Make copies that play everywhere” and “Look for damage”. The last one fits every file, so put it at the end.

“Name new files” is a switch of its own. Files that arrive after you turn it on are searched for online and renamed when the match is sure. The others stay as they are and are listed with the reason. Files that were there before are left alone. Undo is in the history, as for every rename.

### Recipes from other people

A recipe is a small JSON file. One that you import:

- is off until you turn it on
- can't run a command or a script. There is no such action
- can't choose where files go. Only you do, for each watched folder. It may name a folder inside that one
- can't replace originals. Only you can allow that
- may carry FFmpeg options only from a list of harmless ones, and they do nothing until you have seen them and agreed. Other options need a new yes
- is refused as a whole if anything in it isn't understood

## What happens to your files

1. A new file waits until its size and time stay the same for a while, 30 seconds unless you change it.
2. The original is looked at for damage. A damaged one isn't converted.
3. The result is made in a hidden folder and checked: length, tracks, HDR, size, and whether it plays. A HandBrake preset chooses the tracks itself. If it leaves some out, the result can stand beside the original, but never take its place.
4. Only then is it put in place. No other file is ever written over.

By default the original stays and the result stands beside it. If you allow replacing, the original goes to a hidden folder, `.wmr-held`, for as many days as you choose, with a note of where it belongs. You can put it back until then. It is only deleted once the days are over and its converted file is still there and whole.

A file is known by what is in it, not by its name, so a converted file isn't converted again after you rename it.

### When something goes wrong

| What | What happens |
|---|---|
| The program or computer stops | The job begins anew. If files were being put in place, that is finished |
| The original changes during conversion | The result is thrown away, and the file is decided about again |
| Too little room for the result | It doesn't start. It asks again a minute later |
| The disk fills up during a job | The job stops and waits |
| A job fails | It is tried again after 5, 20 and 80 minutes, then listed as failed |
| The program ends three times on the same file | That file is listed as failed |
| A drive is unplugged | Its files wait. Nothing is forgotten |

## Limits

You set how many jobs run at once, apart for the processor and the video chip, and other limits for times of the day. You can pause after the current file or stop at once.

On a server nobody can say how much room is left, so nothing is converted there until you allow it for that folder.

## How fast it decides

With 50,000 small stand-in files on a Mac's own disk, in a release build, over three runs while other programs were busy too:

| | Time |
|---|---|
| Looking through the folder | 0.6 to 2 seconds |
| Deciding, with seven recipes and a sentence for each file | about 0.5 to 1.1 seconds |
| Deciding again after you change a recipe, and queueing half of them | 4 to 7 seconds |

The first time, FFmpeg's `ffprobe` must also read each file. That took about 50 ms for a tiny clip, so about 40 minutes for 50,000 files one after another. Up to six are read at once, which should bring it to roughly 10 minutes, but a first look at 50,000 real films wasn't measured. It happens once for each file.

## Not covered yet

- Other computers that help convert. See [the proposal](proposals/conversion-nodes.md)
- Recipes with branches, and recipes drawn as a diagram
- Use from a browser. It works in the app and from the command line
- Dolby Vision when re-encoding. Such files are left alone
- HDR10+. It is taken for plain HDR10, so its extra data for each scene is lost when re-encoding. Changing only the container keeps it
- Picture subtitles (PGS, VobSub) in MP4. They are left out, with a note beside the decision
