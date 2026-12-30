<!-- SPDX-License-Identifier: CC0-1.0 -->

# Proposal: conversion nodes

> **Future. None of this is built.** WittyMediaRenamer opens no port for conversion and sends no media to other computers for it. Draft of 29 December 2026.

## In short

A second computer in your home, perhaps one with a better video chip, could take conversion jobs from the first. We call it a node. The computer with the queue is the desk. The desk decides, checks and puts files in place. A node only converts, in a folder of its own.

## What is there already

The queue and the part that converts speak only through plain data, in `crates/wmr-flow/src/hand.rs`. Today both are in one program.

| Step | Data | What it says |
|---|---|---|
| Ask for work | `Worker` → `Ticket` | What I can do; what to do, with the file's facts and the finished plan |
| Still at it | `Beat` → `Answer` | How far I am; go on, or stop and why |
| Hand in | `Outcome` | Made, refused, damaged, changed, failed or stopped |

Three things already hold for a worker elsewhere, and are tested in one program:

- **Leases.** A job belongs to a worker for 90 seconds, and each beat extends that. After silence it goes to someone else. Each lease has a new number, so a late answer counts for nothing.
- **No trust in results.** The desk looks at the result of a worker that isn't its own itself, and never takes its word. It takes only files from that job's folder.
- **Versions.** A worker with another `VERSION` gets no work.

## Pairing

1. You turn nodes on at the desk. It is off otherwise, and then no port is open.
2. The node shows a code of eight signs, valid for five minutes and for five tries.
3. You type it at the desk. Both sides make keys, and use the code to prove to each other that nobody stands between them, with a password-authenticated key exchange such as SPAKE2 from a reviewed library.
4. From then on each knows the other by its key. The code is worth nothing any more.

You can remove a node at the desk at any time. Its running jobs then go back into the queue.

## Encryption

- TLS 1.3, both sides with their own certificate, each pinned at pairing. No outside authority, no unencrypted mode, no "accept anyway".
- Only on the local network at first. Whoever wants more can use a VPN of their own.
- No relay, no account, no service of ours.

## Who trusts whom

| | May | May not |
|---|---|---|
| Node | Read the one file of its job, write in its own folder, say how far it is, hand in a result | See the list of files, the history or the flows; name a path; delete, move or replace anything; ask for a certain file |
| Desk | Hand out a plan of known steps, stop a job | Send a command line, a script or a program; read other files of the node |

The node builds the command line itself, from the plan and its own copy of the list of harmless options. A flow's own options need a yes at the node too.

A node can still do harm in two ways, and you should know both. It sees the films it converts. And it could hand in a wrong picture that passes every check. So pair only computers that are yours, and keep originals for some days.

## Getting the file there

| | Sending it | A shared path |
|---|---|---|
| How | The desk sends the file, the node sends the result back | Both reach the same server or share |
| Good for | Any computer, nothing to set up | Large files on a home server |
| Needs | Room for both files on the node | A table at the node: the desk's folder is this folder here |

Sending is the default. It goes in pieces with a checksum for each and goes on where it broke off. With a shared path, the node compares size and fingerprint before it begins, so a wrong table can't lead to the wrong file. The node reads there and writes only to its own job folder, never beside the original.

## Versions

The two say their `VERSION` first. If it differs, the node gets no work, and both windows say which one to update. Each also says which encoders it really has, after trying them, so a job for a video chip never goes to a node without one. Two FFmpeg versions can give slightly different results, so the history would name the node and its FFmpeg.

## What has to change in the code

- `Ticket.source.path` and `Ticket.work` are paths on the desk. A node needs a job number in their place, and its own folder.
- `Worker.free` says only processor or video chip. It needs the list of encoders.
- `Beat` could carry the speed, so that the desk can guess when a job ends.
- The desk needs limits for each node: how many jobs, at what times.

## In which order

1. A node on the same computer as a program of its own, over a local connection. This proves the split.
2. Pairing and TLS, with sending files.
3. Shared paths.
4. A look from outside at the pairing and the network part, before it is on for anyone.

## Open questions

- Should a node be the same app with a switch, or a small program without a window?
- Is one long file worth splitting among nodes? It is faster, but the cuts can show. Not at first.
- Who may see at the node which film it works on? Perhaps the node shows only a number.
