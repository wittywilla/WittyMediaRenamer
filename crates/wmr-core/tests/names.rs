//! Names as they are found in the wild, and what they are.
use std::path::Path;
use wmr_core::detect::detect;
use wmr_core::model::{Info, Kind};

fn d(p: &str) -> Info {
    detect(Path::new(p), None)
}

/// kind | path | title | year | season x episodes | episode title
const SHOWS: &[(&str, &str, &str)] = &[
    ("/tv/Baking.Late.S01E02.720p.BluRay.x264-DEMAND.mkv", "Baking Late", "S01E02"),
    ("/tv/The.Kiosk.US.S05E14E15.Paper.Jam.1080p.WEB-DL.mkv", "The Kiosk US", "S05E14-E15"),
    ("/tv/Show Name/Season 2/03 - Some Title.mkv", "Show Name", "S02E03"),
    ("/tv/Show Name/Season 2/Episode 3.mkv", "Show Name", "S02E03"),
    ("/tv/Glowworm/Glowworm - 1x05 - Safe.avi", "Glowworm", "S01E05"),
    ("/tv/Doctor.Moth.2005.S01E01.Ivy.mkv", "Doctor Moth", "S01E01"),
    ("/tv/show.name.s01.e03.hdtv.mkv", "show name", "S01E03"),
    ("/tv/Show Name - Season 1 Episode 4 - Title.mp4", "Show Name", "S01E04"),
    ("/tv/The 200 S02E03.mkv", "The 200", "S02E03"),
    ("/tv/37.S01E01.mkv", "37", "S01E01"),
    ("/tv/Cousins.S01E01-E02.mkv", "Cousins", "S01E01-E02"),
    ("/tv/Cousins.S01E01-02.mkv", "Cousins", "S01E01-E02"),
    ("/tv/Larkspur (2010)/Specials/Larkspur S00E01.mkv", "Larkspur", "S00E01"),
    ("/tv/Mr.Kettle.S02E01.eps2.0_l4nt3rn-pt1.tc.1080p.mkv", "Mr. Kettle", "S02E01"),
    ("/tv/7-4-7.S03E02.1080p.mkv", "7-4-7", "S03E02"),
    ("/tv/Dusk.S01E01.GERMAN.1080p.NF.WEB-DL.mkv", "Dusk", "S01E01"),
    ("/tv/www.UIndex.org    -    The.Otter.S03E01.1080p.WEB.H264.mkv", "The Otter", "S03E01"),
];

fn norm(s: &str) -> String {
    wmr_core::text::key(s)
}

#[test]
fn shows() {
    let mut bad = String::new();
    for (p, t, n) in SHOWS {
        let i = d(p);
        if norm(&i.title) != norm(t) || i.sxe() != *n || !i.kind.is_series() {
            bad += &format!("{p}\n   got {:?} {:?} {}\n", i.kind, i.title, i.sxe());
        }
    }
    assert!(bad.is_empty(), "\n{bad}");
}

#[test]
fn movies() {
    let mut bad = String::new();
    for (p, t, y) in [
        ("/m/The.Lattice.1999.1080p.BluRay.x264-GRP.mkv", "The Lattice", Some(1999)),
        ("/m/2041.A.Harbor.Story.1968.2160p.UHD.mkv", "2041 A Harbor Story", Some(1968)),
        ("/m/Kite Mender 2049 (2017).mkv", "Kite Mender 2049", Some(2017)),
        ("/m/1923.2019.1080p.mkv", "1923", Some(2019)),
        ("/m/El3ven (1995) [1080p].mp4", "El3ven", Some(1995)),
        ("/m/Brine.Part.Two.2024.2160p.WEB-DL.DV.HDR10.H.265-FLUX.mkv", "Brine Part Two", Some(2024)),
        ("/m/Comet (1979)/Comet.Directors.Cut.mkv", "Comet", Some(1979)),
        ("/m/Oh (2009)/movie.mkv", "Oh", Some(2009)),
        ("/m/The Shed (1982) {imdb-tt0099999}/The Shed (1982) {imdb-tt0099999}.mkv", "The Shed", Some(1982)),
        ("/m/BOX-O.2008.mkv", "BOX-O", Some(2008)),
        ("/m/Kettle-Man.No.Road.Back.2021.1080p.mkv", "Kettle-Man No Road Back", Some(2021)),
        ("/m/[YTS.MX] Undertow (2010).mp4", "Undertow", Some(2010)),
        ("/m/O.K.Ordinary.Kindness.2001.mkv", "O.K. Ordinary Kindness", Some(2001)),
        ("/m/Tin.Moons.Episode.IV.A.Late.Frost.1977.1080p.mkv", "Tin Moons Episode IV A Late Frost", Some(1977)),
        ("/m/Zélie.2001.FRENCH.1080p.mkv", "Zélie", Some(2001)),
        ("/m/700.2006.720p.mkv", "700", Some(2006)),
    ] {
        let i = d(p);
        if norm(&i.title) != norm(t) || i.year != y || i.kind != Kind::Movie {
            bad += &format!("{p}\n   got {:?} {:?} {:?}\n", i.kind, i.title, i.year);
        }
    }
    assert!(bad.is_empty(), "\n{bad}");
}

#[test]
fn anime() {
    let mut bad = String::new();
    for (p, t, n) in [
        ("/a/[SubsPlease] Tasogare no Ferry - 12 (1080p) [ABCD1234].mkv", "Tasogare no Ferry", 12),
        ("/a/[Erai-raws] Tin Compass - 1071 [1080p][Multiple Subtitle].mkv", "Tin Compass", 1071),
        ("/a/[HorribleSubs] Owl Chorus 100 - 05 [720p].mkv", "Owl Chorus 100", 5),
        ("/a/[Judas] Kitsune Densetsuu - 142v2.mkv", "Kitsune Densetsuu", 142),
        ("/a/[Group] 74 - Seventy Four - 03 [1080p].mkv", "74 - Seventy Four", 3),
        ("/a/Tin Compass/Tin Compass - 001 - I'm Pelle.mkv", "Tin Compass", 1),
    ] {
        let i = d(p);
        if norm(&i.title) != norm(t) || i.absolute != Some(n) || !i.kind.is_series() {
            bad += &format!("{p}\n   got {:?} {:?} abs {:?} {}\n", i.kind, i.title, i.absolute, i.sxe());
        }
    }
    let i = d("/a/[SubsPlease] Fox x Harbor S2 - 05 (1080p).mkv");
    if i.sxe() != "S02E05" || i.kind != Kind::Anime {
        bad += &format!("fox: {:?} {} {}\n", i.kind, i.title, i.sxe());
    }
    assert!(bad.is_empty(), "\n{bad}");
}

#[test]
fn others() {
    let i = d("/tv/The.Supper.Show.2024.03.15.Guest.Name.720p.mkv");
    assert_eq!((i.date.as_str(), i.title.as_str()), ("2024-03-15", "The Supper Show"));
    let i = d("/yt/Some Channel/20230115 - How to Do a Thing [aB3dE_6gH-9].mp4");
    assert_eq!(
        (i.kind, i.video_id.as_str(), i.title.as_str(), i.date.as_str()),
        (Kind::Creator, "aB3dE_6gH-9", "How to Do a Thing", "2023-01-15")
    );
    let i = d("/r/snes/Super Lantern (Japan, USA) (En,Ja).sfc");
    assert_eq!(
        (i.kind, i.system.as_str(), i.title.as_str(), i.region.as_str()),
        (Kind::Game, "snes", "Super Lantern", "Japan, USA")
    );
    let i = d("/r/PS1/Quiet Harbor VII (USA) (Disc 2) (Rev 1).chd");
    assert_eq!(
        (i.kind, i.title.as_str(), i.disc, i.revision.as_str()),
        (Kind::Game, "Quiet Harbor VII", Some(2), "Rev 1")
    );
    let i = d("/r/Ballad of Pelle, The - Bell of Tides (U) [!].z64");
    assert_eq!((i.title.as_str(), i.region.as_str()), ("Ballad of Pelle, The - Bell of Tides", "USA"));
    let i = d("/music/Paper Foxes/The Fence (1979)/1-05 Another Plank in the Fence, Part 2.flac");
    assert_eq!(
        (i.kind, i.artist.as_str(), i.album.as_str(), i.track, i.disc),
        (Kind::Music, "Paper Foxes", "The Fence", Some(5), Some(1))
    );
    let i = d("/music/01 - Heron - Moravian Lullaby.mp3");
    assert_eq!((i.artist.as_str(), i.title.as_str(), i.track), ("Heron", "Moravian Lullaby", Some(1)));
    assert!(d("/roms/mame/moss2.zip").locked);
}
